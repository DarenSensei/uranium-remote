//! Redaction helpers for logs (task UR-S1-11).
//!
//! Any structured value that might reach a log must pass through `redact_json` first.
//! Field names that look like secrets have their values replaced, at any depth.

use serde_json::Value;

pub const REDACTED: &str = "[REDACTED]";

const SENSITIVE_FRAGMENTS: [&str; 10] = [
    "password",
    "passwd",
    "secret",
    "token",
    "privatekey",
    "private_key",
    "apikey",
    "api_key",
    "credential",
    "authorization",
];

/// True when a field name looks like it holds a secret. Case-insensitive;
/// `-` and spaces are treated like `_`, so `Private-Key` and `privateKey` both match.
pub fn is_sensitive_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace(['-', ' '], "_");
    SENSITIVE_FRAGMENTS.iter().any(|fragment| normalized.contains(fragment))
}

/// Returns a copy of `value` with every sensitive field's value replaced by `[REDACTED]`.
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let v = if is_sensitive_key(k) {
                        Value::String(REDACTED.to_string())
                    } else {
                        redact_json(v)
                    };
                    (k.clone(), v)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_common_secret_names_in_any_case() {
        for key in ["password", "Password", "refresh_token", "accessToken", "privateKey", "Private-Key", "api_key", "Authorization", "clientSecret"] {
            assert!(is_sensitive_key(key), "{key} should be sensitive");
        }
    }

    #[test]
    fn leaves_ordinary_names_alone() {
        for key in ["deviceDisplayName", "role", "theme", "schemaVersion", "publicKeyFingerprint"] {
            assert!(!is_sensitive_key(key), "{key} should not be sensitive");
        }
    }

    #[test]
    fn redacts_nested_objects_and_arrays() {
        let input = json!({
            "user": "tech1",
            "password": "hunter2",
            "session": { "id": "abc", "accessToken": "eyJ..." },
            "devices": [ { "name": "PC", "privateKey": "-----BEGIN" } ]
        });
        let out = redact_json(&input);
        assert_eq!(out["user"], "tech1");
        assert_eq!(out["password"], REDACTED);
        assert_eq!(out["session"]["id"], "abc");
        assert_eq!(out["session"]["accessToken"], REDACTED);
        assert_eq!(out["devices"][0]["name"], "PC");
        assert_eq!(out["devices"][0]["privateKey"], REDACTED);
        assert!(!out.to_string().contains("hunter2"));
    }
}
