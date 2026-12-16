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
    /// When each paired controller last had a connection written to the audit log.
    contact_logged: Arc<Mutex<HashMap<String, Instant>>>,
    /// Internet connections through the owner's connection server (ADR-007), if set up.
    internet: std::sync::OnceLock<Arc<crate::net::Net>>,
    /// Built-in Internet connections through free public servers (ADR-008).
    public: std::sync::OnceLock<Arc<crate::public::PublicNet>>,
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
            contact_logged: Arc::new(Mutex::new(HashMap::new())),
            internet: std::sync::OnceLock::new(),
            public: std::sync::OnceLock::new(),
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

    fn lan_lookup_allowed(&self) -> Result<(), String> {
        if force_internet() { Err("LAN lookups are off (URANIUM_FORCE_INTERNET).".into()) } else { Ok(()) }
    }

    pub fn set_internet(&self, net: Arc<crate::net::Net>) {
        let _ = self.internet.set(net);
    }

    pub fn set_public(&self, public: Arc<crate::public::PublicNet>) {
        let _ = self.public.set(public);
    }

    /// Host side: a connection that arrived through the connection server. Handled
    /// exactly like a LAN connection (same pairing approval and session rules).
    pub fn handle_relayed(&self, stream: TcpStream) {
        let addr = stream.peer_addr().unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
        self.host_ctx().handle(stream, addr);
    }

    /// Internet path: the built-in online servers first (no setup), then the owner's own
    /// connection server if one is set up. `Err("")` means no Internet path is on.
    fn internet_stream(&self, digits: &str) -> Result<TcpStream, String> {
        let mut last = String::new();
        if let Some(p) = self.public.get().filter(|p| p.is_enabled()) {
            match p.connect(digits) {
                Ok(s) => return Ok(s),
                Err(e) => last = e,
            }
        }
        if let Some(net) = self.internet.get().filter(|n| n.is_configured()) {
            let s = net.connect(digits)?;
            tracing::info!(device_id = %format_device_id(digits), "connected through the connection server");
            return Ok(s);
        }
        Err(last)
    }

    fn host_ctx(&self) -> HostCtx {
        HostCtx {
            identity: self.identity.clone(),
            trust: self.trust.clone(),
            audit: self.audit.clone(),
            notify: self.notify.clone(),
            name: self.name.clone(),
            pending: self.pending.clone(),
            busy: self.pairing_busy.clone(),
            sessions: self.sessions.clone(),
            contact_logged: self.contact_logged.clone(),
        }
    }

    fn spawn_accept_loop(&self, listener: TcpListener, stop: Arc<AtomicBool>) {
        let ctx = self.host_ctx();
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
    pub fn pair_with_target(&self, target: &str, password: Option<&str>) -> Result<PairResult, String> {
        let password = password.filter(|p| !p.is_empty());
        if password.is_some() && normalize_device_id(target).is_none() {
            return Err("To pair with a password, type the other PC's Device ID (not its IP address).".into());
        }
        match normalize_device_id(target) {
            Some(digits) => match self.lan_lookup_allowed().and_then(|_| self.find_device(&digits, Duration::from_secs(5))) {
                Ok(addr) => {
                    let stream = connect(addr)?;
                    self.pair_over(stream, &addr.to_string(), Some(format_device_id(&digits)), password)
                }
                Err(lan_err) => match self.internet_stream(&digits) {
                    Ok(stream) => self.pair_over(stream, "via connection server", Some(format_device_id(&digits)), password),
                    Err(e) if e.is_empty() => Err(lan_err),
                    Err(e) => Err(e),
                },
            },
            None => self.pair_with(parse_address(target)?, None),
        }
    }

    /// Controller side: pair with the host at `addr`. If `expected_id` is given, the
    /// pairing is cancelled automatically unless the key presented in the handshake
    /// has that Device ID, so a spoofed LAN announcement cannot redirect it.
    pub fn pair_with(&self, addr: SocketAddr, expected_id: Option<String>) -> Result<PairResult, String> {
        if self.pairing_busy.load(Ordering::SeqCst) {
            return Err("Another pairing is already in progress.".into());
        }
        let stream = connect(addr)?;
        self.pair_over(stream, &addr.to_string(), expected_id, None)
    }

    /// Controller side: pairs over an open stream (`addr` is only for the log).
    fn pair_over(
        &self,
        stream: TcpStream,
        addr: &str,
        expected_id: Option<String>,
        password: Option<&str>,
    ) -> Result<PairResult, String> {
        // A password is only ever sent to the PC whose key matches the Device ID typed.
        if password.is_some() && expected_id.is_none() {
            return Err("Pairing with a password needs the Device ID.".into());
        }
        if self.pairing_busy.swap(true, Ordering::SeqCst) {
            return Err("Another pairing is already in progress.".into());
        }
        let _busy = BusyGuard(self.pairing_busy.clone());
        let notify = self.notify.clone();
        let pending = self.pending.clone();
        let mut id_mismatch = false;
        let outcome = pairing::pair_as_controller_with(stream, &self.identity, &(self.name)(), password, |o, with_password| {
            if expected_id.as_ref().is_some_and(|want| *want != o.peer_device_id) {
                id_mismatch = true;
                return false;
            }
            if with_password {
                // No codes to compare: the Device ID check above is the identity check.
                return true;
            }
            pending.ask(&notify, "pairing-code", o)
        });
        let rejected_with_password = password.is_some() && matches!(outcome, Ok(PairOutcome::Rejected));
        let result = self.finish_pairing(outcome, PeerRole::Host, addr);
        if rejected_with_password {
            return Err("The other PC refused the access password. Check it, or wait a minute after several wrong tries.".into());
        }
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
        finish_pairing(&self.trust, &self.audit, &self.notify, outcome, role, addr, None)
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
        // If neither works and Internet connections are set up, go through the server.
        let stream = match addr.filter(|_| !force_internet()).map(connect) {
            Some(Ok(s)) => s,
            _ => match self.lan_lookup_allowed().and_then(|_| self.find_device(device_id, Duration::from_secs(3))).and_then(|found| {
                let s = connect(found)?;
                let _ = self.trust.lock().expect("trust lock").set_last_address(device_id, &found.to_string());
                Ok(s)
            }) {
                Ok(s) => s,
                Err(lan_err) => {
                    let digits = normalize_device_id(device_id).ok_or("Bad Device ID.")?;
                    match self.internet_stream(&digits) {
                        Ok(s) => s,
                        Err(e) if e.is_empty() => return Err(lan_err),
                        Err(e) => return Err(e),
                    }
                }
            },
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

/// Developer builds only: `URANIUM_FORCE_INTERNET=1` skips LAN paths, so the Internet
/// path can be tested with several copies on one PC. Release builds ignore it.
fn force_internet() -> bool {
    cfg!(debug_assertions) && std::env::var("URANIUM_FORCE_INTERNET").is_ok_and(|v| v == "1")
}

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
    detail: Option<&str>,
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
                detail,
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
    contact_logged: Arc<Mutex<HashMap<String, Instant>>>,
}

/// Paired PCs check every half minute whether this host is online. Their connections
/// still go to the audit log, but at most once per PC in this window, so the log keeps
/// a record of contact without filling up. Session requests are always logged.
const CONTACT_LOG_EVERY: Duration = Duration::from_secs(15 * 60);

/// True when a connection from `device_id` should be written to the audit log now.
fn should_log_contact(seen: &mut HashMap<String, Instant>, device_id: &str, now: Instant) -> bool {
    seen.retain(|_, at| now.duration_since(*at) < CONTACT_LOG_EVERY);
    if seen.contains_key(device_id) {
        return false;
    }
    seen.insert(device_id.to_string(), now);
    true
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
                let sessions = self.sessions.clone();
                let audit = self.audit.clone();
                let mut by_password = false;
                let outcome = pairing::pair_as_host_with(stream, &self.identity, &(self.name)(), |o, password| match password {
                    // The owner's access password approves the pairing with nobody at this PC.
                    Some(p) => match sessions.check_access(p) {
                        crate::access::Check::Allowed => {
                            by_password = true;
                            true
                        }
                        why => {
                            audit.record(
                                Event::PairingRejected,
                                Peer { device_id: Some(&o.peer_device_id), name: Some(&o.peer_name), address: Some(&addr_s) },
                                Some(match why {
                                    crate::access::Check::LockedOut => "access password locked after repeated failures",
                                    crate::access::Check::NotSet => "access password used but none is set",
                                    _ => "wrong access password",
                                }),
                            );
                            false
                        }
                    },
                    None => pending.ask(&notify, "pairing-request", o),
                });
                let detail = by_password.then_some("approved by access password");
                let _ = finish_pairing(&self.trust, &self.audit, &self.notify, outcome, PeerRole::Controller, &addr_s, detail);
            }
            Mode::Session => {
                let trust = self.trust.clone();
                let result = pairing::accept_trusted(stream, &self.identity, |k| {
                    trust.lock().expect("trust lock").find_by_key(k).is_some_and(|d| d.role == PeerRole::Controller)
                });
                match result {
                    Ok(mut ch) => {
                        let id = device_id_for(ch.peer_public());
                        let log = should_log_contact(&mut self.contact_logged.lock().expect("contact lock"), &id, Instant::now());
                        if log {
                            self.audit.record(
                                Event::TrustedConnectionAccepted,
                                Peer { device_id: Some(&id), address: Some(&addr_s), ..Default::default() },
                                None,
                            );
                        }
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

#[cfg(test)]
mod contact_tests {
    use super::*;

    #[test]
    fn contact_is_logged_once_per_window_per_pc() {
        let mut seen = HashMap::new();
        let t0 = Instant::now();
        assert!(should_log_contact(&mut seen, "111", t0));
        assert!(!should_log_contact(&mut seen, "111", t0 + Duration::from_secs(30)));
        assert!(should_log_contact(&mut seen, "222", t0 + Duration::from_secs(30)), "other PCs are separate");
        assert!(should_log_contact(&mut seen, "111", t0 + CONTACT_LOG_EVERY), "logged again after the window");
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
        identity: Arc<Identity>,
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
        let lan = Arc::new(Lan::new(identity.clone(), trust.clone(), audit, notify, Arc::new(move || name.to_string()), pending, sessions));
        *slot.lock().unwrap() = Some(lan.pending.clone());
        Side { lan, sessions: sessions_keep, trust, access, answer: answer_flag, identity, _dir: dir }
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

    #[test]
    fn pairing_with_access_password_needs_no_one_at_the_host() {
        // The host user would press Deny on every prompt.
        let host = side("Home PC", false);
        let controller = side("Technician PC", true);
        let port = free_port();
        host.lan.start_on(format!("127.0.0.1:{port}").parse().unwrap(), false).unwrap();
        let addr = format!("127.0.0.1:{port}");
        let host_id = host.identity.device_id();
        let pair = |pw: Option<&str>, id: Option<String>| {
            let s = connect(addr.parse().unwrap()).unwrap();
            controller.lan.pair_over(s, &addr, id, pw)
        };

        // A password is never sent without a Device ID to check the key against.
        assert!(pair(Some("letmein123"), None).is_err());
        // No password set on the host: refused, nothing stored.
        let e = pair(Some("letmein123"), Some(host_id.clone())).unwrap_err();
        assert!(e.contains("refused the access password"), "{e}");
        host.access.set(Some("letmein123")).unwrap();
        let e = pair(Some("wrongpass1"), Some(host_id.clone())).unwrap_err();
        assert!(e.contains("refused the access password"), "{e}");
        thread::sleep(Duration::from_millis(200));
        assert!(host.trust.lock().unwrap().list().is_empty());
        assert!(controller.trust.lock().unwrap().list().is_empty());

        // The right password pairs with no prompt, and then a session starts with it too.
        let r = pair(Some("letmein123"), Some(host_id.clone())).unwrap();
        assert!(matches!(r, PairResult::Paired { .. }));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(host.trust.lock().unwrap().list().len(), 1);
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let info = controller.sessions.controller_start(ch, false, Some("letmein123".into())).unwrap();
        controller.sessions.end(info.id, "test done");
        thread::sleep(Duration::from_millis(300));
        host.lan.stop_hosting();
    }

    /// End to end through a real connection server. Needs the relay built:
    /// `URANIUM_RELAY_BIN=..\..\relay\target\debug\uranium-relay.exe cargo test -- --ignored internet`
    #[test]
    #[ignore]
    fn internet_pair_and_session_through_relay() {
        use std::io::BufRead;
        let bin = std::env::var("URANIUM_RELAY_BIN").expect("set URANIUM_RELAY_BIN");
        let relay_dir = tempfile::tempdir().unwrap();
        let code_file = relay_dir.path().join("code.txt");
        std::fs::write(&code_file, "test-access-code-123").unwrap();
        let port = free_port();
        let mut child = std::process::Command::new(bin)
            .args(["--listen", &format!("127.0.0.1:{port}"), "--data"])
            .arg(relay_dir.path())
            .arg("--access-code-file")
            .arg(&code_file)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let (link_tx, link_rx) = std::sync::mpsc::channel();
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        thread::spawn(move || {
            for l in out.lines().map_while(Result::ok) {
                if l.trim().starts_with("uranium://") {
                    let _ = link_tx.send(l.trim().to_string());
                }
            }
        });
        let link: String = link_rx.recv_timeout(Duration::from_secs(10)).expect("server link");

        let host = side("Customer PC", true);
        let controller = side("Technician PC", true);
        for s in [&host, &controller] {
            let net = crate::net::Net::load(s.identity.clone(), s._dir.path());
            let lan = s.lan.clone();
            net.set_incoming(Arc::new(move |stream| lan.handle_relayed(stream)));
            s.lan.set_internet(net.clone());
            net.configure(&link, Some("test-access-code-123")).unwrap();
        }
        let host_net = host.lan.internet.get().unwrap().clone();
        for _ in 0..50 {
            if host_net.status().online {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(host_net.status().online, "host registered: {:?}", host_net.status().error);

        // Neither PC is hosting on the LAN, so this can only work through the server.
        let host_id = host.identity.device_id();
        let r = controller.lan.pair_with_target(&host_id, None).unwrap();
        assert!(matches!(r, PairResult::Paired { .. }), "paired through the server");
        thread::sleep(Duration::from_millis(200));

        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let info = controller.sessions.controller_start(ch, false, None).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(host.sessions.list().len(), 1);
        controller.sessions.end(info.id, "test done");
        thread::sleep(Duration::from_millis(300));
        assert!(host.sessions.list().is_empty());

        // A wrong access code is refused by the server.
        let bad = crate::net::Net::load(controller.identity.clone(), relay_dir.path());
        bad.configure(&link, Some("wrong-code-000000")).unwrap();
        assert!(bad.connect(&host_id.replace(' ', "")).unwrap_err().contains("access code"));
        let _ = child.kill();
    }

    /// The home-PC flow through the real built-in online servers: pair with the access
    /// password (nobody at the host), then a session with it. Needs the Internet:
    /// `cargo test --lib -- --ignored online_servers --nocapture`
    #[test]
    #[ignore]
    fn online_servers_pair_with_password_and_session() {
        let host = side("Home PC", false); // nobody there: every prompt is denied
        let controller = side("Work PC", true);
        for s in [&host, &controller] {
            let p = crate::public::PublicNet::new(&s.identity);
            let lan = s.lan.clone();
            p.set_incoming(Arc::new(move |stream| lan.handle_relayed(stream)));
            s.lan.set_public(p.clone());
            p.set_enabled(true);
        }
        host.access.set(Some("home-password-1")).unwrap();
        let t0 = std::time::Instant::now();
        while !(host.lan.public.get().unwrap().status().online && controller.lan.public.get().unwrap().status().online)
            && t0.elapsed() < Duration::from_secs(20)
        {
            thread::sleep(Duration::from_millis(200));
        }
        let host_id = host.identity.device_id();

        // Neither PC is hosting on the LAN, so this can only work through the online servers.
        let t = std::time::Instant::now();
        let r = controller.lan.pair_with_target(&host_id, Some("home-password-1")).unwrap();
        assert!(matches!(r, PairResult::Paired { .. }), "paired through the online servers");
        println!("paired in {:?} (includes the 5 s LAN search)", t.elapsed());
        thread::sleep(Duration::from_millis(300));

        let t = std::time::Instant::now();
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        let info = controller.sessions.controller_start(ch, false, Some("home-password-1".into())).unwrap();
        println!("session started in {:?} (includes the 3 s LAN search)", t.elapsed());
        thread::sleep(Duration::from_millis(800));
        assert_eq!(host.sessions.list().len(), 1, "host shows the session");
        controller.sessions.end(info.id, "test done");
        thread::sleep(Duration::from_millis(1500));
        assert!(host.sessions.list().is_empty(), "host ends too");

        // A wrong password is refused, through the online servers too.
        let ch = controller.lan.connect_paired(&host_id).unwrap();
        assert!(controller.sessions.controller_start(ch, false, Some("wrong-password".into())).is_err());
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
