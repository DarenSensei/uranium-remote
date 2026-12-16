//! Attended remote sessions between paired PCs (Sprint 3, tasks S3-1, S3-3, S3-5).
//!
//! Every session needs the host user's approval, unless the host's owner has set an
//! access password (see `access.rs`) and the paired controller sends it. Pairing alone
//! only lets a PC ask. A banner on the host shows every session either way.
//! Session messages travel inside the Noise channel from ADR-005:
//!
//! ```text
//! controller -> host : Request { control, password? }   (or Info: wallpaper thumbnail)
//! host -> controller : Answer { allowed }            (after the host user decides; 60 s = deny)
//! controller -> host : Offer { sdp }                 (from the WebView2 viewer)
//! host -> controller : SdpAnswer { sdp }             (str0m; video then flows peer to peer)
//! controller -> host : Input { events }              (applied only if control was allowed)
//! either             : Ping every 5 s; End { reason }
//! ```
//!
//! Up to `MAX_SESSIONS` sessions at once, at most one per peer and direction. Either side
//! can end a session; the host releases held keys.

use crate::access::{Access, Check};
use crate::audit::{AuditLog, Event, Peer};
use crate::identity::device_id_for;
use crate::input::{InputEvent, InputGate, MAX_EVENTS_PER_BATCH};
use crate::lan::{Notify, Pending};
use crate::pairing::{Channel, ChannelReader, ChannelWriter};
use crate::trust::{PeerRole, TrustStore};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

const PING_EVERY: Duration = Duration::from_secs(5);
const PEER_SILENT_LIMIT: Duration = Duration::from_secs(20);
const DECISION_WAIT: Duration = Duration::from_secs(75);
pub const MAX_SESSIONS: usize = 10;

/// A password in transit. Never printed: `Debug` shows only that one is present.
#[derive(Serialize, Deserialize, Clone)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Msg {
    Request {
        control: bool,
        /// The host's access password, if the controller's user typed one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<Secret>,
    },
    Answer {
        allowed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Controller asks for the host's card details (wallpaper thumbnail).
    Info,
    /// Host reply; when `thumbnail` is true, the next frame is the JPEG bytes.
    InfoReply { thumbnail: bool },
    Offer { sdp: String },
    SdpAnswer { sdp: String },
    Input { events: Vec<InputEvent> },
    End { reason: String },
    Ping,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: u64,
    /// "host": this PC is being supported. "controller": this PC is giving support.
    pub role: &'static str,
    pub peer_name: String,
    pub peer_device_id: String,
    pub control: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionPrompt<'a> {
    peer_name: &'a str,
    peer_device_id: &'a str,
    control: bool,
}

struct Active {
    id: u64,
    info: SessionInfo,
    writer: Arc<Mutex<ChannelWriter>>,
    stop: Arc<AtomicBool>,
    /// Controller only: SDP answers from the host.
    answers: Option<Arc<Mutex<mpsc::Receiver<String>>>>,
}

pub struct Sessions {
    active: Mutex<std::collections::HashMap<u64, Active>>,
    next_id: AtomicU64,
    trust: Arc<Mutex<TrustStore>>,
    audit: Arc<AuditLog>,
    notify: Notify,
    pending: Arc<Pending>,
    access: Arc<Access>,
    share_wallpaper: ShareFn,
    thumb_cache: Mutex<Option<(std::time::Instant, Option<Vec<u8>>)>>,
}

pub type ShareFn = Arc<dyn Fn() -> bool + Send + Sync>;

fn send(writer: &Mutex<ChannelWriter>, m: &Msg) -> Result<(), String> {
    let bytes = serde_json::to_vec(m).map_err(|e| e.to_string())?;
    writer.lock().expect("writer lock").send(&bytes).map_err(|e| e.to_string())
}

fn recv(reader: &mut ChannelReader) -> Result<Msg, String> {
    let bytes = reader.recv().map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|_| "bad session message".to_string())
}

fn spawn_pinger(writer: Arc<Mutex<ChannelWriter>>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            thread::sleep(PING_EVERY);
            if stop.load(Ordering::Relaxed) || send(&writer, &Msg::Ping).is_err() {
                break;
            }
        }
    });
}

