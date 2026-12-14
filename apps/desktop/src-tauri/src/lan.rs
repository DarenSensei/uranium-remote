//! LAN hosting, discovery and pairing orchestration (Sprint 2, task S2-5).
//!
//! - The host listens on TCP port 47821 only while the user has turned on
//!   "Accept connections". Turning it off closes the listener and stops announcing.
//! - While hosting, the device announces `_uranium._tcp.local.` over mDNS with its
//!   display name and device ID (both public). Discovery only lists; it grants nothing.
//! - Only one pairing request is handled at a time. Others are refused.
//! - Every pairing decision waits for a person, with a 60-second limit.

use crate::audit::{AuditLog, Event, Peer, now_secs};
use crate::identity::{Identity, device_id_for};
use crate::pairing::{self, Channel, Mode, PairOutcome, PairingError};
use crate::session::Sessions;
use crate::trust::{PeerRole, TrustStore};
use serde::Serialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 47821;
const SERVICE_TYPE: &str = "_uranium._tcp.local.";
const DECISION_TIMEOUT: Duration = Duration::from_secs(60);
const IO_TIMEOUT: Duration = Duration::from_secs(90);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends an event to the UI: (event name, JSON payload).
pub type Notify = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;
/// Returns this device's current display name.
pub type NameFn = Arc<dyn Fn() -> String + Send + Sync>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredHost {
    pub name: String,
    pub device_id: String,
    pub address: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostingStatus {
    pub enabled: bool,
    pub port: u16,
    pub addresses: Vec<String>,
    pub announced: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum PairResult {
    Paired { device_id: String, name: String },
    Rejected,
    Cancelled,
}

/// Decisions waiting for a person, keyed by request ID.
#[derive(Default)]
pub struct Pending {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::Sender<bool>>>,
}

impl Pending {
    /// Shows `offer` through `event` and blocks until answered or timed out (= no).
    pub fn ask<T: Serialize>(&self, notify: &Notify, event: &str, offer: &T) -> bool {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().expect("pending lock").insert(id, tx);
        let mut payload = serde_json::to_value(offer).unwrap_or_default();
        payload["requestId"] = id.into();
        payload["expiresInSecs"] = DECISION_TIMEOUT.as_secs().into();
        notify(event, payload);
        let answer = rx.recv_timeout(DECISION_TIMEOUT);
        self.waiting.lock().expect("pending lock").remove(&id);
        match answer {
            Ok(ok) => ok,
            Err(_) => {
                notify("pairing-closed", serde_json::json!({ "requestId": id, "reason": "timeout" }));
                false
            }
        }
    }

    /// Delivers a person's answer. Returns false if the request is no longer waiting.
    pub fn answer(&self, id: u64, ok: bool) -> bool {
        match self.waiting.lock().expect("pending lock").remove(&id) {
            Some(tx) => tx.send(ok).is_ok(),
            None => false,
        }
    }
}

struct Hosting {
    stop: Arc<AtomicBool>,
    port: u16,
    mdns: Option<(mdns_sd::ServiceDaemon, String)>,
}

pub struct Lan {
    identity: Arc<Identity>,
    trust: Arc<Mutex<TrustStore>>,
    audit: Arc<AuditLog>,
    notify: Notify,
    name: NameFn,
    pub pending: Arc<Pending>,
    sessions: Arc<Sessions>,
    hosting: Mutex<Option<Hosting>>,
    pairing_busy: Arc<AtomicBool>,
}

/// Clears the busy flag however a pairing ends.
struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Accepts `192.168.1.20` or `192.168.1.20:47821`. Host names are not accepted, so no
/// DNS lookup can redirect a pairing.
pub fn parse_address(input: &str) -> Result<SocketAddr, String> {
    let s = input.trim();
    if let Ok(a) = s.parse::<SocketAddr>() {
        return Ok(a);
    }
    s.parse::<IpAddr>()
        .map(|ip| SocketAddr::new(ip, DEFAULT_PORT))
        .map_err(|_| "Enter a 9-digit Device ID such as 594 515 446, or an IP address such as 192.168.1.20.".to_string())
}

/// Accepts `594515446`, `594 515 446` or `594-515-446`; returns the 9 digits.
pub fn normalize_device_id(input: &str) -> Option<String> {
    let s = input.trim();
    if !s.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-') {
        return None;
    }
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 9).then_some(digits)
}

