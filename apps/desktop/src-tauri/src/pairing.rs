//! Pairing and trusted-session handshakes (Sprint 2, task S2-4). Design: ADR-005.
//!
//! Pairing, first time only ("pair once", decision D8):
//! 1. Controller sends `URP1` + mode 1.
//! 2. Noise `XX` handshake (X25519, ChaChaPoly, BLAKE2s). Both sides learn each other's
//!    static public key and display name; the channel is encrypted from here on.
//! 3. Commit-then-reveal of random nonces: the controller commits to `Nc`, the host
//!    sends `Nh`, the controller reveals `Nc`. This stops an attacker in the middle from
//!    trying many keys until the two codes happen to match.
//! 4. Both screens show a 6-digit code made from the handshake hash and both nonces.
//!    An attacker in the middle produces two different codes (1 in a million chance of a
//!    match). People compare the codes; the controller confirms, the host user approves.
//! 5. Only when both said yes does the host send `approved`, and only then do the two
//!    sides store each other's public key.
//!
//! Trusted session (every later connection): Noise `IK`. The controller already knows the
//! host's key; the host checks the controller's key against its trusted list and closes
//! the connection without answering if it is not there. Session approval by the host
//! user happens after this handshake (not part of this module).

use crate::identity::Identity;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};

const MAGIC: &[u8; 4] = b"URP1";
const MODE_PAIR: u8 = 1;
const MODE_SESSION: u8 = 2;
const PAIR_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const SESSION_PARAMS: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE_PAIR: &[u8] = b"uranium-remote/pair/v1";
const PROLOGUE_SESSION: &[u8] = b"uranium-remote/session/v1";
const MAX_FRAME: usize = 65_535;
const MAX_PLAINTEXT: usize = MAX_FRAME - 16;

#[derive(Debug)]
pub enum PairingError {
    Io(io::Error),
    Noise(String),
    Protocol(&'static str),
    /// The peer's key is not in the trusted list.
    Untrusted,
    /// The controller's revealed nonce did not match its commitment.
    CommitmentMismatch,
}

impl std::fmt::Display for PairingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "connection error: {e}"),
            Self::Noise(e) => write!(f, "secure handshake failed: {e}"),
            Self::Protocol(e) => write!(f, "protocol error: {e}"),
            Self::Untrusted => write!(f, "device is not paired"),
            Self::CommitmentMismatch => write!(f, "pairing check failed"),
        }
    }
}

impl std::error::Error for PairingError {}

impl From<io::Error> for PairingError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<snow::Error> for PairingError {
    fn from(e: snow::Error) -> Self {
        Self::Noise(e.to_string())
    }
}

/// What a person sees during pairing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairOffer {
    pub peer_name: String,
    pub peer_device_id: String,
    pub peer_fingerprint: String,
    /// 6 digits shown as `123 456`. Never logged.
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairOutcome {
    Approved { peer_public: [u8; 32], peer_name: String },
    /// The host user rejected (or did not answer in time).
    Rejected,
    /// The controller user said the codes did not match, or cancelled.
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Pair,
    Session,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Msg {
    Info { name: String },
    Commit { hash: String },
    Nonce { value: String },
    Reveal {
        value: String,
        /// The controller will send the access password instead of comparing codes, so
        /// the host must not show its code prompt (ADR-006).
        #[serde(default)]
        password: bool,
    },
    Decision {
        ok: bool,
        /// The host's access password, when pairing without anyone at the host (ADR-006).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    Result { approved: bool },
}

// ---------- framing ----------

fn write_frame<S: Write>(s: &mut S, bytes: &[u8]) -> io::Result<()> {
    let len = u16::try_from(bytes.len()).map_err(|_| io::Error::other("frame too large"))?;
    s.write_all(&len.to_be_bytes())?;
    s.write_all(bytes)?;
    s.flush()
}

fn read_frame<S: Read>(s: &mut S) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len)?;
    let mut buf = vec![0u8; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut buf)?;
    Ok(buf)
}

/// Reads the first frame on an incoming connection.
pub fn read_hello<S: Read>(s: &mut S) -> Result<Mode, PairingError> {
    let f = read_frame(s)?;
    match f.as_slice() {
        [m0, m1, m2, m3, mode] if [*m0, *m1, *m2, *m3] == *MAGIC => match *mode {
            MODE_PAIR => Ok(Mode::Pair),
            MODE_SESSION => Ok(Mode::Session),
            _ => Err(PairingError::Protocol("unknown mode")),
        },
        _ => Err(PairingError::Protocol("not a Uranium Remote connection")),
    }
}

