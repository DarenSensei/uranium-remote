//! Access password for unattended sessions (owner-configured).
//!
//! The owner of a host PC can set a password in Settings. A *paired* PC that sends the
//! right password starts a session without the Allow prompt. Without a password, or for
//! PCs that do not send one, every session still needs the host user's approval.
//!
//! - Only an Argon2id hash (random salt) is kept, and that hash is wrapped with DPAPI
//!   (current Windows user), in `access.bin`. The password itself is never stored or logged.
//! - The password travels only inside the paired, encrypted Noise channel.
//! - After `MAX_FAILURES` wrong passwords, password checks are refused for `LOCKOUT`.
//! - Removing the password turns unattended access off at once.

use crate::secure_store;
use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const FILE_NAME: &str = "access.bin";
const PURPOSE: &[u8] = b"uranium-remote/access-password/v1";
pub const MIN_LEN: usize = 8;
pub const MAX_LEN: usize = 128;
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    Allowed,
    Wrong,
    NotSet,
    LockedOut,
}

struct Failures {
    count: u32,
    locked_until: Option<Instant>,
}

pub struct Access {
    path: PathBuf,
    hash: Mutex<Option<String>>,
    failures: Mutex<Failures>,
}

pub fn validate(password: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n < MIN_LEN {
        return Err(format!("Use at least {MIN_LEN} characters."));
    }
    if n > MAX_LEN {
        return Err(format!("Use {MAX_LEN} characters or fewer."));
    }
    Ok(())
}

impl Access {
    /// Loads the stored hash, if any. A damaged file is treated as "no password".
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let hash = fs::read(&path)
            .ok()
            .and_then(|blob| secure_store::unprotect(&blob, PURPOSE).ok())
            .and_then(|plain| String::from_utf8(plain.to_vec()).ok())
            .filter(|s| PasswordHash::new(s).is_ok());
        if path.exists() && hash.is_none() {
            tracing::warn!("access password file could not be read; unattended access is off");
        }
        Self { path, hash: Mutex::new(hash), failures: Mutex::new(Failures { count: 0, locked_until: None }) }
    }

    pub fn is_set(&self) -> bool {
        self.hash.lock().expect("access lock").is_some()
    }

    /// Sets a new password, or removes it with `None`.
    pub fn set(&self, password: Option<&str>) -> Result<(), String> {
        match password {
            None => {
                match fs::remove_file(&self.path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("could not remove the password file: {e}")),
                }
                *self.hash.lock().expect("access lock") = None;
            }
            Some(pw) => {
                validate(pw)?;
                let hash = Argon2::default()
                    .hash_password(pw.as_bytes())
                    .map_err(|e| format!("could not hash the password: {e}"))?
                    .to_string();
                let blob = secure_store::protect(hash.as_bytes(), PURPOSE).map_err(|e| e.to_string())?;
                if let Some(dir) = self.path.parent() {
                    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                let tmp = self.path.with_extension("tmp");
                fs::write(&tmp, blob).map_err(|e| e.to_string())?;
                fs::rename(&tmp, &self.path).map_err(|e| e.to_string())?;
                *self.hash.lock().expect("access lock") = Some(hash);
            }
        }
        *self.failures.lock().expect("access lock") = Failures { count: 0, locked_until: None };
        Ok(())
    }

    /// Checks a password sent by a paired PC.
    pub fn check(&self, password: &str) -> Check {
        let Some(hash) = self.hash.lock().expect("access lock").clone() else { return Check::NotSet };
        {
            let mut f = self.failures.lock().expect("access lock");
            match f.locked_until {
                Some(until) if Instant::now() < until => return Check::LockedOut,
                Some(_) => *f = Failures { count: 0, locked_until: None },
                None => {}
            }
        }
        let ok = password.len() <= MAX_LEN * 4
            && PasswordHash::new(&hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok());
        let mut f = self.failures.lock().expect("access lock");
        if ok {
            f.count = 0;
            Check::Allowed
        } else {
            f.count += 1;
            if f.count >= MAX_FAILURES {
                f.locked_until = Some(Instant::now() + LOCKOUT);
            }
            Check::Wrong
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn set_check_remove() {
        let dir = tempfile::tempdir().unwrap();
        let a = Access::load(dir.path());
        assert!(!a.is_set());
        assert_eq!(a.check("anything1"), Check::NotSet);
        assert!(a.set(Some("short")).is_err());
        a.set(Some("correct horse")).unwrap();
        assert!(a.is_set());
        let on_disk = fs::read(dir.path().join(FILE_NAME)).unwrap();
        assert!(!String::from_utf8_lossy(&on_disk).contains("argon2"), "hash must be DPAPI-wrapped");
        assert_eq!(a.check("correct horse"), Check::Allowed);
        assert_eq!(a.check("wrong horse"), Check::Wrong);
        // Survives a restart.
        let b = Access::load(dir.path());
        assert_eq!(b.check("correct horse"), Check::Allowed);
        b.set(None).unwrap();
        assert!(!b.is_set());
        assert!(!Access::load(dir.path()).is_set());
    }

    #[test]
    fn locks_out_after_repeated_failures() {
        let dir = tempfile::tempdir().unwrap();
        let a = Access::load(dir.path());
        a.set(Some("correct horse")).unwrap();
        for _ in 0..MAX_FAILURES {
            assert_eq!(a.check("nope nope"), Check::Wrong);
        }
        assert_eq!(a.check("correct horse"), Check::LockedOut);
    }
}