fn format_device_id(digits: &str) -> String {
    format!("{} {} {}", &digits[0..3], &digits[3..6], &digits[6..9])
}

fn local_ipv4s() -> Vec<String> {
    // Asks the OS which local address would route to a LAN address; no packet is sent.
    let mut out = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("192.168.0.1:9").is_ok()
        && let Ok(addr) = sock.local_addr()
    {
        out.push(addr.ip().to_string());
    }
    out
}

impl Lan {
    pub fn new(
        identity: Arc<Identity>,
        trust: Arc<Mutex<TrustStore>>,
        audit: Arc<AuditLog>,
        notify: Notify,
        name: NameFn,
        pending: Arc<Pending>,
        sessions: Arc<Sessions>,
    ) -> Self {
        Self {
            identity,
            trust,
            audit,
            notify,
            name,
            pending,
            sessions,
            hosting: Mutex::new(None),
            pairing_busy: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn status(&self) -> HostingStatus {
        let h = self.hosting.lock().expect("hosting lock");
        HostingStatus {
            enabled: h.is_some(),
            port: h.as_ref().map(|h| h.port).unwrap_or(DEFAULT_PORT),
            addresses: if h.is_some() { local_ipv4s() } else { Vec::new() },
            announced: h.as_ref().is_some_and(|h| h.mdns.is_some()),
        }
    }

    pub fn start_hosting(&self, port: u16) -> Result<HostingStatus, String> {
        self.start_on(SocketAddr::new(IpAddr::from([0, 0, 0, 0]), port), true)
    }

    /// `announce: false` and a loopback address are used by tests, so no firewall
    /// prompt or LAN announcement happens during `cargo test`.
    fn start_on(&self, bind: SocketAddr, announce: bool) -> Result<HostingStatus, String> {
        let port = bind.port();
        {
            let mut h = self.hosting.lock().expect("hosting lock");
            if h.is_some() {
                drop(h);
                return Ok(self.status());
            }
            let listener = TcpListener::bind(bind).map_err(|e| {
                tracing::error!(error = %e, port, "could not listen");
                format!("Could not open port {port}. Another program may be using it.")
            })?;
            listener.set_nonblocking(true).map_err(|e| e.to_string())?;
            let stop = Arc::new(AtomicBool::new(false));
            self.spawn_accept_loop(listener, stop.clone());
            let mdns = if announce { self.announce(port) } else { None };
            *h = Some(Hosting { stop, port, mdns });
        }
        self.audit.record(Event::HostingStarted, Peer::default(), None);
        Ok(self.status())
    }

    pub fn stop_hosting(&self) -> HostingStatus {
        if let Some(h) = self.hosting.lock().expect("hosting lock").take() {
            h.stop.store(true, Ordering::SeqCst);
            if let Some((daemon, fullname)) = h.mdns {
                let _ = daemon.unregister(&fullname);
                let _ = daemon.shutdown();
            }
            self.audit.record(Event::HostingStopped, Peer::default(), None);
        }
        self.status()
    }

    fn announce(&self, port: u16) -> Option<(mdns_sd::ServiceDaemon, String)> {
        let id_digits: String = self.identity.device_id().chars().filter(char::is_ascii_digit).collect();
        let result = (|| -> Result<_, mdns_sd::Error> {
            let daemon = mdns_sd::ServiceDaemon::new()?;
            let host = format!("uranium-{id_digits}.local.");
            let name = (self.name)();
            let props = [("name", name.as_str()), ("id", id_digits.as_str()), ("v", "1")];
            let info = mdns_sd::ServiceInfo::new(SERVICE_TYPE, &id_digits, &host, "", port, &props[..])?
                .enable_addr_auto();
            let fullname = info.get_fullname().to_string();
            daemon.register(info)?;
            Ok((daemon, fullname))
        })();
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!(error = %e, "LAN announcement unavailable; manual address still works");
                None
            }
        }
    }