impl Sessions {
    pub fn new(
        trust: Arc<Mutex<TrustStore>>,
        audit: Arc<AuditLog>,
        notify: Notify,
        pending: Arc<Pending>,
        access: Arc<Access>,
        share_wallpaper: ShareFn,
    ) -> Self {
        Self {
            active: Mutex::new(Default::default()),
            next_id: AtomicU64::new(1),
            trust,
            audit,
            notify,
            pending,
            access,
            share_wallpaper,
            thumb_cache: Mutex::new(None),
        }
    }

    /// Checks the owner's access password (also used to pair without a prompt).
    pub fn check_access(&self, password: &str) -> Check {
        self.access.check(password)
    }

    /// The wallpaper thumbnail this host shares, cached for a minute.
    fn own_thumbnail(&self) -> Option<Vec<u8>> {
        if !(self.share_wallpaper)() {
            return None;
        }
        let mut cache = self.thumb_cache.lock().expect("thumb lock");
        if let Some((at, t)) = cache.as_ref()
            && at.elapsed() < Duration::from_secs(60)
        {
            return t.clone();
        }
        #[cfg(windows)]
        let t = crate::desktop::wallpaper_thumbnail();
        #[cfg(not(windows))]
        let t = None;
        *cache = Some((std::time::Instant::now(), t.clone()));
        t
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        let mut v: Vec<_> = self.active.lock().expect("session lock").values().map(|a| a.info.clone()).collect();
        v.sort_by_key(|s| s.id);
        v
    }

    fn has_peer(&self, role: &str, peer_device_id: &str) -> bool {
        self.active
            .lock()
            .expect("session lock")
            .values()
            .any(|a| a.info.role == role && a.info.peer_device_id == peer_device_id)
    }

    fn get(&self, id: u64, role: &str) -> Option<(Arc<Mutex<ChannelWriter>>, SessionInfo, Option<Arc<Mutex<mpsc::Receiver<String>>>>)> {
        let active = self.active.lock().expect("session lock");
        let a = active.get(&id).filter(|a| a.info.role == role)?;
        Some((a.writer.clone(), a.info.clone(), a.answers.clone()))
    }

