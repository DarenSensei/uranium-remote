//! Android-only helpers (ADR-009), reached through JNI with the app context that Tauri
//! registers at start-up. Only Android framework classes are used, so no Kotlin code is
//! needed and the calls work from any thread.

#![cfg(target_os = "android")]

use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};

/// Runs `f` with a JNI environment attached to the current thread and the app context.
fn with_env<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Result<T, String> {
    let ctx = ndk_context::android_context();
    // SAFETY: Tauri (tao) initialises ndk_context with a valid JavaVM and a global
    // reference to the application context before any app code runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let out = env.with_local_frame(32, |env| f(env, &context));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    out.map_err(|e| e.to_string())
}

/// Lets the app receive LAN discovery (mDNS) packets. Android drops multicast to save
/// battery unless an app holds a multicast lock. Held for the app's lifetime.
pub fn acquire_multicast_lock() {
    let r = with_env(|env, context| {
        let name = env.new_string("wifi")?;
        let wifi = env
            .call_method(context, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?
            .l()?;
        let tag = env.new_string("uranium-remote-lan")?;
        let lock = env
            .call_method(&wifi, "createMulticastLock", "(Ljava/lang/String;)Landroid/net/wifi/WifiManager$MulticastLock;", &[JValue::Object(&tag)])?
            .l()?;
        env.call_method(&lock, "setReferenceCounted", "(Z)V", &[JValue::Bool(0)])?;
        env.call_method(&lock, "acquire", "()V", &[])?;
        // Keep the lock object alive for the rest of the process.
        let global = env.new_global_ref(lock)?;
        std::mem::forget(global);
        Ok(())
    });
    match r {
        Ok(()) => tracing::info!("multicast lock held for LAN discovery"),
        Err(e) => tracing::warn!(error = %e, "no multicast lock; LAN discovery may not find PCs"),
    }
}

/// Secret protection with an AES-256-GCM key kept in Android Keystore (hardware-backed
/// where the phone has it). The key never leaves Keystore; this code only sees ciphertext.
///
/// Blob layout: `1` (version) || 12-byte IV || ciphertext with 16-byte tag. The `purpose`
/// label is authenticated as additional data, so a blob made for one purpose cannot be
/// opened as another (the same rule as the Windows DPAPI entropy value).
///
/// Limits: anyone who can run code as this app on an unlocked phone can use the key, the
/// same baseline as DPAPI for a Windows user. Requiring the phone's screen lock for each
/// use is decision M6 in the Android plan and is not done in this spike.
pub mod keystore {
    use super::with_env;
    use crate::secure_store::SecureStoreError;
    use jni::JNIEnv;
    use jni::objects::{JByteArray, JObject, JValue};
    use zeroize::Zeroizing;

    const ALIAS: &str = "uranium-remote/secure-store/v1";
    const VERSION: u8 = 1;
    const IV_LEN: usize = 12;
    const TAG_BITS: i32 = 128;
    /// Same limit spirit as DPAPI: this is for keys and hashes, not bulk data.
    const MAX_SECRET: usize = 64 * 1024;

    // Constants from android.security.keystore.KeyProperties and javax.crypto.Cipher.
    const PURPOSE_ENCRYPT_DECRYPT: i32 = 1 | 2;
    const ENCRYPT_MODE: i32 = 1;
    const DECRYPT_MODE: i32 = 2;

    fn err(e: impl std::fmt::Display) -> SecureStoreError {
        SecureStoreError::Keystore(e.to_string())
    }

    fn secret_key<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let ks_type = env.new_string("AndroidKeyStore")?;
        let ks = env
            .call_static_method("java/security/KeyStore", "getInstance", "(Ljava/lang/String;)Ljava/security/KeyStore;", &[JValue::Object(&ks_type)])?
            .l()?;
        env.call_method(&ks, "load", "(Ljava/security/KeyStore$LoadStoreParameter;)V", &[JValue::Object(&JObject::null())])?;
        let alias = env.new_string(ALIAS)?;
        let existing = env
            .call_method(&ks, "getKey", "(Ljava/lang/String;[C)Ljava/security/Key;", &[JValue::Object(&alias), JValue::Object(&JObject::null())])?
            .l()?;
        if !existing.is_null() {
            return Ok(existing);
        }

        // First use: create the key inside Keystore.
        let builder = env.new_object(
            "android/security/keystore/KeyGenParameterSpec$Builder",
            "(Ljava/lang/String;I)V",
            &[JValue::Object(&alias), JValue::Int(PURPOSE_ENCRYPT_DECRYPT)],
        )?;
        let string_class = env.find_class("java/lang/String")?;
        let gcm = env.new_string("GCM")?;
        let modes = env.new_object_array(1, &string_class, &gcm)?;
        env.call_method(&builder, "setBlockModes", "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;", &[JValue::Object(&modes)])?;
        let none = env.new_string("NoPadding")?;
        let paddings = env.new_object_array(1, &string_class, &none)?;
        env.call_method(&builder, "setEncryptionPaddings", "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;", &[JValue::Object(&paddings)])?;
        env.call_method(&builder, "setKeySize", "(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;", &[JValue::Int(256)])?;
        env.call_method(&builder, "setRandomizedEncryptionRequired", "(Z)Landroid/security/keystore/KeyGenParameterSpec$Builder;", &[JValue::Bool(1)])?;
        let spec = env.call_method(&builder, "build", "()Landroid/security/keystore/KeyGenParameterSpec;", &[])?.l()?;

        let aes = env.new_string("AES")?;
        let keygen = env
            .call_static_method(
                "javax/crypto/KeyGenerator",
                "getInstance",
                "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
                &[JValue::Object(&aes), JValue::Object(&ks_type)],
            )?
            .l()?;
        env.call_method(&keygen, "init", "(Ljava/security/spec/AlgorithmParameterSpec;)V", &[JValue::Object(&spec)])?;
        env.call_method(&keygen, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?.l()
    }

    fn cipher<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let name = env.new_string("AES/GCM/NoPadding")?;
        env.call_static_method("javax/crypto/Cipher", "getInstance", "(Ljava/lang/String;)Ljavax/crypto/Cipher;", &[JValue::Object(&name)])?
            .l()
    }

    fn bytes(env: &mut JNIEnv, arr: JObject) -> jni::errors::Result<Vec<u8>> {
        env.convert_byte_array(JByteArray::from(arr))
    }

    pub fn protect(secret: &[u8], purpose: &[u8]) -> Result<Vec<u8>, SecureStoreError> {
        if secret.len() > MAX_SECRET {
            return Err(SecureStoreError::TooLarge);
        }
        with_env(|env, _| {
            let key = secret_key(env)?;
            let c = cipher(env)?;
            env.call_method(&c, "init", "(ILjava/security/Key;)V", &[JValue::Int(ENCRYPT_MODE), JValue::Object(&key)])?;
            let aad = env.byte_array_from_slice(purpose)?;
            env.call_method(&c, "updateAAD", "([B)V", &[JValue::Object(&aad)])?;
            let plain = env.byte_array_from_slice(secret)?;
            let ct = env.call_method(&c, "doFinal", "([B)[B", &[JValue::Object(&plain)])?.l()?;
            // Wipe the Java copy of the secret as far as we can.
            let zeros = vec![0i8; secret.len()];
            env.set_byte_array_region(&plain, 0, &zeros)?;
            let iv = env.call_method(&c, "getIV", "()[B", &[])?.l()?;
            let iv = bytes(env, iv)?;
            let ct = bytes(env, ct)?;
            Ok((iv, ct))
        })
        .map_err(err)
        .and_then(|(iv, ct)| {
            if iv.len() != IV_LEN {
                return Err(err("unexpected IV length"));
            }
            let mut blob = Vec::with_capacity(1 + IV_LEN + ct.len());
            blob.push(VERSION);
            blob.extend_from_slice(&iv);
            blob.extend_from_slice(&ct);
            Ok(blob)
        })
    }

    pub fn unprotect(blob: &[u8], purpose: &[u8]) -> Result<Zeroizing<Vec<u8>>, SecureStoreError> {
        if blob.len() < 1 + IV_LEN + 16 || blob[0] != VERSION {
            return Err(err("damaged or unknown blob"));
        }
        let (iv, ct) = blob[1..].split_at(IV_LEN);
        with_env(|env, _| {
            let key = secret_key(env)?;
            let c = cipher(env)?;
            let iv = env.byte_array_from_slice(iv)?;
            let spec = env.new_object("javax/crypto/spec/GCMParameterSpec", "(I[B)V", &[JValue::Int(TAG_BITS), JValue::Object(&iv)])?;
            env.call_method(
                &c,
                "init",
                "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                &[JValue::Int(DECRYPT_MODE), JValue::Object(&key), JValue::Object(&spec)],
            )?;
            let aad = env.byte_array_from_slice(purpose)?;
            env.call_method(&c, "updateAAD", "([B)V", &[JValue::Object(&aad)])?;
            let ct = env.byte_array_from_slice(ct)?;
            let plain = env.call_method(&c, "doFinal", "([B)[B", &[JValue::Object(&ct)])?.l()?;
            let plain = JByteArray::from(plain);
            let out = Zeroizing::new(env.convert_byte_array(&plain)?);
            let zeros = vec![0i8; out.len()];
            env.set_byte_array_region(&plain, 0, &zeros)?;
            Ok(out)
        })
        .map_err(err)
    }
}