    fn spawn_accept_loop(&self, listener: TcpListener, stop: Arc<AtomicBool>) {
        let ctx = HostCtx {
            identity: self.identity.clone(),
            trust: self.trust.clone(),
            audit: self.audit.clone(),
            notify: self.notify.clone(),
            name: self.name.clone(),
            pending: self.pending.clone(),
            busy: self.pairing_busy.clone(),
            sessions: self.sessions.clone(),
        };
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, addr)) => {
                        let ctx = ctx.clone();
                        thread::spawn(move || ctx.handle(stream, addr));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(100));
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "accept failed");
                        thread::sleep(Duration::from_millis(250));
                    }
                }
            }
            tracing::info!("listener closed");
        });
    }

    /// Looks for hosts on the LAN for `wait`. Skips this device.
    pub fn discover(&self, wait: Duration) -> Result<Vec<DiscoveredHost>, String> {
        self.browse(wait, None)
    }

    /// Finds the LAN address currently announced for a 9-digit device ID.
    /// The answer is only a hint: mDNS is not authenticated, so callers must check the
    /// key in the handshake (pairing compares the device ID, reconnect pins the key).
    pub fn find_device(&self, device_id: &str, wait: Duration) -> Result<SocketAddr, String> {
        let digits = normalize_device_id(device_id).ok_or("A Device ID has 9 digits, for example 594 515 446.")?;
        let found = self.browse(wait, Some(&digits))?;
        let host = found.into_iter().find(|h| h.device_id.replace(' ', "") == digits).ok_or_else(|| {
            format!(
                "No PC with Device ID {} was found on this network. Check that it is on the same network and has \"Accept connections\" turned on.",
                format_device_id(&digits)
            )
        })?;
        host.address.parse().map_err(|_| "The PC announced a bad address.".to_string())
    }

    fn browse(&self, wait: Duration, stop_at: Option<&str>) -> Result<Vec<DiscoveredHost>, String> {
        let daemon = mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?;
        let rx = daemon.browse(SERVICE_TYPE).map_err(|e| e.to_string())?;
        let me: String = self.identity.device_id().chars().filter(char::is_ascii_digit).collect();
        let deadline = Instant::now() + wait;
        let mut found: HashMap<String, DiscoveredHost> = HashMap::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                    let Some(id) = info.get_property_val_str("id").map(str::to_string) else { continue };
                    if id == me || id.len() != 9 || !id.chars().all(|c| c.is_ascii_digit()) {
                        continue;
                    }
                    let Some(ip) = info.get_addresses_v4().into_iter().next() else { continue };
                    let name = crate::trust::clean_name(info.get_property_val_str("name").unwrap_or(""));
                    let device_id = format!("{} {} {}", &id[0..3], &id[3..6], &id[6..9]);
                    let done = stop_at == Some(id.as_str());
                    found.insert(
                        id,
                        DiscoveredHost { name, device_id, address: SocketAddr::new(ip.into(), info.get_port()).to_string() },
                    );
                    if done {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.stop_browse(SERVICE_TYPE);
        let _ = daemon.shutdown();
        let mut list: Vec<_> = found.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    /// Controller side: pair with a host given by Device ID (looked up on the LAN) or
    /// by IP address. Blocks until done.
    pub fn pair_with_target(&self, target: &str) -> Result<PairResult, String> {
        match normalize_device_id(target) {
            Some(digits) => {
                let addr = self.find_device(&digits, Duration::from_secs(5))?;
                self.pair_with(addr, Some(format_device_id(&digits)))
            }
            None => self.pair_with(parse_address(target)?, None),
        }
    }

    /// Controller side: pair with the host at `addr`. If `expected_id` is given, the
    /// pairing is cancelled automatically unless the key presented in the handshake
    /// has that Device ID, so a spoofed LAN announcement cannot redirect it.
    pub fn pair_with(&self, addr: SocketAddr, expected_id: Option<String>) -> Result<PairResult, String> {
        if self.pairing_busy.swap(true, Ordering::SeqCst) {
            return Err("Another pairing is already in progress.".into());
        }
        let _busy = BusyGuard(self.pairing_busy.clone());
        let stream = connect(addr)?;
        let notify = self.notify.clone();
        let pending = self.pending.clone();
        let mut id_mismatch = false;
        let outcome = pairing::pair_as_controller(stream, &self.identity, &(self.name)(), |o| {
            if expected_id.as_ref().is_some_and(|want| *want != o.peer_device_id) {
                id_mismatch = true;
                return false;
            }
            pending.ask(&notify, "pairing-code", o)
        });
        let addr_s = addr.to_string();
        let result = self.finish_pairing(outcome, PeerRole::Host, &addr_s);
        if id_mismatch {
            tracing::warn!(%addr, "device at address did not have the requested Device ID");
            return Err("The PC that answered does not have that Device ID. Pairing was cancelled.".into());
        }
        result
    }

    fn finish_pairing(
        &self,
        outcome: Result<PairOutcome, PairingError>,
        role: PeerRole,
        addr: &str,
    ) -> Result<PairResult, String> {
        finish_pairing(&self.trust, &self.audit, &self.notify, outcome, role, addr)
    }

    /// Controller side: confirm a paired host still accepts this device, without a code.
    pub fn test_connection(&self, device_id: &str) -> Result<(), String> {
        self.connect_paired(device_id).map(|_| ())
    }

    /// Opens a trusted channel to a paired host and waits for its ready message.
    pub fn connect_paired(&self, device_id: &str) -> Result<Channel<TcpStream>, String> {
        let (key, addr) = {
            let trust = self.trust.lock().expect("trust lock");
            let d = trust
                .list()
                .iter()
                .find(|d| d.device_id == device_id && d.role == PeerRole::Host)
                .ok_or("That device is not a paired host.")?;
            let key: [u8; 32] = crate::identity::from_hex(&d.public_key)
                .and_then(|k| k.try_into().ok())
                .ok_or("Stored key is damaged.")?;
            (key, d.last_address.as_deref().and_then(|a| parse_address(a).ok()))
        };
        // Try the last known address first; if it fails (for example the router gave the
        // PC a new IP), look the Device ID up on the LAN. The key is pinned either way.
        let stream = match addr.map(connect) {
            Some(Ok(s)) => s,
            _ => {
                let found = self.find_device(device_id, Duration::from_secs(4))?;
                let s = connect(found)?;
                let _ = self.trust.lock().expect("trust lock").set_last_address(device_id, &found.to_string());
                s
            }
        };
        let mut ch = pairing::connect_trusted(stream, &self.identity, &key).map_err(|e| {
            tracing::warn!(error = %e, "trusted connection failed");
            "The host did not accept this device. It may have removed the pairing, or it is not accepting connections.".to_string()
        })?;
        let hello = ch.recv().map_err(|_| "The host closed the connection.".to_string())?;
        if hello != HOST_HELLO {
            return Err("Unexpected reply from the host.".into());
        }
        Ok(ch)
    }
}

const HOST_HELLO: &[u8] = b"uranium-remote/host-ready/v1";

fn connect(addr: SocketAddr) -> Result<TcpStream, String> {
    let s = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| {
        tracing::info!(error = %e, %addr, "connect failed");
        format!("Could not reach {addr}. Check the address and that the other PC is accepting connections.")
    })?;
    s.set_read_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
    Ok(s)
}

