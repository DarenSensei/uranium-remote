//! Internet connections through the owner's connection server (ADR-007).
//!
//! When a paired PC is not on the same LAN, the app reaches it by Device ID through a
//! small server that the owner runs (`apps/relay`). This module is the app side:
//!
//! - **Host:** keeps one connection to the server open so it can be found. When someone
//!   asks for it, it opens a second connection with the ticket, and the server joins the
//!   two. The joined stream is then handled exactly like a LAN connection, so pairing
//!   approval, Allow / access password and end-to-end encryption all still apply.
//! - **Controller:** asks the server for a Device ID and gets a stream back.
//! - **Video:** asks the server for short-lived TURN credentials for the viewer.
//!
//! The server is authenticated by its public key, pinned from the server link. The link
//! and access code are kept in a DPAPI-protected file (`internet.bin`).

use crate::identity::Identity;
use crate::secure_store;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

pub const FILE_NAME: &str = "internet.bin";
const PURPOSE: &[u8] = b"uranium-remote/internet-config/v1";
const MAGIC: &[u8; 4] = b"URS1";
const PARAMS: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"uranium-remote/rendezvous/v1";
const MAX_FRAME: usize = 65_535;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const HOST_IDLE: Duration = Duration::from_secs(70);

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Msg {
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
    Incoming { ticket: String },
    Ping,
    Pong,
    TurnRequest,
    Turn { urls: Vec<String>, username: String, credential: String },
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Config {
    link: String,
    code: String,
}

/// Parsed `uranium://HOST:PORT#<64 hex>` server link.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerLink {
    pub address: String,
    pub key: [u8; 32],
}

pub fn parse_link(link: &str) -> Result<ServerLink, String> {
    let bad = || "That is not a server link. It looks like uranium://HOST:47900#1a2b...".to_string();
    let rest = link.trim().strip_prefix("uranium://").ok_or_else(bad)?;
    let (address, key) = rest.split_once('#').ok_or_else(bad)?;
    let address = address.trim_end_matches('/').to_string();
    let (host, port) = address.rsplit_once(':').ok_or_else(bad)?;
    if host.is_empty() || port.parse::<u16>().is_err() || host.chars().any(|c| c.is_whitespace() || c == '/' || c == '@') {
        return Err(bad());
    }
    let key = crate::identity::from_hex(key.trim()).and_then(|k| k.try_into().ok()).ok_or_else(bad)?;
    Ok(ServerLink { address, key })
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct NetStatus {
    pub configured: bool,
    pub online: bool,
    pub server: Option<String>,
    pub has_code: bool,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IceServer {
    pub urls: Vec<String>,
    pub username: String,
    pub credential: String,
}

pub type IncomingFn = Arc<dyn Fn(TcpStream) + Send + Sync>;

pub struct Net {
    identity: Arc<Identity>,
    path: PathBuf,
    config: Mutex<Config>,
    status: Arc<Mutex<NetStatus>>,
    generation: Arc<AtomicU64>,
    on_incoming: OnceLock<IncomingFn>,
}

struct Conn {
    stream: TcpStream,
    noise: snow::TransportState,
}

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

impl Conn {
    fn open(link: &ServerLink, identity: &Identity) -> Result<Self, String> {
        let addr = link
            .address
            .to_socket_addrs()
            .map_err(|e| format!("Could not look up the server address: {e}"))?
            .next()
            .ok_or("Could not look up the server address.")?;
        let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
            .map_err(|e| format!("Could not reach the connection server ({e})."))?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
        write_frame(&mut stream, MAGIC).map_err(|e| e.to_string())?;
        let mut hs = snow::Builder::new(PARAMS.parse().map_err(|e| format!("{e}"))?)
            .local_private_key(identity.private_key())
            .and_then(|b| b.remote_public_key(&link.key))
            .and_then(|b| b.prologue(PROLOGUE))
            .and_then(|b| b.build_initiator())
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; MAX_FRAME];
        let n = hs.write_message(&[], &mut buf).map_err(|e| e.to_string())?;
        write_frame(&mut stream, &buf[..n]).map_err(|e| e.to_string())?;
        let reply = read_frame(&mut stream).map_err(|_| "The connection server closed the connection.".to_string())?;
        hs.read_message(&reply, &mut buf)
            .map_err(|_| "The connection server's key does not match the server link.".to_string())?;
        let noise = hs.into_transport_mode().map_err(|e| e.to_string())?;
        Ok(Self { stream, noise })
    }

    fn send(&mut self, m: &Msg) -> Result<(), String> {
        let plain = serde_json::to_vec(m).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; MAX_FRAME];
        let n = self.noise.write_message(&plain, &mut buf).map_err(|e| e.to_string())?;
        write_frame(&mut self.stream, &buf[..n]).map_err(|e| e.to_string())
    }

    fn recv(&mut self) -> Result<Msg, String> {
        let frame = read_frame(&mut self.stream).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; frame.len()];
        let n = self.noise.read_message(&frame, &mut buf).map_err(|e| e.to_string())?;
        serde_json::from_slice(&buf[..n]).map_err(|e| e.to_string())
    }

    fn hello(&mut self, role: &str, code: &str, target: &str, ticket: &str) -> Result<(), String> {
        self.send(&Msg::Hello { role: role.into(), code: code.into(), target: target.into(), ticket: ticket.into() })?;
        match self.recv()? {
            Msg::Ok => Ok(()),
            Msg::Err { msg } => Err(server_error(&msg)),
            _ => Err("Unexpected reply from the connection server.".into()),
        }
    }
}