    fn begin(&self, mut info: SessionInfo, writer: Arc<Mutex<ChannelWriter>>, answers: Option<mpsc::Receiver<String>>) -> Option<(u64, Arc<AtomicBool>)> {
        let mut active = self.active.lock().expect("session lock");
        if active.len() >= MAX_SESSIONS
            || active.values().any(|a| a.info.role == info.role && a.info.peer_device_id == info.peer_device_id)
        {
            return None;
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        info.id = id;
        let stop = Arc::new(AtomicBool::new(false));
        active.insert(id, Active { id, info: info.clone(), writer, stop: stop.clone(), answers: answers.map(|r| Arc::new(Mutex::new(r))) });
        drop(active);
        (self.notify)("session-started", serde_json::to_value(&info).unwrap_or_default());
        Some((id, stop))
    }

    /// Clears session `id` if it is still the active one, and tells the UI.
    fn finish(&self, id: u64, reason: &str) {
        let ended = {
            let mut active = self.active.lock().expect("session lock");
            active.remove(&id)
        };
        if let Some(a) = ended {
            a.stop.store(true, Ordering::SeqCst);
            a.writer.lock().expect("writer lock").shutdown();
            self.audit.record(
                Event::SessionEnded,
                Peer { device_id: Some(&a.info.peer_device_id), name: Some(&a.info.peer_name), address: None },
                Some(reason),
            );
            (self.notify)("session-ended", serde_json::json!({ "id": a.id, "reason": reason }));
        }
    }

    /// Ends session `id` from this side (host or controller).
    pub fn end(&self, id: u64, reason: &str) {
        let current = self.active.lock().expect("session lock").get(&id).map(|a| (a.id, a.writer.clone()));
        if let Some((id, writer)) = current {
            let _ = send(&writer, &Msg::End { reason: reason.to_string() });
            self.finish(id, reason);
        }
    }

    // ---------------- host ----------------

    /// Host side, on a trusted channel after the connection check. Returns when the
    /// controller closes without asking, is refused, or the session ends.
    pub fn host_accept(self: &Arc<Self>, ch: Channel<TcpStream>, bind_ip: IpAddr) {
        let peer_key = *ch.peer_public();
        let peer_id = device_id_for(&peer_key);
        let Ok((mut reader, writer)) = ch.split() else { return };
        let writer = Arc::new(Mutex::new(writer));
        let _ = reader.set_read_timeout(Some(Duration::from_secs(10)));
        let (control, password) = match recv(&mut reader) {
            Ok(Msg::Request { control, password }) => (control, password),
            Ok(Msg::Info) => {
                let thumb = self.own_thumbnail();
                if send(&writer, &Msg::InfoReply { thumbnail: thumb.is_some() }).is_ok()
                    && let Some(t) = thumb
                {
                    let _ = writer.lock().expect("writer lock").send(&t);
                }
                return;
            }
            _ => return, // connection check only, or nothing useful
        };
        let peer_name = self
            .trust
            .lock()
            .expect("trust lock")
            .find_by_key(&peer_key)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Unknown device".into());
        let peer = || Peer { device_id: Some(&peer_id), name: Some(&peer_name), address: None };
        self.audit.record(Event::SessionRequested, peer(), Some(if control { "view and control" } else { "view only" }));

        let refuse = |reason: &str| {
            let _ = send(&writer, &Msg::Answer { allowed: false, reason: Some(reason.to_string()) });
        };
        if self.has_peer("host", &peer_id) || self.list().len() >= MAX_SESSIONS {
            refuse("busy");
            self.audit.record(Event::SessionDenied, peer(), Some("already in a session with this PC, or too many sessions"));
            return;
        }
        let by_password = match password {
            Some(pw) => match self.access.check(&pw.0) {
                Check::Allowed => true,
                Check::Wrong => {
                    refuse("wrong password");
                    self.audit.record(Event::SessionDenied, peer(), Some("wrong access password"));
                    return;
                }
                Check::LockedOut => {
                    refuse("locked");
                    self.audit.record(Event::SessionDenied, peer(), Some("access password locked after repeated failures"));
                    return;
                }
                Check::NotSet => {
                    refuse("no password");
                    self.audit.record(Event::SessionDenied, peer(), Some("access password used but none is set"));
                    return;
                }
            },
            None => {
                let prompt = SessionPrompt { peer_name: &peer_name, peer_device_id: &peer_id, control };
                if !self.pending.ask(&self.notify, "session-request", &prompt) {
                    refuse("denied");
                    self.audit.record(Event::SessionDenied, peer(), None);
                    return;
                }
                false
            }
        };
        let info = SessionInfo { id: 0, role: "host", peer_name: peer_name.clone(), peer_device_id: peer_id.clone(), control };
        let Some((id, stop)) = self.begin(info, writer.clone(), None) else {
            refuse("busy");
            return;
        };
        if send(&writer, &Msg::Answer { allowed: true, reason: None }).is_err() {
            self.finish(id, "connection lost");
            return;
        }
        let how = match (control, by_password) {
            (true, true) => "view and control, allowed by access password",
            (false, true) => "view only, allowed by access password",
            (true, false) => "view and control",
            (false, false) => "view only",
        };
        self.audit.record(Event::SessionStarted, peer(), Some(how));
        spawn_pinger(writer.clone(), stop.clone());

        let gate = Arc::new(Mutex::new(InputGate::new(control)));
        let _ = reader.set_read_timeout(Some(PEER_SILENT_LIMIT));
        let reason = loop {
            if stop.load(Ordering::Relaxed) {
                break "ended".to_string();
            }
            match recv(&mut reader) {
                Ok(Msg::Offer { sdp }) => {
                    let me = Arc::clone(self);
                    let on_end: Box<dyn FnOnce(String) + Send> = Box::new(move |why| {
                        if why != "ended" {
                            tracing::warn!(reason = %why, "video stopped");
                            me.end(id, &why);
                        }
                    });
                    let dc_gate = gate.clone();
                    let on_input: Box<dyn FnMut(&[u8]) + Send> = Box::new(move |bytes| {
                        if let Ok(events) = serde_json::from_slice::<Vec<InputEvent>>(bytes) {
                            dc_gate.lock().expect("input gate").apply(&events[..events.len().min(MAX_EVENTS_PER_BATCH)]);
                        }
                    });
                    match start_video(&sdp, bind_ip, stop.clone(), on_end, on_input) {
                        Ok(answer) => {
                            if send(&writer, &Msg::SdpAnswer { sdp: answer }).is_err() {
                                break "connection lost".into();
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "video could not start");
                            let _ = send(&writer, &Msg::End { reason: format!("video could not start: {e}") });
                            break "video could not start".into();
                        }
                    }
                }
                Ok(Msg::Input { events }) => {
                    gate.lock().expect("input gate").apply(&events[..events.len().min(MAX_EVENTS_PER_BATCH)]);
                }
                Ok(Msg::End { reason }) => break format!("ended by the other PC ({reason})"),
                Ok(Msg::Ping) => {}
                Ok(_) => {}
                Err(_) if stop.load(Ordering::Relaxed) => break "ended".into(),
                Err(_) => break "connection lost".into(),
            }
        };
        gate.lock().expect("input gate").release_all();
        drop(gate);
        self.finish(id, &reason);
    }

    // ---------------- controller ----------------

    /// Controller side: asks a paired host for its card details. Returns the wallpaper
    /// thumbnail (a small JPEG), or `None` if the host shares none.
    pub fn controller_info(&self, ch: Channel<TcpStream>) -> Result<Option<Vec<u8>>, String> {
        let (mut reader, writer) = ch.split().map_err(|e| e.to_string())?;
        let writer = Mutex::new(writer);
        send(&writer, &Msg::Info)?;
        let _ = reader.set_read_timeout(Some(Duration::from_secs(10)));
        let thumb = match recv(&mut reader) {
            Ok(Msg::InfoReply { thumbnail: true }) => {
                let bytes = reader.recv().map_err(|e| e.to_string())?;
                #[cfg(windows)]
                let ok = crate::desktop::is_valid_thumbnail(&bytes);
                #[cfg(not(windows))]
                let ok = thumbnail_ok(&bytes);
                ok.then_some(bytes)
            }
            Ok(Msg::InfoReply { thumbnail: false }) => None,
            _ => return Err("The other PC did not send its details.".into()),
        };
        writer.lock().expect("writer lock").shutdown();
        Ok(thumb)
    }

    /// Controller side: asks a paired host for a session. Without a password the person
    /// there must allow it; with the host's access password it starts at once.
    pub fn controller_start(
        self: &Arc<Self>,
        ch: Channel<TcpStream>,
        control: bool,
        password: Option<String>,
    ) -> Result<SessionInfo, String> {
        let peer_key = *ch.peer_public();
        let peer_id = device_id_for(&peer_key);
        let peer_name = self
            .trust
            .lock()
            .expect("trust lock")
            .find_by_key(&peer_key)
            .filter(|d| d.role == PeerRole::Host)
            .map(|d| d.name.clone())
            .ok_or("That PC is not paired as a host.")?;
        if self.has_peer("controller", &peer_id) {
            return Err(format!("You are already connected to {peer_name}."));
        }
        let (mut reader, writer) = ch.split().map_err(|e| e.to_string())?;
        let writer = Arc::new(Mutex::new(writer));
        let password = password.filter(|p| !p.is_empty()).map(Secret);
        send(&writer, &Msg::Request { control, password })?;
        let _ = reader.set_read_timeout(Some(DECISION_WAIT));
        match recv(&mut reader) {
            Ok(Msg::Answer { allowed: true, .. }) => {}
            Ok(Msg::Answer { allowed: false, reason }) => {
                return Err(match reason.as_deref() {
                    Some("wrong password") => format!("Wrong password for {peer_name}."),
                    Some("locked") => format!("Too many wrong passwords. {peer_name} is not accepting passwords for a minute."),
                    Some("no password") => format!("{peer_name} has no access password set. Connect without a password and ask the person there to allow it."),
                    Some("busy") => format!("{peer_name} is already in a session with this PC, or has too many sessions."),
                    _ => format!("{peer_name} did not allow the session."),
                });
            }
            _ => return Err(format!("{peer_name} did not answer.")),
        }
        let info = SessionInfo { id: 0, role: "controller", peer_name: peer_name.clone(), peer_device_id: peer_id.clone(), control };
        let (answer_tx, answer_rx) = mpsc::channel();
        let (id, stop) = self.begin(info.clone(), writer.clone(), Some(answer_rx)).ok_or("Too many sessions, or already connected to that PC.")?;
        self.audit.record(
            Event::SessionStarted,
            Peer { device_id: Some(&peer_id), name: Some(&peer_name), address: None },
            Some(if control { "view and control (this PC controls)" } else { "view only (this PC views)" }),
        );
        spawn_pinger(writer, stop.clone());
        let me = Arc::clone(self);
        thread::spawn(move || {
            let _ = reader.set_read_timeout(Some(PEER_SILENT_LIMIT));
            let reason = loop {
                match recv(&mut reader) {
                    Ok(Msg::SdpAnswer { sdp }) => {
                        let _ = answer_tx.send(sdp);
                    }
                    Ok(Msg::End { reason }) => break format!("ended by {} ({reason})", info.peer_name),
                    Ok(_) => {}
                    Err(_) if stop.load(Ordering::Relaxed) => break "ended".into(),
                    Err(_) => break "connection lost".into(),
                }
            };
            me.finish(id, &reason);
        });
        Ok(SessionInfo { id, role: "controller", peer_name, peer_device_id: peer_id, control })
    }

    /// Controller: sends the viewer's offer and waits for the host's answer.
    pub fn controller_offer(&self, id: u64, sdp: String) -> Result<String, String> {
        let (writer, _, answers) = self.get(id, "controller").ok_or("That session has ended.")?;
        let answers = answers.ok_or("That session has ended.")?;
        let rx = answers.lock().expect("answers lock");
        while rx.try_recv().is_ok() {} // drop any stale answer
        send(&writer, &Msg::Offer { sdp })?;
        rx.recv_timeout(Duration::from_secs(15)).map_err(|_| "The other PC did not start the video.".to_string())
    }

    /// Controller: forwards input from the viewer. Ignored for view-only sessions.
    pub fn controller_input(&self, id: u64, events: Vec<InputEvent>) -> Result<(), String> {
        let writer = match self.get(id, "controller") {
            Some((w, info, _)) if info.control => w,
            _ => return Ok(()),
        };
        if events.is_empty() || events.len() > MAX_EVENTS_PER_BATCH {
            return Ok(());
        }
        send(&writer, &Msg::Input { events })
    }
}

/// Same check as `desktop::is_valid_thumbnail` (Windows), for the Android controller:
/// a small JPEG no larger than 256 x 144.
#[cfg(not(windows))]
fn thumbnail_ok(bytes: &[u8]) -> bool {
    bytes.len() <= 48 * 1024
        && bytes.starts_with(&[0xFF, 0xD8])
        && image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).is_ok_and(|i| i.width() <= 256 && i.height() <= 144)
}

#[cfg(windows)]
fn start_video(
    sdp: &str,
    ip: IpAddr,
    stop: Arc<AtomicBool>,
    on_end: Box<dyn FnOnce(String) + Send>,
    on_input: Box<dyn FnMut(&[u8]) + Send>,
) -> Result<String, String> {
    crate::rtc::start(sdp, ip, stop, on_end, on_input)
}

#[cfg(not(windows))]
fn start_video(_: &str, _: IpAddr, _: Arc<AtomicBool>, _: Box<dyn FnOnce(String) + Send>, _: Box<dyn FnMut(&[u8]) + Send>) -> Result<String, String> {
    Err("video needs Windows".into())
}
