//! Device identity (Sprint 2, task S2-2).
//!
//! Each install has one X25519 static key pair per Windows user. The public key is
//! the device's cryptographic identity in Noise handshakes (see ADR-005). The private
//! key is stored only as a DPAPI blob and is never logged or sent to the UI.
//!
//! The 9-digit device ID and the fingerprint are derived from the public key. They are
//! for people to read and compare. Neither is ever accepted as proof of identity.

use crate::secure_store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::Path;
use zeroize::Zeroizing;

pub const FILE_NAME: &str = "identity.json";
const SCHEMA_VERSION: u32 = 1;
const DPAPI_PURPOSE: &[u8] = b"uranium-remote/identity/v1";
pub const NOISE_KEY_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const KEY_LEN: usize = 32;

/// The device's key pair, held in memory. The private key is wiped on drop.
pub struct Identity {
    public: [u8; KEY_LEN],
    private: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the private key.
        f.debug_struct("Identity").field("device_id", &self.device_id()).finish_non_exhaustive()
    }
}

/// What the UI may see about this device.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicIdentity {
    pub device_id: String,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredIdentity {
    schema_version: u32,
    public_key: String,
    protected_private_key: String,
}

#[derive(Debug)]
pub enum IdentityError {
    Io(io::Error),
    Protect(secure_store::SecureStoreError),
    KeyGen(String),
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "identity file error: {e}"),
            Self::Protect(e) => write!(f, "identity key protection error: {e}"),
            Self::KeyGen(e) => write!(f, "identity key generation error: {e}"),
        }
    }
}

impl std::error::Error for IdentityError {}

/// Result of loading. `warning` says why a new identity replaced an unusable one.
pub struct Loaded {
    pub identity: Identity,
    pub created: bool,
    pub warning: Option<String>,
}

