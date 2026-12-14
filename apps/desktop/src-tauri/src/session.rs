//! Attended remote sessions between paired PCs (Sprint 3, tasks S3-1, S3-3, S3-5).
//!
//! Every session needs the host user's approval, every time. Pairing only lets a PC ask.
//! Session messages travel inside the Noise channel from ADR-005:
//!
//! ```text
//! controller -> host : Request { control }
//! host -> controller : Answer { allowed }            (after the host user decides; 60 s = deny)
//! controller -> host : Offer { sdp }                 (from the WebView2 viewer)
//! host -> controller : SdpAnswer { sdp }             (str0m; video then flows peer to peer)
//! controller -> host : Input { events }              (applied only if control was allowed)
//! either             : Ping every 5 s; End { reason }
//! ```
//!
//! Up to `MAX_SESSIONS` sessions at once, at most one per peer and direction. Either side
//! can end a session; the host releases held keys.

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

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Msg {
    Request { control: bool },
    Answer { allowed: bool },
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
}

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
    pub fn new(trust: Arc<Mutex<TrustStore>>, audit: Arc<AuditLog>, notify: Notify, pending: Arc<Pending>) -> Self {
        Self { active: Mutex::new(Default::default()), next_id: AtomicU64::new(1), trust, audit, notify, pending }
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
        let control = match recv(&mut reader) {
            Ok(Msg::Request { control }) => control,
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

        if self.has_peer("host", &peer_id) || self.list().len() >= MAX_SESSIONS {
            let _ = send(&writer, &Msg::Answer { allowed: false });
            self.audit.record(Event::SessionDenied, peer(), Some("already in a session with this PC, or too many sessions"));
            return;
        }
        let prompt = SessionPrompt { peer_name: &peer_name, peer_device_id: &peer_id, control };
        let allowed = self.pending.ask(&self.notify, "session-request", &prompt);
        if !allowed {
            let _ = send(&writer, &Msg::Answer { allowed: false });
            self.audit.record(Event::SessionDenied, peer(), None);
            return;
        }
        let info = SessionInfo { id: 0, role: "host", peer_name: peer_name.clone(), peer_device_id: peer_id.clone(), control };
        let Some((id, stop)) = self.begin(info, writer.clone(), None) else {
            let _ = send(&writer, &Msg::Answer { allowed: false });
            return;
        };
        if send(&writer, &Msg::Answer { allowed: true }).is_err() {
            self.finish(id, "connection lost");
            return;
        }
        self.audit.record(Event::SessionStarted, peer(), Some(if control { "view and control" } else { "view only" }));
        spawn_pinger(writer.clone(), stop.clone());

        let mut gate = InputGate::new(control);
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
                    match start_video(&sdp, bind_ip, stop.clone(), on_end) {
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
                    gate.apply(&events[..events.len().min(MAX_EVENTS_PER_BATCH)]);
                }
                Ok(Msg::End { reason }) => break format!("ended by the other PC ({reason})"),
                Ok(Msg::Ping) => {}
                Ok(_) => {}
                Err(_) if stop.load(Ordering::Relaxed) => break "ended".into(),
                Err(_) => break "connection lost".into(),
            }
        };
        gate.release_all();
        drop(gate);
        self.finish(id, &reason);
    }

    // ---------------- controller ----------------

    /// Controller side: asks a paired host for a session and waits for the person
    /// there to decide. Returns the session info when allowed.
    pub fn controller_start(self: &Arc<Self>, ch: Channel<TcpStream>, control: bool) -> Result<SessionInfo, String> {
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
        send(&writer, &Msg::Request { control })?;
        let _ = reader.set_read_timeout(Some(DECISION_WAIT));
        match recv(&mut reader) {
            Ok(Msg::Answer { allowed: true }) => {}
            Ok(Msg::Answer { allowed: false }) => return Err(format!("{peer_name} did not allow the session.")),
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

#[cfg(windows)]
fn start_video(sdp: &str, ip: IpAddr, stop: Arc<AtomicBool>, on_end: Box<dyn FnOnce(String) + Send>) -> Result<String, String> {
    crate::rtc::start(sdp, ip, stop, on_end)
}

#[cfg(not(windows))]
fn start_video(_: &str, _: IpAddr, _: Arc<AtomicBool>, _: Box<dyn FnOnce(String) + Send>) -> Result<String, String> {
    Err("video needs Windows".into())
}
