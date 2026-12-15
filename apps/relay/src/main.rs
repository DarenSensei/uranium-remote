//! Uranium Remote connection server ("rendezvous"), ADR-007.
//!
//! Lets two Uranium Remote PCs find each other by Device ID over the Internet when they
//! are not on the same LAN. It never sees screen, input or session content:
//!
//! - Each app connects with Noise_IK (the app pins this server's public key; the server
//!   learns the app's device key, so a Device ID cannot be claimed by someone else).
//! - A host keeps one "control" connection open. A controller asks to connect to a Device
//!   ID; the server tells the host, the host opens a second connection with the ticket,
//!   and the server then pipes the two TCP connections together.
//! - Everything the two PCs send through that pipe is the normal Uranium Remote protocol,
//!   which is end-to-end encrypted and authenticated between the two PCs (ADR-005).
//! - Optionally hands out short-lived TURN credentials (coturn `use-auth-secret`) so video
//!   can be relayed when a direct peer-to-peer path is impossible.
//! - An access code (optional, recommended) keeps strangers from using the server.
//!
//! Usage:
//!   uranium-relay --listen 0.0.0.0:47900 --public-address relay.example.com:47900
//!                 --data ./relay-data [--access-code-file code.txt]
//!                 [--turn-url turn:relay.example.com:3478 --turn-secret-file turn.txt]

use base64::Engine as _;
use hmac::{KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 4] = b"URS1";
const PARAMS: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"uranium-remote/rendezvous/v1";
const MAX_FRAME: usize = 65_535;
const MAX_HOSTS: usize = 5_000;
const MAX_PIPES: usize = 500;
const ACCEPT_WAIT: Duration = Duration::from_secs(15);
const PING_EVERY: Duration = Duration::from_secs(20);
const IDLE_LIMIT: Duration = Duration::from_secs(90);
const CONNECTS_PER_MINUTE_PER_IP: usize = 30;
const TURN_TTL_SECS: u64 = 12 * 3600;

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Msg {
    /// First message from an app.
    Hello {
        role: String,
        #[serde(default)]
        code: String,
        #[serde(default)]
        target: String,
        #[serde(default)]
        ticket: String,
    },
    Ok,
    Err { msg: String },
    /// To a registered host: a controller wants to connect.
    Incoming { ticket: String },
    Ping,
    Pong,
    /// App asks for TURN credentials; server answers with `Turn`.
    TurnRequest,
    Turn { urls: Vec<String>, username: String, credential: String },
}

struct Config {
    listen: SocketAddr,
    public_address: String,
    data: PathBuf,
    access_code: Option<String>,
    turn_urls: Vec<String>,
    turn_secret: Option<String>,
}

type HostTx = mpsc::Sender<String>;

#[derive(Default)]
struct State {
    /// Device ID digits -> sender that tells that host's control loop about a ticket.
    hosts: HashMap<String, (u64, HostTx)>,
    next_gen: u64,
    /// Ticket -> (target ID, controller's stream, when).
    tickets: HashMap<String, (String, mpsc::Sender<TcpStream>, Instant)>,
    pipes: usize,
    connects: HashMap<IpAddr, Vec<Instant>>,
}

struct Server {
    cfg: Config,
    private: [u8; 32],
    state: Mutex<State>,
}

// ---------------- framing and Noise ----------------

fn write_frame(s: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    let len = u16::try_from(data.len()).map_err(|_| io::Error::other("frame too large"))?;
    let mut out = Vec::with_capacity(2 + data.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(data);
    s.write_all(&out)
}

fn read_frame(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len)?;
    let mut buf = vec![0u8; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut buf)?;
    Ok(buf)
}

struct Conn {
    stream: TcpStream,
    noise: snow::TransportState,
    device_id: String,
}

impl Conn {
    fn send(&mut self, m: &Msg) -> io::Result<()> {
        let plain = serde_json::to_vec(m).map_err(io::Error::other)?;
        let mut buf = vec![0u8; MAX_FRAME];
        let n = self.noise.write_message(&plain, &mut buf).map_err(io::Error::other)?;
        write_frame(&mut self.stream, &buf[..n])
    }

