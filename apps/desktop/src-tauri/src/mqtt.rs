//! Minimal MQTT 3.1.1 client (QoS 0 only) over TLS, for the built-in public servers
//! (ADR-008). Only what the app needs: connect, subscribe, unsubscribe, publish, ping.
//!
//! The broker is untrusted. Everything the app sends through it is already end-to-end
//! encrypted and authenticated by the Noise protocol (ADR-005), so TLS here only hides
//! traffic from the local network and checks we reached the named broker.

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const KEEPALIVE_SECS: u16 = 30;
/// Silence from the broker for this long means the connection is dead.
const READ_TIMEOUT: Duration = Duration::from_secs(KEEPALIVE_SECS as u64 * 2);
const MAX_PACKET: usize = 256 * 1024;

pub type OnPublish = Box<dyn FnMut(&str, &[u8]) + Send>;

fn tls_config() -> Arc<ClientConfig> {
    static CFG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CFG.get_or_init(|| {
        let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    })
    .clone()
}

struct Tls {
    conn: ClientConnection,
    tcp: TcpStream,
}

impl Tls {
    fn flush(&mut self) -> io::Result<()> {
        while self.conn.wants_write() {
            self.conn.write_tls(&mut self.tcp)?;
        }
        Ok(())
    }
}

pub struct Client {
    tls: Arc<Mutex<Tls>>,
    closed: Arc<AtomicBool>,
    next_id: AtomicU16,
    acks: Arc<Mutex<HashMap<u16, mpsc::Sender<()>>>>,
    pub host: String,
}

// ---- packet encoding ----

fn remaining_len(mut n: usize, out: &mut Vec<u8>) {
    loop {
        let mut b = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            break;
        }
    }
}

fn str_field(s: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s);
}

fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 5);
    out.push(first);
    remaining_len(body.len(), &mut out);
    out.extend_from_slice(body);
    out
}

fn connect_packet(client_id: &str) -> Vec<u8> {
    let mut b = Vec::new();
    str_field(b"MQTT", &mut b);
    b.push(4); // protocol level 3.1.1
    b.push(0x02); // clean session
    b.extend_from_slice(&KEEPALIVE_SECS.to_be_bytes());
    str_field(client_id.as_bytes(), &mut b);
    packet(0x10, &b)
}

fn subscribe_packet(id: u16, topic: &str) -> Vec<u8> {
    let mut b = id.to_be_bytes().to_vec();
    str_field(topic.as_bytes(), &mut b);
    b.push(0); // QoS 0
    packet(0x82, &b)
}

fn unsubscribe_packet(id: u16, topic: &str) -> Vec<u8> {
    let mut b = id.to_be_bytes().to_vec();
    str_field(topic.as_bytes(), &mut b);
    packet(0xA2, &b)
}

fn publish_packet(topic: &str, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(topic.len() + payload.len() + 2);
    str_field(topic.as_bytes(), &mut b);
    b.extend_from_slice(payload);
    packet(0x30, &b)
}

/// Takes one whole packet off the front of `buf`: (first byte, body).
fn take_packet(buf: &mut Vec<u8>) -> io::Result<Option<(u8, Vec<u8>)>> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let (mut len, mut mult, mut i) = (0usize, 1usize, 1usize);
    loop {
        let Some(&b) = buf.get(i) else { return Ok(None) };
        len += (b & 0x7f) as usize * mult;
        i += 1;
        if b & 0x80 == 0 {
            break;
        }
        mult *= 128;
        if i > 4 {
            return Err(io::Error::other("bad MQTT length"));
        }
    }
    if len > MAX_PACKET {
        return Err(io::Error::other("MQTT packet too large"));
    }
    if buf.len() < i + len {
        return Ok(None);
    }
    let first = buf[0];
    let body = buf[i..i + len].to_vec();
    buf.drain(..i + len);
    Ok(Some((first, body)))
}

fn parse_publish(first: u8, body: &[u8]) -> Option<(&str, &[u8])> {
    let tlen = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize;
    let topic = std::str::from_utf8(body.get(2..2 + tlen)?).ok()?;
    let mut rest = 2 + tlen;
    if (first >> 1) & 0x03 > 0 {
        rest += 2; // packet id (we subscribe at QoS 0, so brokers should not send these)
    }
    Some((topic, body.get(rest..)?))
}

