//! Trusted (paired) devices (Sprint 2, task S2-3).
//!
//! A device is trusted only after a pairing in which people on both sides compared
//! the same 6-digit code and approved. The list holds public keys only, no secrets.
//! Removing a device here revokes it: its next handshake is refused.
//!
//! Trust is not unattended access. Every session still needs the host user's approval.

use crate::identity::{device_id_for, fingerprint_for, from_hex, to_hex, write_atomic};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "trusted-devices.json";
const SCHEMA_VERSION: u32 = 1;
pub const MAX_NAME_CHARS: usize = 64;
pub const MAX_DEVICES: usize = 500;

/// What the other device does in relation to this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeerRole {
    /// The other device may ask to support this one.
    Controller,
    /// This device may ask to support the other one.
    Host,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedDevice {
    pub device_id: String,
    pub name: String,
    pub public_key: String,
    pub fingerprint: String,
    pub role: PeerRole,
    /// Seconds since the Unix epoch.
    pub paired_at: u64,
    /// Last known LAN address, a hint for reconnecting. Not used for trust.
    #[serde(default)]
    pub last_address: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    schema_version: u32,
    devices: Vec<TrustedDevice>,
}

#[derive(Debug)]
pub struct TrustStore {
    path: PathBuf,
    devices: Vec<TrustedDevice>,
}

/// Makes a peer-supplied name safe to store and show.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() { "Unnamed device".to_string() } else { trimmed.to_string() }
}

impl TrustStore {
    /// Loads the list. A file that cannot be read as a trust list is moved aside and
    /// the list starts empty, so a damaged file can never add trust.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let empty = |warning| (Self { path: path.to_path_buf(), devices: Vec::new() }, warning);
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return empty(None),
            Err(e) => return empty(Some(format!("could not read trusted devices: {e}"))),
        };
        match serde_json::from_str::<StoredList>(&text) {
            Ok(list) if list.schema_version == SCHEMA_VERSION => {
                let devices = list
                    .devices
                    .into_iter()
                    .filter(|d| from_hex(&d.public_key).is_some_and(|k| k.len() == 32))
                    .collect();
                (Self { path: path.to_path_buf(), devices }, None)
            }
            Ok(list) => empty(Some(format!("unsupported trusted devices schema {}", list.schema_version))),
            Err(e) => {
                let aside = path.with_extension("json.corrupt");
                let _ = fs::rename(path, &aside);
                empty(Some(format!("trusted devices file was damaged ({e}); moved to {}", aside.display())))
            }
        }
    }

    pub fn list(&self) -> &[TrustedDevice] {
        &self.devices
    }

    pub fn find_by_key(&self, public_key: &[u8]) -> Option<&TrustedDevice> {
        let hex = to_hex(public_key);
        self.devices.iter().find(|d| d.public_key == hex)
    }

    /// Adds or refreshes a device after a completed pairing, then saves.
    pub fn add(
        &mut self,
        public_key: &[u8],
        name: &str,
        role: PeerRole,
        paired_at: u64,
        last_address: Option<String>,
    ) -> io::Result<TrustedDevice> {
        if public_key.len() != 32 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "public key must be 32 bytes"));
        }
        let device = TrustedDevice {
            device_id: device_id_for(public_key),
            name: clean_name(name),
            public_key: to_hex(public_key),
            fingerprint: fingerprint_for(public_key),
            role,
            paired_at,
            last_address,
        };
        let mut next = self.devices.clone();
        next.retain(|d| d.public_key != device.public_key);
        if next.len() >= MAX_DEVICES {
            return Err(io::Error::other("too many trusted devices"));
        }
        next.push(device.clone());
        self.save(&next)?;
        self.devices = next;
        Ok(device)
    }

    /// Updates the address hint for a device. Trust is unchanged.
    pub fn set_last_address(&mut self, device_id: &str, address: &str) -> io::Result<()> {
        let mut next = self.devices.clone();
        let Some(d) = next.iter_mut().find(|d| d.device_id == device_id) else { return Ok(()) };
        d.last_address = Some(address.to_string());
        self.save(&next)?;
        self.devices = next;
        Ok(())
    }

    /// Removes a device by its device ID. Returns the removed record, if any.
    pub fn remove(&mut self, device_id: &str) -> io::Result<Option<TrustedDevice>> {
        let Some(pos) = self.devices.iter().position(|d| d.device_id == device_id) else {
            return Ok(None);
        };
        let mut next = self.devices.clone();
        let removed = next.remove(pos);
        self.save(&next)?;
        self.devices = next;
        Ok(Some(removed))
    }

    fn save(&self, devices: &[TrustedDevice]) -> io::Result<()> {
        let list = StoredList { schema_version: SCHEMA_VERSION, devices: devices.to_vec() };
        let text = serde_json::to_string_pretty(&list).map_err(io::Error::other)?;
        write_atomic(&self.path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, TrustStore) {
        let dir = tempfile::tempdir().unwrap();
        let (s, w) = TrustStore::load(&dir.path().join(FILE_NAME));
        assert!(w.is_none());
        (dir, s)
    }

    #[test]
    fn add_persist_and_remove() {
        let (dir, mut s) = store();
        let key = [1u8; 32];
        let added = s.add(&key, "Front desk PC", PeerRole::Controller, 100, None).unwrap();
        assert!(s.find_by_key(&key).is_some());

        let (reloaded, _) = TrustStore::load(&dir.path().join(FILE_NAME));
        assert_eq!(reloaded.list(), s.list());

        let removed = s.remove(&added.device_id).unwrap();
        assert!(removed.is_some());
        assert!(s.find_by_key(&key).is_none());
        let (reloaded, _) = TrustStore::load(&dir.path().join(FILE_NAME));
        assert!(reloaded.list().is_empty());
    }

    #[test]
    fn re_pairing_replaces_instead_of_duplicating() {
        let (_dir, mut s) = store();
        s.add(&[2u8; 32], "Old name", PeerRole::Host, 1, None).unwrap();
        s.add(&[2u8; 32], "New name", PeerRole::Host, 2, None).unwrap();
        assert_eq!(s.list().len(), 1);
        assert_eq!(s.list()[0].name, "New name");
    }

    #[test]
    fn names_from_peers_are_cleaned() {
        assert_eq!(clean_name("  Bob\u{0007}'s PC \n"), "Bob's PC");
        assert_eq!(clean_name("\n\t"), "Unnamed device");
        assert_eq!(clean_name(&"x".repeat(200)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn damaged_file_grants_no_trust() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, "{ damaged").unwrap();
        let (s, w) = TrustStore::load(&path);
        assert!(s.list().is_empty());
        assert!(w.is_some());
        assert!(dir.path().join("trusted-devices.json.corrupt").exists());
    }

    #[test]
    fn bad_key_length_is_rejected() {
        let (_dir, mut s) = store();
        assert!(s.add(&[0u8; 5], "x", PeerRole::Host, 0, None).is_err());
    }
}