    fn recv(&mut self) -> io::Result<Msg> {
        let frame = read_frame(&mut self.stream)?;
        let mut buf = vec![0u8; frame.len()];
        let n = self.noise.read_message(&frame, &mut buf).map_err(io::Error::other)?;
        serde_json::from_slice(&buf[..n]).map_err(io::Error::other)
    }
}

/// Same formula as the app (identity.rs): digits only, no spaces.
fn device_id_for(public_key: &[u8]) -> String {
    let digest = Sha256::new().chain_update(b"uranium-remote/device-id/v1").chain_update(public_key).finalize();
    let n = u64::from_be_bytes(digest[..8].try_into().expect("8 bytes")) % 1_000_000_000;
    format!("{n:09}")
}

fn fingerprint(public_key: &[u8]) -> String {
    hex(public_key)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("random");
    hex(&b)
}

impl Server {
    fn handshake(&self, mut stream: TcpStream) -> io::Result<Conn> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let hello = read_frame(&mut stream)?;
        if hello.as_slice() != MAGIC {
            return Err(io::Error::other("not a Uranium Remote client"));
        }
        let mut hs = snow::Builder::new(PARAMS.parse().expect("params"))
            .local_private_key(&self.private)
            .and_then(|b| b.prologue(PROLOGUE))
            .and_then(|b| b.build_responder())
            .map_err(io::Error::other)?;
        let mut buf = vec![0u8; MAX_FRAME];
        hs.read_message(&read_frame(&mut stream)?, &mut buf).map_err(io::Error::other)?;
        let peer = hs.get_remote_static().ok_or_else(|| io::Error::other("no client key"))?.to_vec();
        let n = hs.write_message(&[], &mut buf).map_err(io::Error::other)?;
        write_frame(&mut stream, &buf[..n])?;
        let noise = hs.into_transport_mode().map_err(io::Error::other)?;
        Ok(Conn { stream, noise, device_id: device_id_for(&peer) })
    }

    fn code_ok(&self, code: &str) -> bool {
        match &self.cfg.access_code {
            None => true,
            Some(c) => ct_eq(c.as_bytes(), code.as_bytes()),
        }
    }

    fn handle(self: &Arc<Self>, stream: TcpStream, addr: SocketAddr) {
        let _ = stream.set_nodelay(true);
        let mut conn = match self.handshake(stream) {
            Ok(c) => c,
            Err(_) => return,
        };
        let (role, code, target, ticket) = match conn.recv() {
            Ok(Msg::Hello { role, code, target, ticket }) => (role, code, target, ticket),
            _ => return,
        };
        if !self.code_ok(&code) {
            let _ = conn.send(&Msg::Err { msg: "wrong access code".into() });
            log(&format!("refused {addr}: wrong access code"));
            return;
        }
        match role.as_str() {
            "host" => self.run_host(conn),
            "connect" => self.run_connect(conn, addr, &target),
            "accept" => self.run_accept(conn, &ticket),
            "turn" => self.run_turn(conn),
            _ => {}
        }
    }

    /// A host's long-lived control connection.
    fn run_host(self: &Arc<Self>, mut conn: Conn) {
        let id = conn.device_id.clone();
        let (tx, rx) = mpsc::channel::<String>();
        let generation = {
            let mut st = self.state.lock().expect("state");
            if st.hosts.len() >= MAX_HOSTS && !st.hosts.contains_key(&id) {
                drop(st);
                let _ = conn.send(&Msg::Err { msg: "server full".into() });
                return;
            }
            st.next_gen += 1;
            let generation = st.next_gen;
            st.hosts.insert(id.clone(), (generation, tx.clone())); // newest connection wins
            generation
        };
        if conn.send(&Msg::Ok).is_err() {
            self.drop_host(&id, generation);
            return;
        }
        log(&format!("host online {id}"));
        // Reader thread: only pongs are expected; any error ends the registration.
        let alive = Arc::new(Mutex::new(Instant::now()));
        let mut read_stream = match conn.stream.try_clone() {
            Ok(s) => s,
            Err(_) => return,
        };
        let _ = read_stream.set_read_timeout(Some(IDLE_LIMIT));
        let alive_r = alive.clone();
        let (dead_tx, dead_rx) = mpsc::channel::<()>();
        // The reader cannot decrypt without the transport state, which the writer needs too.
        // Pongs are tiny, so the reader only checks that frames keep arriving.
        thread::spawn(move || {
            while read_frame(&mut read_stream).is_ok() {
                *alive_r.lock().expect("alive") = Instant::now();
            }
            let _ = dead_tx.send(());
        });
        loop {
            if dead_rx.try_recv().is_ok() || alive.lock().expect("alive").elapsed() > IDLE_LIMIT {
                break;
            }
            match rx.recv_timeout(PING_EVERY) {
                Ok(ticket) => {
                    if conn.send(&Msg::Incoming { ticket }).is_err() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if conn.send(&Msg::Ping).is_err() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = conn.stream.shutdown(Shutdown::Both);
        self.drop_host(&id, generation);
        log(&format!("host offline {id}"));
    }

    fn drop_host(&self, id: &str, generation: u64) {
        let mut st = self.state.lock().expect("state");
        if st.hosts.get(id).is_some_and(|(g, _)| *g == generation) {
            st.hosts.remove(id);
        }
    }

    fn run_connect(self: &Arc<Self>, mut conn: Conn, addr: SocketAddr, target: &str) {
        let target: String = target.chars().filter(char::is_ascii_digit).collect();
        let (ticket, rx) = {
            let mut st = self.state.lock().expect("state");
            let now = Instant::now();
            let recent = st.connects.entry(addr.ip()).or_default();
            recent.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
            if recent.len() >= CONNECTS_PER_MINUTE_PER_IP {
                drop(st);
                let _ = conn.send(&Msg::Err { msg: "too many attempts, try again in a minute".into() });
                return;
            }
            recent.push(now);
            st.tickets.retain(|_, (_, _, at)| now.duration_since(*at) < ACCEPT_WAIT * 2);
            if st.pipes >= MAX_PIPES {
                drop(st);
                let _ = conn.send(&Msg::Err { msg: "server busy".into() });
                return;
            }
            let Some(host) = st.hosts.get(&target).map(|(_, t)| t.clone()) else {
                drop(st);
                let _ = conn.send(&Msg::Err { msg: "offline".into() });
                return;
            };
            let ticket = random_hex(16);
            let (tx, rx) = mpsc::channel::<TcpStream>();
            st.tickets.insert(ticket.clone(), (target.clone(), tx, now));
            if host.send(ticket.clone()).is_err() {
                st.tickets.remove(&ticket);
                drop(st);
                let _ = conn.send(&Msg::Err { msg: "offline".into() });
                return;
            }
            (ticket, rx)
        };
        let Ok(host_stream) = rx.recv_timeout(ACCEPT_WAIT) else {
            self.state.lock().expect("state").tickets.remove(&ticket);
            let _ = conn.send(&Msg::Err { msg: "the other PC did not answer".into() });
            return;
        };
        if conn.send(&Msg::Ok).is_err() {
            return;
        }
        log(&format!("pipe {} -> {target}", conn.device_id));
        self.pipe(conn.stream, host_stream);
    }

    fn run_accept(self: &Arc<Self>, mut conn: Conn, ticket: &str) {
        let entry = self.state.lock().expect("state").tickets.remove(ticket);
        let Some((target, tx, _)) = entry else {
            let _ = conn.send(&Msg::Err { msg: "unknown ticket".into() });
            return;
        };
        // Only the PC that owns the Device ID may pick up its ticket.
        if target != conn.device_id {
            let _ = conn.send(&Msg::Err { msg: "not your ticket".into() });
            return;
        }
        if conn.send(&Msg::Ok).is_err() {
            return;
        }
        let _ = tx.send(conn.stream);
    }

    fn run_turn(&self, mut conn: Conn) {
        let (Some(secret), false) = (&self.cfg.turn_secret, self.cfg.turn_urls.is_empty()) else {
            let _ = conn.send(&Msg::Err { msg: "no relay configured".into() });
            return;
        };
        let expiry = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + TURN_TTL_SECS;
        let username = format!("{expiry}:{}", conn.device_id);
        let mut mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(secret.as_bytes()).expect("hmac key");
        mac.update(username.as_bytes());
        let credential = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        let _ = conn.send(&Msg::Turn { urls: self.cfg.turn_urls.clone(), username, credential });
    }

    /// Copies bytes both ways until either side closes or goes quiet.
    fn pipe(self: &Arc<Self>, a: TcpStream, b: TcpStream) {
        self.state.lock().expect("state").pipes += 1;
        for s in [&a, &b] {
            let _ = s.set_read_timeout(Some(IDLE_LIMIT));
            let _ = s.set_nodelay(true);
        }
        let (a2, b2) = match (a.try_clone(), b.try_clone()) {
            (Ok(a2), Ok(b2)) => (a2, b2),
            _ => return,
        };
        let t = thread::spawn(move || copy(a, b2));
        copy(b, a2);
        let _ = t.join();
        self.state.lock().expect("state").pipes -= 1;
    }
}

fn copy(mut from: TcpStream, mut to: TcpStream) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

fn log(line: &str) {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Never panic if the console or log pipe goes away.
    let _ = writeln!(io::stdout(), "{t} {line}");
}

fn read_secret_file(path: &str) -> Result<String, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let s = s.trim().to_string();
    if s.len() < 12 {
        return Err(format!("{path}: use at least 12 characters"));
    }
    Ok(s)
}

fn parse_args() -> Result<Config, String> {
    let mut args = std::env::args().skip(1);
    let mut cfg = Config {
        listen: "0.0.0.0:47900".parse().expect("addr"),
        public_address: String::new(),
        data: PathBuf::from("relay-data"),
        access_code: None,
        turn_urls: Vec::new(),
        turn_secret: None,
    };
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--listen" => cfg.listen = val()?.parse().map_err(|e| format!("--listen: {e}"))?,
            "--public-address" => cfg.public_address = val()?,
            "--data" => cfg.data = PathBuf::from(val()?),
            "--access-code-file" => cfg.access_code = Some(read_secret_file(&val()?)?),
            "--turn-url" => cfg.turn_urls.push(val()?),
            "--turn-secret-file" => cfg.turn_secret = Some(read_secret_file(&val()?)?),
            "-h" | "--help" => {
                println!("{}", include_str!("../README.md"));
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    if cfg.public_address.is_empty() {
        cfg.public_address = cfg.listen.to_string();
    }
    Ok(cfg)
}

/// Loads the server key, or creates one. The file holds the private key: keep it private.
fn load_or_create_key(dir: &Path) -> Result<([u8; 32], [u8; 32]), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("server_key.hex");
    let text = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(_) => {
            let kp = snow::Builder::new(PARAMS.parse().expect("params")).generate_keypair().map_err(|e| e.to_string())?;
            let s = format!("{}\n{}\n", hex(&kp.private), hex(&kp.public));
            std::fs::write(&path, &s).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            s
        }
    };
    let mut lines = text.lines();
    let mut key = || -> Option<[u8; 32]> { unhex(lines.next()?.trim())?.try_into().ok() };
    match (key(), key()) {
        (Some(private), Some(public)) => Ok((private, public)),
        _ => Err("server_key.hex is damaged".into()),
    }
}
fn main() {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}\nRun with --help for usage.");
            std::process::exit(2);
        }
    };
    let (private, public) = match load_or_create_key(&cfg.data) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("error: server key: {e}");
            std::process::exit(1);
        }
    };
    let listener = match TcpListener::bind(cfg.listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot listen on {}: {e}", cfg.listen);
            std::process::exit(1);
        }
    };
    println!("Uranium Remote connection server {}", env!("CARGO_PKG_VERSION"));
    println!("Listening on {}", cfg.listen);
    println!("Access code: {}", if cfg.access_code.is_some() { "required" } else { "NOT required (anyone can use this server)" });
    println!("Video relay (TURN): {}", if cfg.turn_secret.is_some() && !cfg.turn_urls.is_empty() { cfg.turn_urls.join(", ") } else { "not configured".into() });
    println!();
    println!("Server link for each PC (Settings > Internet). Give the access code separately:");
    println!("  uranium://{}#{}", cfg.public_address, fingerprint(&public));
    println!();
    let server = Arc::new(Server { cfg, private, state: Mutex::new(State::default()) });
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let Ok(addr) = stream.peer_addr() else { continue };
        let s = server.clone();
        thread::spawn(move || s.handle(stream, addr));
    }
}
