//! Protects small secrets at rest with Windows DPAPI (current-user scope).
//!
//! Security properties and limits (see ADR-005):
//! - A blob can be decrypted only by the same Windows user account. On another
//!   user or another PC `unprotect` fails.
//! - Malware running as that same Windows user can call DPAPI too. DPAPI is the
//!   Windows baseline for user secrets, not protection against a compromised account.
//! - `CRYPTPROTECT_UI_FORBIDDEN` is set so no prompt can ever appear.
//! - A fixed per-purpose "entropy" value binds a blob to its purpose, so a blob made
//!   for one purpose cannot be decrypted as another.

use zeroize::Zeroizing;

#[derive(Debug)]
pub enum SecureStoreError {
    /// DPAPI refused the operation; the value is the Win32 error code.
    Dpapi(u32),
    /// The input was too large for DPAPI.
    TooLarge,
    /// DPAPI is only available on Windows. Built only on other platforms.
    #[cfg_attr(any(windows, target_os = "android"), allow(dead_code))]
    Unsupported,
    /// Android Keystore refused the operation, or the blob is damaged.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Keystore(String),
}

impl std::fmt::Display for SecureStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dpapi(code) => write!(f, "Windows DPAPI error {code}"),
            Self::TooLarge => write!(f, "secret is too large to protect"),
            Self::Unsupported => write!(f, "secret protection needs Windows"),
            Self::Keystore(e) => write!(f, "Android Keystore error: {e}"),
        }
    }
}

impl std::error::Error for SecureStoreError {}

/// Encrypt `secret` for the current Windows user. `purpose` must be a fixed,
/// non-secret label such as `b"uranium-remote/identity/v1"`.
pub fn protect(secret: &[u8], purpose: &[u8]) -> Result<Vec<u8>, SecureStoreError> {
    imp::protect(secret, purpose)
}

/// Decrypt a blob made by [`protect`] with the same `purpose`. The result is wiped
/// from memory when dropped.
pub fn unprotect(blob: &[u8], purpose: &[u8]) -> Result<Zeroizing<Vec<u8>>, SecureStoreError> {
    imp::unprotect(blob, purpose)
}

#[cfg(windows)]
mod imp {
    use super::SecureStoreError;
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use zeroize::Zeroizing;

    fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, SecureStoreError> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).map_err(|_| SecureStoreError::TooLarge)?,
            pbData: data.as_ptr() as *mut u8,
        })
    }

    /// Copies DPAPI's output out of its LocalAlloc buffer, wipes that buffer and frees it.
    unsafe fn take(out: &mut CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        let len = out.cbData as usize;
        let bytes = unsafe { std::slice::from_raw_parts_mut(out.pbData, len) };
        let copy = bytes.to_vec();
        zeroize::Zeroize::zeroize(bytes);
        unsafe { LocalFree(out.pbData as _) };
        out.pbData = std::ptr::null_mut();
        out.cbData = 0;
        copy
    }

    pub fn protect(secret: &[u8], purpose: &[u8]) -> Result<Vec<u8>, SecureStoreError> {
        let input = blob(secret)?;
        let entropy = blob(purpose)?;
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(SecureStoreError::Dpapi(unsafe { GetLastError() }));
        }
        Ok(unsafe { take(&mut out) })
    }

    pub fn unprotect(blob_in: &[u8], purpose: &[u8]) -> Result<Zeroizing<Vec<u8>>, SecureStoreError> {
        let input = blob(blob_in)?;
        let entropy = blob(purpose)?;
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(SecureStoreError::Dpapi(unsafe { GetLastError() }));
        }
        Ok(Zeroizing::new(unsafe { take(&mut out) }))
    }
}

#[cfg(target_os = "android")]
use crate::android::keystore as imp;

#[cfg(not(any(windows, target_os = "android")))]
mod imp {
    use super::SecureStoreError;
    use zeroize::Zeroizing;

    pub fn protect(_: &[u8], _: &[u8]) -> Result<Vec<u8>, SecureStoreError> {
        Err(SecureStoreError::Unsupported)
    }

    pub fn unprotect(_: &[u8], _: &[u8]) -> Result<Zeroizing<Vec<u8>>, SecureStoreError> {
        Err(SecureStoreError::Unsupported)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const PURPOSE: &[u8] = b"uranium-remote/test/v1";

    #[test]
    fn round_trip() {
        let secret = b"not-a-real-key-0123456789abcdef";
        let blob = protect(secret, PURPOSE).unwrap();
        assert_eq!(unprotect(&blob, PURPOSE).unwrap().as_slice(), secret);
    }

    #[test]
    fn blob_does_not_contain_plaintext() {
        let secret = b"PLAINTEXT-MARKER-PLAINTEXT-MARKER";
        let blob = protect(secret, PURPOSE).unwrap();
        assert!(!blob.windows(secret.len()).any(|w| w == secret));
    }

    #[test]
    fn wrong_purpose_fails() {
        let blob = protect(b"secret", PURPOSE).unwrap();
        assert!(unprotect(&blob, b"uranium-remote/other/v1").is_err());
    }

    #[test]
    fn corrupted_blob_fails_without_panic() {
        let mut blob = protect(b"secret", PURPOSE).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0xFF;
        assert!(unprotect(&blob, PURPOSE).is_err());
        assert!(unprotect(b"garbage", PURPOSE).is_err());
        assert!(unprotect(b"", PURPOSE).is_err());
    }
}
