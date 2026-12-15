//! Built-in Internet connections through free public servers (ADR-008). No setup.
//!
//! - **Finding a PC:** every PC listens on free public MQTT brokers (over TLS) on an
//!   "inbox" topic derived from its Device ID. A controller opens a tunnel by sending to
//!   that inbox; the two PCs then exchange the normal Uranium Remote protocol through the
//!   broker. That protocol is end-to-end encrypted and authenticated (Noise, ADR-005), so
//!   the broker only ever sees ciphertext, and pairing approval, Allow / access password
//!   and the pinned keys all still apply.
//! - **Video:** goes directly between the PCs over WebRTC; free public STUN servers tell
//!   each PC its public address so the two can reach each other through their routers.
//!
//! Each tunnel is presented to the rest of the app as a loopback `TcpStream`, so the LAN
//! code handles it unchanged.
//!
//! Limits (documented in ADR-008): public brokers are best-effort test services; a broker
//! can see which inbox topics are used and when; strict networks where a direct path is
//! impossible need the owner's own server (net.rs) with its video relay.

use crate::identity::{Identity, to_hex};
use crate::mqtt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Free public MQTT brokers, tried in order. TLS on 8883; certificates checked against
/// Mozilla's roots.
const BROKERS: &[(&str, u16)] = &[("broker.emqx.io", 8883), ("broker.hivemq.com", 8883)];
/// Free public STUN servers handed to the viewer and used by the host's media socket.
pub const STUN_SERVERS: &[(&str, u16)] = &[("stun.l.google.com", 19302), ("stun.cloudflare.com", 3478)];
const ROOT: &str = "uranium-remote/v1/";
const OPEN_WAIT: Duration = Duration::from_secs(6);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK: usize = 8 * 1024;
/// Public brokers drop bursts of QoS 0 messages, so large writes are paced.
const PACE: Duration = Duration::from_millis(80);
const MAX_TUNNELS: usize = 32;

const K_OPEN: u8 = 1;
const K_ACK: u8 = 2;
const K_DATA: u8 = 3;
const K_CLOSE: u8 = 4;
const HEADER: usize = 1 + 16 + 4;

pub type IncomingFn = Arc<dyn Fn(TcpStream) + Send + Sync>;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct PublicStatus {
    pub enabled: bool,
    pub online: bool,
    pub servers: Vec<String>,
}

/// The inbox topic of a Device ID (9 digits). Hashed so topics are not plain IDs.
pub fn inbox(digits: &str) -> String {
    let d = Sha256::new().chain_update(b"uranium-remote/inbox/v1").chain_update(digits.as_bytes()).finalize();
    format!("{ROOT}{}", &to_hex(&d)[..32])
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system randomness");
    b
}

fn frame(kind: u8, conn: &[u8; 16], seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(HEADER + payload.len());
    f.push(kind);
    f.extend_from_slice(conn);
    f.extend_from_slice(&seq.to_be_bytes());
    f.extend_from_slice(payload);
    f
}

fn parse(f: &[u8]) -> Option<(u8, [u8; 16], u32, &[u8])> {
    if f.len() < HEADER {
        return None;
    }
    let conn: [u8; 16] = f[1..17].try_into().ok()?;
    let seq = u32::from_be_bytes(f[17..21].try_into().ok()?);
    Some((f[0], conn, seq, &f[HEADER..]))
}

/// A connected loopback pair. The accepted side is checked to be ours, so another local
/// program cannot slip into the tunnel.
fn loopback_pair() -> std::io::Result<(TcpStream, TcpStream)> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let a = TcpStream::connect(l.local_addr()?)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let (b, from) = l.accept()?;
        if from == a.local_addr()? {
            a.set_nodelay(true)?;
            b.set_nodelay(true)?;
            return Ok((a, b));
        }
        drop(b);
        if Instant::now() > deadline {
            return Err(std::io::Error::other("loopback pair"));
        }
    }
}