fn finish_pairing(
    trust: &Mutex<TrustStore>,
    audit: &AuditLog,
    notify: &Notify,
    outcome: Result<PairOutcome, PairingError>,
    role: PeerRole,
    addr: &str,
) -> Result<PairResult, String> {
    let peer_addr = Some(addr);
    match outcome {
        Ok(PairOutcome::Approved { peer_public, peer_name }) => {
            let device_id = device_id_for(&peer_public);
            trust
                .lock()
                .expect("trust lock")
                .add(&peer_public, &peer_name, role, now_secs(), Some(addr.to_string()))
                .map_err(|e| {
                    tracing::error!(error = %e, "could not save trusted device");
                    "Pairing succeeded but could not be saved. Details are in the app log.".to_string()
                })?;
            audit.record(
                Event::PairingApproved,
                Peer { device_id: Some(&device_id), name: Some(&peer_name), address: peer_addr },
                None,
            );
            notify("trusted-changed", serde_json::Value::Null);
            Ok(PairResult::Paired { device_id, name: peer_name })
        }
        Ok(PairOutcome::Rejected) => {
            audit.record(Event::PairingRejected, Peer { address: peer_addr, ..Default::default() }, None);
            Ok(PairResult::Rejected)
        }
        Ok(PairOutcome::Cancelled) => {
            audit.record(Event::PairingCancelled, Peer { address: peer_addr, ..Default::default() }, None);
            Ok(PairResult::Cancelled)
        }
        Err(e) => {
            audit.record(Event::PairingFailed, Peer { address: peer_addr, ..Default::default() }, Some(&e.to_string()));
            Err("Pairing failed. The connection was closed or the check did not pass.".into())
        }
    }
}

