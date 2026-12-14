//! Local audit trail for security events (Sprint 2, task S2-7).
//!
//! One JSON object per line in `audit.log` in the app data folder. Records who and
//! what, never keys, pairing codes, passwords or screen content. When the file passes
//! 1 MiB it is renamed to `audit.log.1` (replacing the older one), so at most about
//! 2 MiB of audit history is kept on the device.

use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE_NAME: &str = "audit.log";
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    HostingStarted,
    HostingStopped,
    PairingRequested,
    PairingApproved,
    PairingRejected,
    PairingCancelled,
    PairingFailed,
    DeviceRemoved,
    TrustedConnectionAccepted,
    UntrustedConnectionRefused,
    SessionRequested,
    SessionDenied,
    SessionStarted,
    SessionEnded,
    AccessPasswordSet,
    AccessPasswordRemoved,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Record<'a> {
    ts: u64,
    event: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    peer_device_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    peer_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    peer_address: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a str>,
}

pub struct AuditLog {
    path: PathBuf,
    lock: Mutex<()>,
}

#[derive(Default)]
pub struct Peer<'a> {
    pub device_id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub address: Option<&'a str>,
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl AuditLog {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE_NAME), lock: Mutex::new(()) }
    }

    /// Records an event. Failures are reported to the app log, never to the peer.
    pub fn record(&self, event: Event, peer: Peer<'_>, detail: Option<&str>) {
        let rec = Record {
            ts: now_secs(),
            event,
            peer_device_id: peer.device_id,
            peer_name: peer.name,
            peer_address: peer.address,
            detail,
        };
        tracing::info!(?event, peer_device_id = peer.device_id, "audit");
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = self.append(&rec) {
            tracing::error!(error = %e, "could not write audit log");
        }
    }

    fn append(&self, rec: &Record<'_>) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        if fs::metadata(&self.path).map(|m| m.len() >= MAX_BYTES).unwrap_or(false) {
            fs::rename(&self.path, self.path.with_extension("log.1"))?;
        }
        let mut line = serde_json::to_vec(rec).map_err(std::io::Error::other)?;
        line.push(b'\n');
        OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(&line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_json_line_per_event() {
        let dir = tempfile::tempdir().unwrap();
        let log = AuditLog::new(dir.path());
        log.record(Event::PairingApproved, Peer { device_id: Some("123 456 789"), name: Some("PC"), address: None }, None);
        log.record(Event::DeviceRemoved, Peer::default(), Some("by user"));
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first["event"], "pairing-approved");
        assert_eq!(first["peerDeviceId"], "123 456 789");
        assert!(first.get("peerAddress").is_none());
    }
}