struct Tunnel {
    local: TcpStream,
    next_in: u32,
    opened: Option<mpsc::Sender<()>>,
    /// Our own reply topic (controller side), unsubscribed when the tunnel ends.
    sub: Option<String>,
}

type Tunnels = Arc<Mutex<HashMap<[u8; 16], Tunnel>>>;

struct Link {
    client: Arc<mqtt::Client>,
    tunnels: Tunnels,
}

impl Link {
    fn end(&self, conn: &[u8; 16]) {
        if let Some(t) = self.tunnels.lock().expect("tunnels").remove(conn) {
            let _ = t.local.shutdown(Shutdown::Both);
            if let Some(s) = t.sub {
                self.client.unsubscribe(&s);
            }
        }
    }

    /// Local side -> broker, until either end closes.
    fn spawn_pump(self: &Arc<Self>, mut local: TcpStream, out_topic: String, conn: [u8; 16]) {
        let me = Arc::clone(self);
        thread::spawn(move || {
            let mut buf = vec![0u8; CHUNK];
            let mut seq = 0u32;
            loop {
                match local.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if me.client.publish(&out_topic, &frame(K_DATA, &conn, seq, &buf[..n])).is_err() {
                            break;
                        }
                        seq = seq.wrapping_add(1);
                        if n > 2048 {
                            thread::sleep(PACE);
                        }
                    }
                }
            }
            let _ = me.client.publish(&out_topic, &frame(K_CLOSE, &conn, 0, &[]));
            me.end(&conn);
        });
    }
}

pub struct PublicNet {
    my_inbox: String,
    generation: AtomicU64,
    links: Mutex<Vec<Arc<Link>>>,
    on_incoming: OnceLock<IncomingFn>,
    enabled: std::sync::atomic::AtomicBool,
}