impl Client {
    /// Connects and logs in. `on_publish` runs on the reader thread for every message;
    /// `on_close` runs once when the connection ends for any reason.
    pub fn connect(
        host: &str,
        port: u16,
        client_id: &str,
        mut on_publish: OnPublish,
        on_close: Box<dyn FnOnce() + Send>,
    ) -> io::Result<Arc<Self>> {
        let addr = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::other("no address for broker"))?;
        let mut tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(CONNECT_TIMEOUT))?;
        tcp.set_write_timeout(Some(CONNECT_TIMEOUT))?;
        let name = ServerName::try_from(host.to_string()).map_err(io::Error::other)?;
        let mut conn = ClientConnection::new(tls_config(), name).map_err(io::Error::other)?;

        // Handshake, CONNECT and CONNACK, synchronously.
        let mut pending = Vec::new();
        {
            let mut s = rustls::Stream::new(&mut conn, &mut tcp);
            s.write_all(&connect_packet(client_id))?;
            let mut tmp = [0u8; 4096];
            loop {
                if let Some((first, body)) = take_packet(&mut pending)? {
                    if first != 0x20 || body.len() < 2 || body[1] != 0 {
                        return Err(io::Error::other(format!("broker refused the login ({:?})", body.get(1))));
                    }
                    break;
                }
                let n = s.read(&mut tmp)?;
                if n == 0 {
                    return Err(io::Error::other("broker closed the connection"));
                }
                pending.extend_from_slice(&tmp[..n]);
            }
        }
        tcp.set_read_timeout(Some(READ_TIMEOUT))?;
        let mut rd = tcp.try_clone()?;
        let client = Arc::new(Self {
            tls: Arc::new(Mutex::new(Tls { conn, tcp })),
            closed: Arc::new(AtomicBool::new(false)),
            next_id: AtomicU16::new(1),
            acks: Arc::new(Mutex::new(HashMap::new())),
            host: host.to_string(),
        });

        // Reader: raw bytes in, TLS records decrypted under the lock, packets dispatched.
        let (tls, closed, acks) = (client.tls.clone(), client.closed.clone(), client.acks.clone());
        thread::spawn(move || {
            let mut raw = vec![0u8; 32 * 1024];
            let mut plain = pending;
            let mut tmp = vec![0u8; 32 * 1024];
            let result: io::Result<()> = (|| loop {
                while let Some((first, body)) = take_packet(&mut plain)? {
                    match first >> 4 {
                        3 => {
                            if let Some((topic, payload)) = parse_publish(first, &body) {
                                on_publish(topic, payload);
                            }
                        }
                        9 | 11 => {
                            // SUBACK / UNSUBACK
                            if body.len() >= 2 {
                                let id = u16::from_be_bytes([body[0], body[1]]);
                                if let Some(tx) = acks.lock().expect("acks").remove(&id) {
                                    let _ = tx.send(());
                                }
                            }
                        }
                        _ => {} // PINGRESP and anything else
                    }
                }
                let n = rd.read(&mut raw)?;
                if n == 0 {
                    return Err(io::Error::other("broker closed the connection"));
                }
                let mut g = tls.lock().expect("tls lock");
                let mut cur = &raw[..n];
                while !cur.is_empty() {
                    g.conn.read_tls(&mut cur)?;
                    g.conn.process_new_packets().map_err(io::Error::other)?;
                }
                loop {
                    match g.conn.reader().read(&mut tmp) {
                        Ok(0) => return Err(io::Error::other("broker closed the TLS session")),
                        Ok(k) => plain.extend_from_slice(&tmp[..k]),
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e),
                    }
                }
                g.flush()?;
            })();
            if let Err(e) = result {
                tracing::debug!(error = %e, "broker connection ended");
            }
            closed.store(true, Ordering::SeqCst);
            if let Ok(g) = tls.lock() {
                let _ = g.tcp.shutdown(Shutdown::Both);
            }
            on_close();
        });

        // Keep-alive.
        let weak = Arc::downgrade(&client);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(KEEPALIVE_SECS as u64 * 2 / 3));
                let Some(c) = weak.upgrade() else { return };
                if c.is_closed() || c.send(&[0xC0, 0]).is_err() {
                    return;
                }
            }
        });
        Ok(client)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        if self.is_closed() {
            return Err(io::Error::other("not connected"));
        }
        let mut g = self.tls.lock().expect("tls lock");
        g.conn.writer().write_all(bytes)?;
        g.flush()
    }

    fn acked(&self, make: impl FnOnce(u16) -> Vec<u8>) -> io::Result<()> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).max(1);
        let (tx, rx) = mpsc::channel();
        self.acks.lock().expect("acks").insert(id, tx);
        self.send(&make(id))?;
        rx.recv_timeout(Duration::from_secs(8)).map_err(|_| io::Error::other("broker did not confirm"))
    }

    /// Subscribes and waits for the broker to confirm, so nothing sent after is missed.
    pub fn subscribe(&self, topic: &str) -> io::Result<()> {
        self.acked(|id| subscribe_packet(id, topic))
    }

    pub fn unsubscribe(&self, topic: &str) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).max(1);
        let _ = self.send(&unsubscribe_packet(id, topic));
    }

    pub fn publish(&self, topic: &str, payload: &[u8]) -> io::Result<()> {
        self.send(&publish_packet(topic, payload))
    }

    pub fn close(&self) {
        let _ = self.send(&[0xE0, 0]);
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(g) = self.tls.lock() {
            let _ = g.tcp.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_parses_packets() {
        let p = publish_packet("a/b", &vec![7u8; 300]);
        let mut buf = p.clone();
        buf.extend_from_slice(&[0xD0, 0]); // a PINGRESP right behind it
        let (first, body) = take_packet(&mut buf).unwrap().unwrap();
        assert_eq!(first, 0x30);
        let (topic, payload) = parse_publish(first, &body).unwrap();
        assert_eq!((topic, payload.len()), ("a/b", 300));
        assert_eq!(take_packet(&mut buf).unwrap().unwrap().0, 0xD0);
        assert!(take_packet(&mut buf).unwrap().is_none());
        // Incomplete packet waits for more bytes.
        let mut half = p[..10].to_vec();
        assert!(take_packet(&mut half).unwrap().is_none());
        let mut l = Vec::new();
        remaining_len(321, &mut l);
        assert_eq!(l, vec![0xC1, 0x02]);
    }
}