fn server_error(msg: &str) -> String {
    match msg {
        "offline" => "That PC is not online. Check that Uranium Remote is running there and connected to the same server.".into(),
        "wrong access code" => "The connection server refused the access code. Check it in Settings.".into(),
        "the other PC did not answer" => "That PC is online but did not answer in time.".into(),
        other => format!("The connection server said: {other}."),
    }
}

impl Net {
    pub fn load(identity: Arc<Identity>, dir: &std::path::Path) -> Arc<Self> {
        let path = dir.join(FILE_NAME);
        let config: Config = match std::fs::read(&path) {
            Err(_) => Config::default(),
            Ok(b) => match secure_store::unprotect(&b, PURPOSE).map_err(|e| e.to_string()).and_then(|p| {
                serde_json::from_slice::<Config>(&p).map_err(|e| e.to_string())
            }) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(error = %e, "internet settings could not be read; Internet connections are off");
                    Config::default()
                }
            },
        };
        Arc::new(Self {
            identity,
            path,
            config: Mutex::new(config),
            status: Arc::new(Mutex::new(NetStatus::default())),
            generation: Arc::new(AtomicU64::new(0)),
            on_incoming: OnceLock::new(),
        })
    }

    /// Where relayed incoming connections go (the LAN handler). Call once, then `start`.
    pub fn set_incoming(&self, f: IncomingFn) {
        let _ = self.on_incoming.set(f);
    }

    fn link(&self) -> Option<(ServerLink, String)> {
        let c = self.config.lock().expect("net lock").clone();
        parse_link(&c.link).ok().map(|l| (l, c.code))
    }

    pub fn status(&self) -> NetStatus {
        let c = self.config.lock().expect("net lock").clone();
        let mut s = self.status.lock().expect("net lock").clone();
        s.configured = parse_link(&c.link).is_ok();
        s.server = parse_link(&c.link).ok().map(|l| l.address);
        s.has_code = !c.code.is_empty();
        s
    }

    /// Saves a new server link and access code (empty link turns Internet off), then
    /// reconnects. An empty `code` keeps the current one.
    pub fn configure(self: &Arc<Self>, link: &str, code: Option<&str>) -> Result<NetStatus, String> {
        let link = link.trim();
        if !link.is_empty() {
            parse_link(link)?;
        }
        let mut c = self.config.lock().expect("net lock").clone();
        c.link = link.to_string();
        if let Some(code) = code {
            c.code = code.trim().to_string();
        }
        if link.is_empty() {
            c.code.clear();
        }
        let plain = serde_json::to_vec(&c).map_err(|e| e.to_string())?;
        let blob = secure_store::protect(&plain, PURPOSE).map_err(|e| e.to_string())?;
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, blob).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())?;
        *self.config.lock().expect("net lock") = c;
        *self.status.lock().expect("net lock") = NetStatus::default();
        self.start();
        Ok(self.status())
    }

    /// (Re)starts the host loop that keeps this PC reachable through the server.
    pub fn start(self: &Arc<Self>) {
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let Some((link, _)) = self.link() else {
            tracing::info!("Internet connections are off (local network only)");
            return;
        };
        tracing::info!(server = %link.address, "connecting to the connection server");
        let me = Arc::clone(self);
        thread::spawn(move || me.host_loop(my_gen));
    }

    fn host_loop(self: Arc<Self>, my_gen: u64) {
        let mut backoff = 2u64;
        while self.generation.load(Ordering::SeqCst) == my_gen {
            let Some((link, code)) = self.link() else { return };
            match self.host_session(&link, &code, my_gen) {
                Ok(()) => backoff = 2,
                Err(e) => {
                    let mut s = self.status.lock().expect("net lock");
                    if s.error.as_deref() != Some(&e) {
                        tracing::info!(error = %e, "connection server not reachable");
                    }
                    s.online = false;
                    s.error = Some(e);
                }
            }
            for _ in 0..backoff {
                if self.generation.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            }
            backoff = (backoff * 2).min(60);
        }
    }

    /// One registration with the server; returns when the connection drops.
    fn host_session(self: &Arc<Self>, link: &ServerLink, code: &str, my_gen: u64) -> Result<(), String> {
        let mut conn = Conn::open(link, &self.identity)?;
        conn.hello("host", code, "", "")?;
        conn.stream.set_read_timeout(Some(HOST_IDLE)).map_err(|e| e.to_string())?;
        {
            let mut s = self.status.lock().expect("net lock");
            s.online = true;
            s.error = None;
        }
        tracing::info!(server = %link.address, "reachable through the connection server");
        let result = loop {
            if self.generation.load(Ordering::SeqCst) != my_gen {
                break Ok(());
            }
            match conn.recv() {
                Ok(Msg::Ping) => {
                    if let Err(e) = conn.send(&Msg::Pong) {
                        break Err(e);
                    }
                }
                Ok(Msg::Incoming { ticket }) => {
                    let me = Arc::clone(self);
                    let (link, code) = (link.clone(), code.to_string());
                    thread::spawn(move || me.accept(&link, &code, &ticket));
                }
                Ok(_) => {}
                Err(_) => break Err("Lost the connection to the connection server.".to_string()),
            }
        };
        self.status.lock().expect("net lock").online = false;
        let _ = conn.stream.shutdown(std::net::Shutdown::Both);
        result
    }

    fn accept(&self, link: &ServerLink, code: &str, ticket: &str) {
        let r = Conn::open(link, &self.identity).and_then(|mut c| {
            c.hello("accept", code, "", ticket)?;
            Ok(c.stream)
        });
        match (r, self.on_incoming.get()) {
            (Ok(stream), Some(f)) => f(stream),
            (Err(e), _) => tracing::info!(error = %e, "could not pick up a relayed connection"),
            _ => {}
        }
    }

    /// Controller: a stream to the PC with Device ID `digits`, through the server.
    pub fn connect(&self, digits: &str) -> Result<TcpStream, String> {
        let (link, code) = self.link().ok_or("Internet connections are not set up. Add a server link in Settings.")?;
        let mut conn = Conn::open(&link, &self.identity)?;
        conn.hello("connect", &code, digits, "")?;
        let s = conn.stream;
        s.set_read_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
        s.set_write_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
        Ok(s)
    }

    pub fn is_configured(&self) -> bool {
        self.link().is_some()
    }

    /// Short-lived TURN credentials for the viewer, if the server offers a relay.
    pub fn ice_servers(&self) -> Vec<IceServer> {
        let Some((link, code)) = self.link() else { return Vec::new() };
        let r = (|| -> Result<Vec<IceServer>, String> {
            let mut conn = Conn::open(&link, &self.identity)?;
            conn.hello("turn", &code, "", "")?;
            match conn.recv()? {
                Msg::Turn { urls, username, credential } => Ok(vec![IceServer { urls, username, credential }]),
                _ => Ok(Vec::new()),
            }
        })();
        r.unwrap_or_else(|e| {
            tracing::info!(error = %e, "no video relay available");
            Vec::new()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_links() {
        let key = "ab".repeat(32);
        let l = parse_link(&format!("uranium://relay.example.com:47900#{key}")).unwrap();
        assert_eq!(l.address, "relay.example.com:47900");
        assert_eq!(l.key, [0xab; 32]);
        assert!(parse_link(&format!(" uranium://1.2.3.4:47900/#{key} ")).is_ok());
        assert!(parse_link("uranium://1.2.3.4:47900#abcd").is_err());
        assert!(parse_link(&format!("http://1.2.3.4:47900#{key}")).is_err());
        assert!(parse_link(&format!("uranium://1.2.3.4#{key}")).is_err());
        assert!(parse_link(&format!("uranium://user@1.2.3.4:1#{key}")).is_err());
    }
}