fn write_hello<S: Write>(s: &mut S, mode: u8) -> io::Result<()> {
    let mut f = MAGIC.to_vec();
    f.push(mode);
    write_frame(s, &f)
}

// ---------- encrypted channel ----------

/// An encrypted, authenticated message channel after a completed handshake.
pub struct Channel<S> {
    stream: S,
    noise: snow::TransportState,
    peer_public: [u8; 32],
}

impl<S: Read + Write> Channel<S> {
    pub fn peer_public(&self) -> &[u8; 32] {
        &self.peer_public
    }

    pub fn send(&mut self, plaintext: &[u8]) -> Result<(), PairingError> {
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(PairingError::Protocol("message too large"));
        }
        let mut buf = vec![0u8; MAX_FRAME];
        let n = self.noise.write_message(plaintext, &mut buf)?;
        write_frame(&mut self.stream, &buf[..n])?;
        Ok(())
    }

    pub fn recv(&mut self) -> Result<Vec<u8>, PairingError> {
        let frame = read_frame(&mut self.stream)?;
        let mut buf = vec![0u8; frame.len()];
        let n = self.noise.read_message(&frame, &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    fn send_msg(&mut self, m: &Msg) -> Result<(), PairingError> {
        let bytes = serde_json::to_vec(m).map_err(|_| PairingError::Protocol("encode"))?;
        self.send(&bytes)
    }

    fn recv_msg(&mut self) -> Result<Msg, PairingError> {
        let bytes = self.recv()?;
        serde_json::from_slice(&bytes).map_err(|_| PairingError::Protocol("bad message"))
    }
}

/// Receiving half of a split channel. Use from one thread.
pub struct ChannelReader {
    stream: std::net::TcpStream,
    noise: std::sync::Arc<std::sync::Mutex<snow::TransportState>>,
}

/// Sending half of a split channel. Wrap in a mutex to share between threads.
pub struct ChannelWriter {
    stream: std::net::TcpStream,
    noise: std::sync::Arc<std::sync::Mutex<snow::TransportState>>,
}

impl Channel<std::net::TcpStream> {
    /// The local address this connection arrived on (the LAN interface to use for media).
    pub fn local_ip(&self) -> Option<std::net::IpAddr> {
        self.stream.local_addr().ok().map(|a| a.ip())
    }

    /// Splits the channel so one thread can wait for messages while others send.
    pub fn split(self) -> io::Result<(ChannelReader, ChannelWriter)> {
        let noise = std::sync::Arc::new(std::sync::Mutex::new(self.noise));
        let write_stream = self.stream.try_clone()?;
        Ok((
            ChannelReader { stream: self.stream, noise: noise.clone() },
            ChannelWriter { stream: write_stream, noise },
        ))
    }
}

impl ChannelReader {
    pub fn recv(&mut self) -> Result<Vec<u8>, PairingError> {
        let frame = read_frame(&mut self.stream)?;
        let mut buf = vec![0u8; frame.len()];
        let n = self.noise.lock().expect("noise lock").read_message(&frame, &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    pub fn set_read_timeout(&self, d: Option<std::time::Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(d)
    }
}

impl ChannelWriter {
    pub fn send(&mut self, plaintext: &[u8]) -> Result<(), PairingError> {
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(PairingError::Protocol("message too large"));
        }
        let mut buf = vec![0u8; MAX_FRAME];
        // Encrypt and write under one lock so frames go out in nonce order.
        let mut noise = self.noise.lock().expect("noise lock");
        let n = noise.write_message(plaintext, &mut buf)?;
        write_frame(&mut self.stream, &buf[..n])?;
        Ok(())
    }

    /// Closes both directions; the reader thread then sees an error and exits.
    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

fn key32(k: Option<&[u8]>) -> Result<[u8; 32], PairingError> {
    k.and_then(|k| k.try_into().ok()).ok_or(PairingError::Protocol("missing peer key"))
}

fn info_bytes(name: &str) -> Vec<u8> {
    serde_json::to_vec(&Msg::Info { name: crate::trust::clean_name(name) }).expect("serialize")
}

fn parse_info(bytes: &[u8]) -> Result<String, PairingError> {
    match serde_json::from_slice(bytes) {
        Ok(Msg::Info { name }) => Ok(crate::trust::clean_name(&name)),
        _ => Err(PairingError::Protocol("expected device info")),
    }
}

fn random32() -> Result<[u8; 32], PairingError> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| PairingError::Protocol("no system randomness"))?;
    Ok(b)
}

fn commit_hash(nonce: &[u8]) -> Vec<u8> {
    Sha256::new().chain_update(b"uranium-remote/commit/v1").chain_update(nonce).finalize().to_vec()
}

/// The 6-digit comparison code, formatted `123 456`.
fn comparison_code(handshake_hash: &[u8], nc: &[u8], nh: &[u8]) -> String {
    let d = Sha256::new()
        .chain_update(b"uranium-remote/sas/v1")
        .chain_update(handshake_hash)
        .chain_update(nc)
        .chain_update(nh)
        .finalize();
    let n = u32::from_be_bytes(d[..4].try_into().expect("4 bytes")) % 1_000_000;
    let s = format!("{n:06}");
    format!("{} {}", &s[..3], &s[3..])
}

fn offer(peer_public: [u8; 32], peer_name: String, code: String) -> PairOffer {
    PairOffer {
        peer_device_id: crate::identity::device_id_for(&peer_public),
        peer_fingerprint: crate::identity::fingerprint_for(&peer_public),
        peer_name,
        code,
    }
}

fn hex(b: &[u8]) -> String {
    crate::identity::to_hex(b)
}

fn unhex32(s: &str) -> Result<[u8; 32], PairingError> {
    crate::identity::from_hex(s)
        .and_then(|v| v.try_into().ok())
        .ok_or(PairingError::Protocol("bad value"))
}

// ---------- pairing ----------

/// Controller side of pairing. `confirm` shows the offer (with the code) to the person
/// and returns true only if they confirm the codes match.
pub fn pair_as_controller<S: Read + Write>(
    stream: S,
    identity: &Identity,
    my_name: &str,
    confirm: impl FnOnce(&PairOffer) -> bool,
) -> Result<PairOutcome, PairingError> {
    pair_as_controller_with(stream, identity, my_name, None, |o, _| confirm(o))
}

/// Like [`pair_as_controller`], optionally sending the host's access password. With a
/// password nobody at the host compares codes, so `check(offer, true)` must verify the
/// host's identity some other way (the caller checks the expected Device ID) before the
/// password is sent.
pub fn pair_as_controller_with<S: Read + Write>(
    mut stream: S,
    identity: &Identity,
    my_name: &str,
    password: Option<&str>,
    check: impl FnOnce(&PairOffer, bool) -> bool,
) -> Result<PairOutcome, PairingError> {
    write_hello(&mut stream, MODE_PAIR)?;
    let mut hs = snow::Builder::new(PAIR_PARAMS.parse()?)
        .local_private_key(identity.private_key())?
        .prologue(PROLOGUE_PAIR)?
        .build_initiator()?;
    let mut buf = vec![0u8; MAX_FRAME];
    let mut payload = vec![0u8; MAX_FRAME];

    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    let n = hs.read_message(&read_frame(&mut stream)?, &mut payload)?;
    let peer_name = parse_info(&payload[..n])?;
    let n = hs.write_message(&info_bytes(my_name), &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;

    let hh = hs.get_handshake_hash().to_vec();
    let peer_public = key32(hs.get_remote_static())?;
    let mut ch = Channel { stream, noise: hs.into_transport_mode()?, peer_public };

    let nc = random32()?;
    ch.send_msg(&Msg::Commit { hash: hex(&commit_hash(&nc)) })?;
    let nh = match ch.recv_msg()? {
        Msg::Nonce { value } => unhex32(&value)?,
        _ => return Err(PairingError::Protocol("expected host nonce")),
    };
    ch.send_msg(&Msg::Reveal { value: hex(&nc), password: password.is_some() })?;

    let o = offer(peer_public, peer_name.clone(), comparison_code(&hh, &nc, &nh));
    let ok = check(&o, password.is_some());
    let mut decision = Msg::Decision { ok, password: password.filter(|_| ok).map(str::to_string) };
    let sent = ch.send_msg(&decision);
    if let Msg::Decision { password: Some(p), .. } = &mut decision {
        zeroize::Zeroize::zeroize(p);
    }
    sent?;
    if !ok {
        return Ok(PairOutcome::Cancelled);
    }
    match ch.recv_msg()? {
        Msg::Result { approved: true } => Ok(PairOutcome::Approved { peer_public, peer_name }),
        Msg::Result { approved: false } => Ok(PairOutcome::Rejected),
        _ => Err(PairingError::Protocol("expected result")),
    }
}

/// Host side of pairing, after [`read_hello`] returned [`Mode::Pair`]. `approve` shows the
/// request (with the code) to the host user and returns true only if they approve.
pub fn pair_as_host<S: Read + Write>(
    stream: S,
    identity: &Identity,
    my_name: &str,
    approve: impl FnOnce(&PairOffer) -> bool,
) -> Result<PairOutcome, PairingError> {
    pair_as_host_with(stream, identity, my_name, |o, _| approve(o))
}

/// Like [`pair_as_host`]; `approve(offer, password)` gets the access password if the
/// controller sent one, and then decides without asking anyone.
pub fn pair_as_host_with<S: Read + Write>(
    mut stream: S,
    identity: &Identity,
    my_name: &str,
    approve: impl FnOnce(&PairOffer, Option<&str>) -> bool,
) -> Result<PairOutcome, PairingError> {
    let mut hs = snow::Builder::new(PAIR_PARAMS.parse()?)
        .local_private_key(identity.private_key())?
        .prologue(PROLOGUE_PAIR)?
        .build_responder()?;
    let mut buf = vec![0u8; MAX_FRAME];
    let mut payload = vec![0u8; MAX_FRAME];

    hs.read_message(&read_frame(&mut stream)?, &mut payload)?;
    let n = hs.write_message(&info_bytes(my_name), &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    let n = hs.read_message(&read_frame(&mut stream)?, &mut payload)?;
    let peer_name = parse_info(&payload[..n])?;

    let hh = hs.get_handshake_hash().to_vec();
    let peer_public = key32(hs.get_remote_static())?;
    let mut ch = Channel { stream, noise: hs.into_transport_mode()?, peer_public };

    let commitment = match ch.recv_msg()? {
        Msg::Commit { hash } => crate::identity::from_hex(&hash).ok_or(PairingError::Protocol("bad value"))?,
        _ => return Err(PairingError::Protocol("expected commitment")),
    };
    let nh = random32()?;
    ch.send_msg(&Msg::Nonce { value: hex(&nh) })?;
    let (nc, with_password) = match ch.recv_msg()? {
        Msg::Reveal { value, password } => (unhex32(&value)?, password),
        _ => return Err(PairingError::Protocol("expected reveal")),
    };
    if commit_hash(&nc) != commitment {
        return Err(PairingError::CommitmentMismatch);
    }

    let o = offer(peer_public, peer_name.clone(), comparison_code(&hh, &nc, &nh));
    // Code comparison: both people see their code at the same time, so the prompt here
    // is shown before the controller's answer arrives. With a password, the controller's
    // decision carries it and nobody here is asked.
    let (early, approve) = if with_password { (None, Some(approve)) } else { (Some(approve(&o, None)), None) };
    let (controller_ok, mut password) = match ch.recv_msg()? {
        Msg::Decision { ok, password } => (ok, password),
        _ => return Err(PairingError::Protocol("expected decision")),
    };
    if !controller_ok {
        return Ok(PairOutcome::Cancelled);
    }
    let approved_here = match early {
        Some(a) => a, // a password slipped into a code-comparison pairing is ignored
        None => match (approve, password.as_deref()) {
            (Some(f), Some(p)) => f(&o, Some(p)),
            _ => false,
        },
    };
    if let Some(p) = password.as_mut() {
        zeroize::Zeroize::zeroize(p);
    }
    ch.send_msg(&Msg::Result { approved: approved_here })?;
    Ok(if approved_here { PairOutcome::Approved { peer_public, peer_name } } else { PairOutcome::Rejected })
}

// ---------- trusted sessions ----------

/// Controller side: opens an encrypted channel to a host it has paired with.
pub fn connect_trusted<S: Read + Write>(
    mut stream: S,
    identity: &Identity,
    host_public: &[u8; 32],
) -> Result<Channel<S>, PairingError> {
    write_hello(&mut stream, MODE_SESSION)?;
    let mut hs = snow::Builder::new(SESSION_PARAMS.parse()?)
        .local_private_key(identity.private_key())?
        .remote_public_key(host_public)?
        .prologue(PROLOGUE_SESSION)?
        .build_initiator()?;
    let mut buf = vec![0u8; MAX_FRAME];
    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    hs.read_message(&read_frame(&mut stream)?, &mut buf)?;
    Ok(Channel { stream, noise: hs.into_transport_mode()?, peer_public: *host_public })
}

/// Host side, after [`read_hello`] returned [`Mode::Session`]. Refuses any controller
/// whose key `is_trusted` does not accept, without sending anything back.
pub fn accept_trusted<S: Read + Write>(
    mut stream: S,
    identity: &Identity,
    is_trusted: impl Fn(&[u8; 32]) -> bool,
) -> Result<Channel<S>, PairingError> {
    let mut hs = snow::Builder::new(SESSION_PARAMS.parse()?)
        .local_private_key(identity.private_key())?
        .prologue(PROLOGUE_SESSION)?
        .build_responder()?;
    let mut buf = vec![0u8; MAX_FRAME];
    hs.read_message(&read_frame(&mut stream)?, &mut buf)?;
    let peer_public = key32(hs.get_remote_static())?;
    if !is_trusted(&peer_public) {
        return Err(PairingError::Untrusted);
    }
    let n = hs.write_message(&[], &mut buf)?;
    write_frame(&mut stream, &buf[..n])?;
    Ok(Channel { stream, noise: hs.into_transport_mode()?, peer_public })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    fn pair_of_streams() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = thread::spawn(move || l.accept().unwrap().0);
        let c = TcpStream::connect(addr).unwrap();
        let s = t.join().unwrap();
        for st in [&c, &s] {
            st.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        (c, s)
    }

    fn id() -> Arc<Identity> {
        Arc::new(Identity::generate().unwrap())
    }

    /// Runs one pairing with the given decisions; returns both outcomes and both codes.
    fn run_pairing(
        controller_ok: bool,
        host_ok: bool,
    ) -> (PairOutcome, PairOutcome, String, String, Arc<Identity>, Arc<Identity>) {
        let (c, mut s) = pair_of_streams();
        let (cid, hid) = (id(), id());
        let hid2 = hid.clone();
        let host = thread::spawn(move || {
            assert_eq!(read_hello(&mut s).unwrap(), Mode::Pair);
            let mut code = String::new();
            let out = pair_as_host(s, &hid2, "Customer PC", |o| {
                code = o.code.clone();
                host_ok
            })
            .unwrap();
            (out, code)
        });
        let mut ccode = String::new();
        let cout = pair_as_controller(c, &cid, "Technician PC", |o| {
            ccode = o.code.clone();
            controller_ok
        })
        .unwrap();
        let (hout, hcode) = host.join().unwrap();
        (cout, hout, ccode, hcode, cid, hid)
    }

    /// Both people must see their code at the same time: the host's prompt appears while
    /// the controller's is still open (regression: it used to wait for the controller).
    #[test]
    fn host_prompt_shows_while_controller_is_still_deciding() {
        let (c, mut s) = pair_of_streams();
        let (cid, hid) = (id(), id());
        let host_asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = host_asked.clone();
        let host = thread::spawn(move || {
            read_hello(&mut s).unwrap();
            pair_as_host(s, &hid, "Home PC", |_| {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                true
            })
            .unwrap()
        });
        let out = pair_as_controller(c, &cid, "Work PC", |_| {
            // Wait (up to 2 s) for the host prompt before answering here.
            for _ in 0..200 {
                if host_asked.load(std::sync::atomic::Ordering::SeqCst) {
                    return true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            false
        })
        .unwrap();
        assert!(matches!(out, PairOutcome::Approved { .. }), "host prompt appeared first");
        assert!(matches!(host.join().unwrap(), PairOutcome::Approved { .. }));
    }

    #[test]
    fn both_approve_pairs_with_matching_codes() {
        let (cout, hout, ccode, hcode, cid, hid) = run_pairing(true, true);
        assert_eq!(ccode, hcode);
        assert_eq!(ccode.len(), 7);
        assert_eq!(
            cout,
            PairOutcome::Approved { peer_public: *hid.public_key(), peer_name: "Customer PC".into() }
        );
        assert_eq!(
            hout,
            PairOutcome::Approved { peer_public: *cid.public_key(), peer_name: "Technician PC".into() }
        );
    }

    #[test]
    fn host_rejects() {
        let (cout, hout, ..) = run_pairing(true, false);
        assert_eq!(cout, PairOutcome::Rejected);
        assert_eq!(hout, PairOutcome::Rejected);
    }

    #[test]
    fn controller_cancels() {
        let (cout, hout, ..) = run_pairing(false, true);
        assert_eq!(cout, PairOutcome::Cancelled);
        assert_eq!(hout, PairOutcome::Cancelled);
    }

    #[test]
    fn attacker_in_the_middle_produces_different_codes() {
        // controller <-> attacker <-> host, with the attacker running two pairings.
        let (c, mut a_from_c) = pair_of_streams();
        let (a_to_h, mut h) = pair_of_streams();
        let (cid, hid, aid) = (id(), id(), id());
        let codes = Arc::new(Mutex::new(Vec::<(&str, String)>::new()));

        let k1 = codes.clone();
        let aid1 = aid.clone();
        let attacker_as_host = thread::spawn(move || {
            read_hello(&mut a_from_c).unwrap();
            let _ = pair_as_host(a_from_c, &aid1, "Customer PC", |o| {
                k1.lock().unwrap().push(("attacker-host", o.code.clone()));
                true
            });
        });
        let k2 = codes.clone();
        let aid2 = aid.clone();
        let attacker_as_controller = thread::spawn(move || {
            let _ = pair_as_controller(a_to_h, &aid2, "Technician PC", |o| {
                k2.lock().unwrap().push(("attacker-controller", o.code.clone()));
                true
            });
        });
        let k3 = codes.clone();
        let hid2 = hid.clone();
        let host = thread::spawn(move || {
            read_hello(&mut h).unwrap();
            let mut seen = String::new();
            let _ = pair_as_host(h, &hid2, "Customer PC", |o| {
                seen = o.code.clone();
                false // the customer compares codes, sees a mismatch, rejects
            });
            k3.lock().unwrap().push(("host", seen));
        });
        let mut controller_code = String::new();
        let _ = pair_as_controller(c, &cid, "Technician PC", |o| {
            controller_code = o.code.clone();
            false
        });
        for t in [attacker_as_host, attacker_as_controller, host] {
            t.join().unwrap();
        }
        let host_code = codes.lock().unwrap().iter().find(|(w, _)| *w == "host").unwrap().1.clone();
        assert_ne!(controller_code, host_code, "codes must differ when someone is in the middle");
    }

    #[test]
    fn trusted_session_exchanges_encrypted_messages() {
        let (c, mut s) = pair_of_streams();
        let (cid, hid) = (id(), id());
        let trusted_key = *cid.public_key();
        let hid2 = hid.clone();
        let host = thread::spawn(move || {
            assert_eq!(read_hello(&mut s).unwrap(), Mode::Session);
            let mut ch = accept_trusted(s, &hid2, |k| *k == trusted_key).unwrap();
            let got = ch.recv().unwrap();
            ch.send(b"pong").unwrap();
            got
        });
        let mut ch = connect_trusted(c, &cid, hid.public_key()).unwrap();
        ch.send(b"ping").unwrap();
        assert_eq!(ch.recv().unwrap(), b"pong");
        assert_eq!(host.join().unwrap(), b"ping");
    }

    #[test]
    fn untrusted_or_removed_controller_is_refused() {
        let (c, mut s) = pair_of_streams();
        let (cid, hid) = (id(), id());
        let hid2 = hid.clone();
        let host = thread::spawn(move || {
            read_hello(&mut s).unwrap();
            accept_trusted(s, &hid2, |_| false).err()
        });
        let r = connect_trusted(c, &cid, hid.public_key());
        assert!(matches!(host.join().unwrap(), Some(PairingError::Untrusted)));
        assert!(r.is_err(), "controller must not get a session");
    }

    #[test]
    fn wrong_host_key_fails() {
        let (c, mut s) = pair_of_streams();
        let (cid, hid, other) = (id(), id(), id());
        let hid2 = hid.clone();
        let host = thread::spawn(move || {
            read_hello(&mut s).unwrap();
            accept_trusted(s, &hid2, |_| true).is_err()
        });
        assert!(connect_trusted(c, &cid, other.public_key()).is_err());
        assert!(host.join().unwrap());
    }

    #[test]
    fn rejects_non_uranium_hello() {
        let mut bad: &[u8] = &[0, 5, b'H', b'T', b'T', b'P', b'/'];
        assert!(read_hello(&mut bad).is_err());
    }
}