#[derive(Clone)]
struct HostCtx {
    identity: Arc<Identity>,
    trust: Arc<Mutex<TrustStore>>,
    audit: Arc<AuditLog>,
    notify: Notify,
    name: NameFn,
    pending: Arc<Pending>,
    busy: Arc<AtomicBool>,
    sessions: Arc<Sessions>,
}

impl HostCtx {
    fn handle(&self, mut stream: TcpStream, addr: SocketAddr) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let addr_s = addr.to_string();
        let mode = match pairing::read_hello(&mut stream) {
            Ok(m) => m,
            Err(e) => {
                tracing::info!(error = %e, %addr, "ignored connection");
                return;
            }
        };
        match mode {
            Mode::Pair => {
                if self.busy.swap(true, Ordering::SeqCst) {
                    tracing::info!(%addr, "pairing refused: another pairing is in progress");
                    return;
                }
                let _busy = BusyGuard(self.busy.clone());
                self.audit.record(Event::PairingRequested, Peer { address: Some(&addr_s), ..Default::default() }, None);
                let notify = self.notify.clone();
                let pending = self.pending.clone();
                let outcome = pairing::pair_as_host(stream, &self.identity, &(self.name)(), |o| {
                    pending.ask(&notify, "pairing-request", o)
                });
                let _ = finish_pairing(&self.trust, &self.audit, &self.notify, outcome, PeerRole::Controller, &addr_s);
            }
            Mode::Session => {
                let trust = self.trust.clone();
                let result = pairing::accept_trusted(stream, &self.identity, |k| {
                    trust.lock().expect("trust lock").find_by_key(k).is_some_and(|d| d.role == PeerRole::Controller)
                });
                match result {
                    Ok(mut ch) => {
                        let id = device_id_for(ch.peer_public());
                        self.audit.record(
                            Event::TrustedConnectionAccepted,
                            Peer { device_id: Some(&id), address: Some(&addr_s), ..Default::default() },
                            None,
                        );
                        if ch.send(HOST_HELLO).is_ok() {
                            let ip = ch.local_ip().unwrap_or(addr.ip());
                            self.sessions.host_accept(ch, ip);
                        }
                    }
                    Err(PairingError::Untrusted) => self.audit.record(
                        Event::UntrustedConnectionRefused,
                        Peer { address: Some(&addr_s), ..Default::default() },
                        None,
                    ),
                    Err(e) => tracing::info!(error = %e, %addr, "trusted handshake failed"),
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    struct Side {
        lan: Arc<Lan>,
        sessions: Arc<Sessions>,
        trust: Arc<Mutex<TrustStore>>,
        access: Arc<crate::access::Access>,
        answer: Arc<std::sync::atomic::AtomicBool>,
        _dir: tempfile::TempDir,
    }

    /// A device whose UI answers every pairing question with `answer`.
    fn side(name: &'static str, answer: bool) -> Side {
        let dir = tempfile::tempdir().unwrap();
        let identity = Arc::new(Identity::generate().unwrap());
        let (store, _) = TrustStore::load(&dir.path().join(crate::trust::FILE_NAME));
        let trust = Arc::new(Mutex::new(store));
        let audit = Arc::new(AuditLog::new(dir.path()));
        let slot: Arc<Mutex<Option<Arc<Pending>>>> = Arc::new(Mutex::new(None));
        let slot2 = slot.clone();
        let answer_flag = Arc::new(std::sync::atomic::AtomicBool::new(answer));
        let answer_now = answer_flag.clone();
        let notify: Notify = Arc::new(move |event, payload| {
            if event == "pairing-request" || event == "pairing-code" || event == "session-request" {
                let id = payload["requestId"].as_u64().unwrap();
                let pending = slot2.lock().unwrap().clone().unwrap();
                let answer = answer_now.load(std::sync::atomic::Ordering::SeqCst);
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(20));
                    pending.answer(id, answer);
                });
            }
        });
        let pending = Arc::new(Pending::default());
        let access = Arc::new(crate::access::Access::load(dir.path()));
        let sessions =
            Arc::new(Sessions::new(trust.clone(), audit.clone(), notify.clone(), pending.clone(), access.clone(), Arc::new(|| false)));
        let sessions_keep = sessions.clone();
        let lan = Arc::new(Lan::new(identity, trust.clone(), audit, notify, Arc::new(move || name.to_string()), pending, sessions));
        *slot.lock().unwrap() = Some(lan.pending.clone());
        Side { lan, sessions: sessions_keep, trust, access, answer: answer_flag, _dir: dir }
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn pair_then_reconnect_then_revoke() {
        let host = side("Customer PC", true);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

        let r = controller.lan.pair_with(addr, None).unwrap();
        assert!(matches!(r, PairResult::Paired { ref name, .. } if name == "Customer PC"));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(host.trust.lock().unwrap().list().len(), 1);
        let host_entry = controller.trust.lock().unwrap().list()[0].clone();

        // Reconnect with no code.
        controller.lan.test_connection(&host_entry.device_id).unwrap();

        // Host removes the controller: reconnect is refused.
        let ctrl_id = host.trust.lock().unwrap().list()[0].device_id.clone();
        host.trust.lock().unwrap().remove(&ctrl_id).unwrap();
        assert!(controller.lan.test_connection(&host_entry.device_id).is_err());

        host.lan.stop_hosting();
        thread::sleep(Duration::from_millis(300));
        assert!(controller.lan.pair_with(addr, None).is_err(), "closed listener refuses");
    }

    #[test]
    fn host_rejection_stores_nothing() {
        let host = side("Customer PC", false);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        let r = controller.lan.pair_with(format!("127.0.0.1:{port}").parse().unwrap(), None).unwrap();
        assert!(matches!(r, PairResult::Rejected));
        thread::sleep(Duration::from_millis(200));
        assert!(host.trust.lock().unwrap().list().is_empty());
        assert!(controller.trust.lock().unwrap().list().is_empty());
        host.lan.stop_hosting();
    }

    #[test]
    fn wrong_device_id_at_address_is_cancelled_and_stores_nothing() {
        let host = side("Customer PC", true);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        let r = controller.lan.pair_with(format!("127.0.0.1:{port}").parse().unwrap(), Some("000 000 000".into()));
        assert!(r.is_err());
        thread::sleep(Duration::from_millis(200));
        assert!(controller.trust.lock().unwrap().list().is_empty());
        assert!(host.trust.lock().unwrap().list().is_empty());
        host.lan.stop_hosting();
    }

    #[test]
    fn attended_session_allow_then_end_and_deny() {
        // View-only, so the test never moves the real mouse.
        let host = side("Customer PC", true);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        controller.lan.pair_with(format!("127.0.0.1:{port}").parse().unwrap(), None).unwrap();
        thread::sleep(Duration::from_millis(200));
        let host_id = controller.trust.lock().unwrap().list()[0].device_id.clone();

        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let info = controller.sessions.controller_start(ch, false, None).unwrap();
        assert_eq!(info.role, "controller");
        assert!(!info.control);
        thread::sleep(Duration::from_millis(200));
        let h = host.sessions.list().pop().expect("host sees the session");
        assert_eq!((h.role, h.peer_name.as_str()), ("host", "Technician PC"));

        // Only one session per PC pair and direction.
        let ch2 = controller.lan.connect_paired(&host_id).unwrap();
        assert!(controller.sessions.controller_start(ch2, false, None).is_err());

        controller.sessions.end(info.id, "test done");
        thread::sleep(Duration::from_millis(500));
        assert!(controller.sessions.list().is_empty());
        assert!(host.sessions.list().is_empty(), "host ends when the controller ends");
        host.lan.stop_hosting();

        // A host that says no.
        let host2 = side("Other PC", false);
        let port2 = free_port();
        host2.lan.start_on(format!("127.0.0.1:{port2}").parse().unwrap(), false).unwrap();
        let ctrl2 = side("Technician PC", true);
        ctrl2.lan.pair_with(format!("127.0.0.1:{port2}").parse().unwrap(), None).unwrap_err_or_pairing_rejected();
        host2.lan.stop_hosting();
    }

    #[test]
    fn access_password_skips_prompt_and_wrong_one_is_refused() {
        let host = side("Customer PC", true);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        controller.lan.pair_with(format!("127.0.0.1:{port}").parse().unwrap(), None).unwrap();
        thread::sleep(Duration::from_millis(200));
        let host_id = controller.trust.lock().unwrap().list()[0].device_id.clone();
        // From now on the host user would press Deny on any prompt.
        host.answer.store(false, std::sync::atomic::Ordering::SeqCst);

        // No password set on the host: a password is refused.
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let e = controller.sessions.controller_start(ch, false, Some("letmein123".into())).unwrap_err();
        assert!(e.contains("no access password"), "{e}");

        host.access.set(Some("letmein123")).unwrap();
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let e = controller.sessions.controller_start(ch, false, Some("wrongpass1".into())).unwrap_err();
        assert!(e.contains("Wrong password"), "{e}");

        // Without a password the prompt is still used (and denied here).
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        assert!(controller.sessions.controller_start(ch, false, None).is_err());

        // The right password starts the session with no prompt.
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let info = controller.sessions.controller_start(ch, false, Some("letmein123".into())).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(host.sessions.list().len(), 1, "host shows the session");
        controller.sessions.end(info.id, "test done");
        thread::sleep(Duration::from_millis(300));

        // Info request: this host shares no wallpaper in tests.
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        assert_eq!(controller.sessions.controller_info(ch).unwrap(), None);
        host.lan.stop_hosting();
    }

    trait RejectedExt {
        fn unwrap_err_or_pairing_rejected(self);
    }
    impl RejectedExt for Result<PairResult, String> {
        fn unwrap_err_or_pairing_rejected(self) {
            assert!(matches!(self, Ok(PairResult::Rejected)), "a host answering no rejects pairing too");
        }
    }

    #[test]
    fn device_id_parsing() {
        assert_eq!(normalize_device_id("594 515 446").as_deref(), Some("594515446"));
        assert_eq!(normalize_device_id("594-515-446").as_deref(), Some("594515446"));
        assert_eq!(normalize_device_id("594515446").as_deref(), Some("594515446"));
        assert!(normalize_device_id("59451544").is_none());
        assert!(normalize_device_id("192.168.1.20").is_none());
    }

    #[test]
    fn address_parsing() {
        assert_eq!(parse_address("192.168.1.20").unwrap().port(), DEFAULT_PORT);
        assert_eq!(parse_address(" 10.0.0.5:5000 ").unwrap().port(), 5000);
        assert!(parse_address("example.com").is_err());
        assert!(parse_address("").is_err());
    }
}