impl PublicNet {
    pub fn new(identity: &Identity) -> Arc<Self> {
        let digits: String = identity.device_id().chars().filter(|c| c.is_ascii_digit()).collect();
        Arc::new(Self {
            my_inbox: inbox(&digits),
            generation: AtomicU64::new(0),
            links: Mutex::new(Vec::new()),
            on_incoming: OnceLock::new(),
            enabled: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Where incoming tunnels go (the LAN handler). Call once, before `set_enabled`.
    pub fn set_incoming(&self, f: IncomingFn) {
        let _ = self.on_incoming.set(f);
    }

    pub fn status(&self) -> PublicStatus {
        let servers: Vec<String> = self.links.lock().expect("links").iter().map(|l| l.client.host.clone()).collect();
        PublicStatus { enabled: self.is_enabled(), online: !servers.is_empty(), servers }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Turns the built-in servers on (connects to every broker) or off (disconnects).
    pub fn set_enabled(self: &Arc<Self>, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        for l in self.links.lock().expect("links").drain(..) {
            l.client.close();
        }
        if !on {
            tracing::info!("built-in online servers are off");
            return;
        }
        for &(host, port) in BROKERS {
            let me = Arc::clone(self);
            thread::spawn(move || me.broker_loop(host, port, my_gen));
        }
    }

    fn current(&self, my_gen: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == my_gen
    }

    fn broker_loop(self: Arc<Self>, host: &'static str, port: u16, my_gen: u64) {
        let mut backoff = 2u64;
        let mut last_err = String::new();
        while self.current(my_gen) {
            let (closed_tx, closed_rx) = mpsc::channel::<()>();
            match self.open_link(host, port, closed_tx) {
                Ok(link) => {
                    tracing::info!(server = host, "reachable through a built-in online server");
                    last_err.clear();
                    backoff = 2;
                    self.links.lock().expect("links").push(link.clone());
                    loop {
                        if closed_rx.recv_timeout(Duration::from_secs(1)).is_ok() || link.client.is_closed() {
                            break;
                        }
                        if !self.current(my_gen) {
                            link.client.close();
                            break;
                        }
                    }
                    self.links.lock().expect("links").retain(|l| !Arc::ptr_eq(l, &link));
                    let ended: Vec<_> = link.tunnels.lock().expect("tunnels").keys().copied().collect();
                    for c in ended {
                        link.end(&c);
                    }
                    tracing::info!(server = host, "disconnected from a built-in online server");
                }
                Err(e) => {
                    if e != last_err {
                        tracing::info!(server = host, error = %e, "built-in online server not reachable");
                        last_err = e;
                    }
                }
            }
            for _ in 0..backoff {
                if !self.current(my_gen) {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            }
            backoff = (backoff * 2).min(60);
        }
    }

    fn open_link(self: &Arc<Self>, host: &'static str, port: u16, closed: mpsc::Sender<()>) -> Result<Arc<Link>, String> {
        let tunnels: Tunnels = Arc::new(Mutex::new(HashMap::new()));
        let link_cell: Arc<OnceLock<Weak<Link>>> = Arc::new(OnceLock::new());
        let on_publish = {
            let (tunnels, link_cell, me) = (tunnels.clone(), link_cell.clone(), Arc::downgrade(self));
            Box::new(move |topic: &str, payload: &[u8]| {
                let Some(link) = link_cell.get().and_then(Weak::upgrade) else { return };
                let Some((kind, conn, seq, body)) = parse(payload) else { return };
                match kind {
                    K_OPEN => {
                        let Some(me) = me.upgrade() else { return };
                        if topic == me.my_inbox {
                            me.accept(&link, conn, body);
                        }
                    }
                    K_ACK => {
                        if let Some(t) = tunnels.lock().expect("tunnels").get_mut(&conn)
                            && let Some(tx) = t.opened.take()
                        {
                            let _ = tx.send(());
                        }
                    }
                    K_DATA => {
                        let mut g = tunnels.lock().expect("tunnels");
                        let Some(t) = g.get_mut(&conn) else { return };
                        let ok = seq == t.next_in && t.local.write_all(body).is_ok();
                        t.next_in = t.next_in.wrapping_add(1);
                        drop(g);
                        if !ok {
                            tracing::info!("a tunnel lost data on the online server and was closed");
                            link.end(&conn);
                        }
                    }
                    K_CLOSE => link.end(&conn),
                    _ => {}
                }
            }) as mqtt::OnPublish
        };
        let client_id = format!("ur-{}", to_hex(&random::<8>()));
        let client = mqtt::Client::connect(host, port, &client_id, on_publish, Box::new(move || {
            let _ = closed.send(());
        }))
        .map_err(|e| e.to_string())?;
        let link = Arc::new(Link { client, tunnels });
        let _ = link_cell.set(Arc::downgrade(&link));
        link.client.subscribe(&self.my_inbox).map_err(|e| e.to_string())?;
        Ok(link)
    }

    /// Host side: someone asked for this PC. Hand a loopback stream to the LAN handler.
    fn accept(&self, link: &Arc<Link>, conn: [u8; 16], reply: &[u8]) {
        let Ok(reply) = std::str::from_utf8(reply) else { return };
        if !reply.starts_with(ROOT) || reply.len() > 200 {
            return;
        }
        let Some(handler) = self.on_incoming.get().cloned() else { return };
        let (a, b) = {
            let mut g = link.tunnels.lock().expect("tunnels");
            if g.contains_key(&conn) || g.len() >= MAX_TUNNELS {
                return;
            }
            let Ok((a, b)) = loopback_pair() else { return };
            let Ok(local) = a.try_clone() else { return };
            g.insert(conn, Tunnel { local, next_in: 0, opened: None, sub: None });
            (a, b)
        };
        link.spawn_pump(a, reply.to_string(), conn);
        let _ = link.client.publish(reply, &frame(K_ACK, &conn, 0, &[]));
        thread::spawn(move || handler(b));
    }

    /// Controller side: a stream to the PC with Device ID `digits` through a built-in
    /// server. Tries each connected broker in turn.
    pub fn connect(&self, digits: &str) -> Result<TcpStream, String> {
        let links: Vec<Arc<Link>> = self.links.lock().expect("links").clone();
        if links.is_empty() {
            return Err("Not connected to the online servers. Check this PC's Internet connection.".into());
        }
        for link in links {
            if let Some(s) = Self::open_on(&link, digits) {
                return Ok(s);
            }
        }
        Err("That PC is not online. Check that Uranium Remote is running there and connected to the Internet.".into())
    }

    fn open_on(link: &Arc<Link>, digits: &str) -> Option<TcpStream> {
        let target = inbox(digits);
        let conn = random::<16>();
        let reply = format!("{ROOT}r/{}", to_hex(&random::<16>()));
        link.client.subscribe(&reply).ok()?;
        let (a, b) = loopback_pair().ok()?;
        let (tx, rx) = mpsc::channel();
        let local = a.try_clone().ok()?;
        link.tunnels.lock().expect("tunnels").insert(conn, Tunnel { local, next_in: 0, opened: Some(tx), sub: Some(reply.clone()) });
        if link.client.publish(&target, &frame(K_OPEN, &conn, 0, reply.as_bytes())).is_ok() && rx.recv_timeout(OPEN_WAIT).is_ok() {
            tracing::info!(server = %link.client.host, "connected through a built-in online server");
            link.spawn_pump(a, target, conn);
            b.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
            b.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
            return Some(b);
        }
        link.end(&conn);
        None
    }
}

/// Asks public STUN servers for the public address of `socket` (the router's mapping).
/// Used for the host's media socket so the viewer can reach it from another network.
pub fn public_address(socket: &std::net::UdpSocket) -> Option<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
    let old = socket.read_timeout().ok().flatten();
    let _ = socket.set_read_timeout(Some(Duration::from_millis(700)));
    let mut found = None;
    'servers: for &(host, port) in STUN_SERVERS {
        let Some(server) = (host, port).to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())) else { continue };
        let tid = random::<12>();
        let mut req = vec![0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xA4, 0x42];
        req.extend_from_slice(&tid);
        if socket.send_to(&req, server).is_err() {
            continue;
        }
        let mut buf = [0u8; 512];
        let deadline = Instant::now() + Duration::from_millis(700);
        while Instant::now() < deadline {
            let Ok((n, from)) = socket.recv_from(&mut buf) else { continue 'servers };
            if from == server && n >= 20 && buf[8..20] == tid {
                found = parse_xor_mapped(&buf[..n]);
                if found.is_some() {
                    break 'servers;
                }
            }
        }
    }
    let _ = socket.set_read_timeout(old);
    found
}

fn parse_xor_mapped(msg: &[u8]) -> Option<std::net::SocketAddr> {
    let mut i = 20;
    while i + 4 <= msg.len() {
        let t = u16::from_be_bytes([msg[i], msg[i + 1]]);
        let l = u16::from_be_bytes([msg[i + 2], msg[i + 3]]) as usize;
        let v = msg.get(i + 4..i + 4 + l)?;
        if t == 0x0020 && l >= 8 && v[1] == 0x01 {
            let port = u16::from_be_bytes([v[2], v[3]]) ^ 0x2112;
            let ip = std::net::Ipv4Addr::new(v[4] ^ 0x21, v[5] ^ 0x12, v[6] ^ 0xA4, v[7] ^ 0x42);
            return Some((ip, port).into());
        }
        i += 4 + l.div_ceil(4) * 4;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let c = [9u8; 16];
        let f = frame(K_DATA, &c, 7, b"hi");
        assert_eq!(parse(&f), Some((K_DATA, c, 7, &b"hi"[..])));
        assert!(parse(&f[..10]).is_none());
    }

    #[test]
    fn inbox_is_stable_and_hides_the_id() {
        let a = inbox("594515446");
        assert_eq!(a, inbox("594515446"));
        assert_ne!(a, inbox("594515447"));
        assert!(a.starts_with(ROOT) && !a.contains("594515446"));
    }

    #[test]
    fn parses_xor_mapped_address() {
        // Binding success response carrying XOR-MAPPED-ADDRESS 136.158.101.56:27867.
        let mut m = vec![0x01, 0x01, 0x00, 0x0c, 0x21, 0x12, 0xA4, 0x42];
        m.extend_from_slice(&[0u8; 12]);
        m.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
        m.extend_from_slice(&(27867u16 ^ 0x2112).to_be_bytes());
        m.extend_from_slice(&[136 ^ 0x21, 158 ^ 0x12, 101 ^ 0xA4, 56 ^ 0x42]);
        assert_eq!(parse_xor_mapped(&m), Some("136.158.101.56:27867".parse().unwrap()));
    }

    /// Uses the real public brokers: `cargo test --lib -- --ignored live_tunnel --nocapture`
    #[test]
    #[ignore]
    fn live_tunnel_through_public_broker() {
        let host_id = Arc::new(Identity::generate().unwrap());
        let host = PublicNet::new(&host_id);
        host.set_incoming(Arc::new(|mut s: TcpStream| {
            let mut buf = vec![0u8; 64 * 1024];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 || s.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }));
        host.set_enabled(true);
        let ctrl = PublicNet::new(&Identity::generate().unwrap());
        ctrl.set_enabled(true);
        let t0 = Instant::now();
        while (host.status().servers.len() < BROKERS.len() || ctrl.status().servers.len() < BROKERS.len()) && t0.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(200));
        }
        println!("host on {:?}, controller on {:?} after {:?}", host.status().servers, ctrl.status().servers, t0.elapsed());
        let digits: String = host_id.device_id().chars().filter(|c| c.is_ascii_digit()).collect();
        let links: Vec<Arc<Link>> = ctrl.links.lock().unwrap().clone();
        for link in links {
            let t1 = Instant::now();
            let Some(mut s) = PublicNet::open_on(&link, &digits) else {
                println!("{}: tunnel did not open", link.client.host);
                continue;
            };
            let open = t1.elapsed();
            let mut rtts = Vec::new();
            for i in 0..5u8 {
                let t = Instant::now();
                s.write_all(&[i; 100]).unwrap();
                let mut back = [0u8; 100];
                s.read_exact(&mut back).unwrap();
                assert_eq!(back, [i; 100]);
                rtts.push(t.elapsed().as_millis());
            }
            s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            for size in [1000usize, 4000, 8000, 12000, 16000] {
                let t = Instant::now();
                let msg = vec![5u8; size];
                s.write_all(&msg).unwrap();
                let mut back = vec![0u8; size];
                let r = s.read_exact(&mut back);
                println!("{}: {size} bytes -> {:?} in {:?}", link.client.host, r.is_ok(), t.elapsed());
                if r.is_err() {
                    break;
                }
            }
            let big: Vec<u8> = (0..48_000u32).map(|i| (i % 251) as u8).collect();
            let mut r = s.try_clone().unwrap();
            let want = big.clone();
            let reader = thread::spawn(move || {
                let mut got = vec![0u8; want.len()];
                r.read_exact(&mut got).map(|_| got == want)
            });
            let t2 = Instant::now();
            s.write_all(&big).unwrap();
            let ok = reader.join().unwrap();
            println!("{}: open {:?}, round trips (ms) {rtts:?}, 48 KB echo {:?} -> {:?}", link.client.host, open, ok.as_ref().map(|_| ()), t2.elapsed());
        }        assert!(ctrl.connect("000000001").is_err(), "an offline Device ID fails cleanly");
        host.set_enabled(false);
        ctrl.set_enabled(false);
    }

    #[test]
    fn loopback_pair_connects_both_ways() {
        let (mut a, mut b) = loopback_pair().unwrap();
        a.write_all(b"ping").unwrap();
        let mut buf = [0u8; 4];
        b.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping");
    }
}