impl Identity {
    pub fn generate() -> Result<Self, IdentityError> {
        let params = NOISE_KEY_PARAMS.parse().map_err(|e| IdentityError::KeyGen(format!("{e:?}")))?;
        let kp = snow::Builder::new(params)
            .generate_keypair()
            .map_err(|e| IdentityError::KeyGen(e.to_string()))?;
        let public: [u8; KEY_LEN] =
            kp.public.as_slice().try_into().map_err(|_| IdentityError::KeyGen("bad public key length".into()))?;
        if kp.private.len() != KEY_LEN {
            return Err(IdentityError::KeyGen("bad private key length".into()));
        }
        Ok(Self { public, private: Zeroizing::new(kp.private) })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn public_key(&self) -> &[u8; KEY_LEN] {
        &self.public
    }

    /// Only for building Noise handshakes inside this crate.
    pub(crate) fn private_key(&self) -> &[u8] {
        &self.private
    }

    pub fn device_id(&self) -> String {
        device_id_for(&self.public)
    }

    pub fn public_info(&self) -> PublicIdentity {
        PublicIdentity { device_id: self.device_id(), fingerprint: fingerprint_for(&self.public) }
    }
}

/// 9-digit, human-readable ID, formatted as `123 456 789`.
pub fn device_id_for(public_key: &[u8]) -> String {
    let digest = Sha256::new().chain_update(b"uranium-remote/device-id/v1").chain_update(public_key).finalize();
    let n = u64::from_be_bytes(digest[..8].try_into().expect("8 bytes")) % 1_000_000_000;
    let s = format!("{n:09}");
    format!("{} {} {}", &s[0..3], &s[3..6], &s[6..9])
}

/// 80-bit fingerprint as 5 groups of 4 hex digits, for comparing keys by eye.
pub fn fingerprint_for(public_key: &[u8]) -> String {
    let digest = Sha256::new().chain_update(b"uranium-remote/fingerprint/v1").chain_update(public_key).finalize();
    to_hex(&digest[..10]).to_uppercase().as_bytes().chunks(4).map(|c| std::str::from_utf8(c).expect("ascii")).collect::<Vec<_>>().join(" ")
}

/// Loads the identity, or creates one on first run. An identity file that cannot be
/// decrypted (for example copied from another Windows user) is moved aside, never
/// deleted, and a new identity is created. Existing pairings will then need redoing.
pub fn load_or_create(path: &Path) -> Result<Loaded, IdentityError> {
    match fs::read_to_string(path) {
        Ok(text) => match decode(&text) {
            Ok(identity) => Ok(Loaded { identity, created: false, warning: None }),
            Err(reason) => {
                let aside = path.with_extension("json.unusable");
                let moved = fs::rename(path, &aside).is_ok();
                let identity = create(path)?;
                Ok(Loaded {
                    identity,
                    created: true,
                    warning: Some(if moved {
                        format!("identity file was unusable ({reason}); kept at {} and a new identity was created", aside.display())
                    } else {
                        format!("identity file was unusable ({reason}); a new identity was created")
                    }),
                })
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Loaded { identity: create(path)?, created: true, warning: None }),
        Err(e) => Err(IdentityError::Io(e)),
    }
}

fn create(path: &Path) -> Result<Identity, IdentityError> {
    let identity = Identity::generate()?;
    let blob = secure_store::protect(identity.private_key(), DPAPI_PURPOSE).map_err(IdentityError::Protect)?;
    let stored = StoredIdentity {
        schema_version: SCHEMA_VERSION,
        public_key: to_hex(&identity.public),
        protected_private_key: to_hex(&blob),
    };
    let text = serde_json::to_string_pretty(&stored).map_err(|e| IdentityError::Io(io::Error::other(e)))?;
    write_atomic(path, text.as_bytes()).map_err(IdentityError::Io)?;
    Ok(identity)
}

fn decode(text: &str) -> Result<Identity, String> {
    let stored: StoredIdentity = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    if stored.schema_version != SCHEMA_VERSION {
        return Err(format!("unsupported schema {}", stored.schema_version));
    }
    let public: [u8; KEY_LEN] = from_hex(&stored.public_key)
        .and_then(|v| v.try_into().ok())
        .ok_or("public key is malformed")?;
    let blob = from_hex(&stored.protected_private_key).ok_or("protected key is malformed")?;
    let private = secure_store::unprotect(&blob, DPAPI_PURPOSE).map_err(|e| e.to_string())?;
    if private.len() != KEY_LEN {
        return Err("private key has the wrong length".into());
    }
    Ok(Identity { public, private })
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn temp_path() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        (dir, path)
    }

    #[test]
    fn first_run_creates_and_second_run_reuses() {
        let (_dir, path) = temp_path();
        let first = load_or_create(&path).unwrap();
        assert!(first.created);
        let second = load_or_create(&path).unwrap();
        assert!(!second.created);
        assert_eq!(first.identity.public_key(), second.identity.public_key());
        assert_eq!(first.identity.private_key(), second.identity.private_key());
    }

    #[test]
    fn file_never_contains_plaintext_private_key() {
        let (_dir, path) = temp_path();
        let loaded = load_or_create(&path).unwrap();
        let file = fs::read(&path).unwrap();
        let private = loaded.identity.private_key();
        assert!(!file.windows(private.len()).any(|w| w == private));
        let text = String::from_utf8(file).unwrap();
        assert!(!text.contains(&to_hex(private)));
    }

    #[test]
    fn unusable_file_is_moved_aside_not_deleted() {
        let (dir, path) = temp_path();
        fs::write(&path, "{ not json").unwrap();
        let loaded = load_or_create(&path).unwrap();
        assert!(loaded.created);
        assert!(loaded.warning.is_some());
        assert!(dir.path().join("identity.json.unusable").exists());
    }

    #[test]
    fn debug_output_hides_private_key() {
        let id = Identity::generate().unwrap();
        let shown = format!("{id:?}");
        assert!(!shown.contains(&to_hex(id.private_key())));
    }

    #[test]
    fn device_id_and_fingerprint_format() {
        let key = [7u8; 32];
        let id = device_id_for(&key);
        assert_eq!(id.len(), 11);
        assert!(id.chars().all(|c| c.is_ascii_digit() || c == ' '));
        assert_eq!(id, device_id_for(&key), "stable for the same key");
        assert_ne!(id, device_id_for(&[8u8; 32]));
        let fp = fingerprint_for(&key);
        assert_eq!(fp.split(' ').count(), 5);
    }

    #[test]
    fn hex_round_trip() {
        let bytes = [0u8, 1, 0xab, 0xff];
        assert_eq!(from_hex(&to_hex(&bytes)).unwrap(), bytes);
        assert!(from_hex("abc").is_none());
        assert!(from_hex("zz").is_none());
    }
}
