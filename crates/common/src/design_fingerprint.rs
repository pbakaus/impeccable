//! Shared `DESIGN.md` content fingerprint contract.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Compute the versioned SHA-256 fingerprint of `DESIGN.md` source bytes.
///
/// Normalizes CRLF (`\r\n`) to LF (`\n`) only so a Git checkout's line-ending
/// conversion is harmless. Lone CR, BOM, whitespace, non-UTF-8 bytes, and the
/// final newline remain significant.
pub fn fingerprint(bytes: &[u8]) -> Value {
    let mut normalized = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            normalized.push(b'\n');
            i += 2;
        } else {
            normalized.push(bytes[i]);
            i += 1;
        }
    }
    json!({
        "algorithm": "sha256",
        "normalization": "lf-v1",
        "digest": format!("{:x}", Sha256::digest(&normalized)),
    })
}

/// Compare a recorded sidecar `designMdFingerprint` against raw `DESIGN.md` bytes.
///
/// Returns `None` when the stamp is missing, malformed, or uses an unsupported
/// algorithm or normalization (callers fall back to legacy mtime comparison).
/// Returns `Some(true)` on match and `Some(false)` on content mismatch.
pub fn matches_source(stamp: Option<&Value>, bytes: &[u8]) -> Option<bool> {
    let stamp = stamp?.as_object()?;
    if stamp.get("algorithm")?.as_str()? != "sha256"
        || stamp.get("normalization")?.as_str()? != "lf-v1"
    {
        return None;
    }
    let digest = stamp.get("digest")?.as_str()?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let current = fingerprint(bytes);
    let expected = current["digest"].as_str()?;
    Some(digest.eq_ignore_ascii_case(expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_matches_lf_but_other_byte_changes_differ() {
        let lf = b"# Design\nLine two\n";
        let crlf = b"# Design\r\nLine two\r\n";
        let lone_cr = b"# Design\rLine two\n";
        let bom = b"\xef\xbb\xbf# Design\nLine two\n";
        let no_final_nl = b"# Design\nLine two";

        let stamp = fingerprint(lf);
        assert_eq!(matches_source(Some(&stamp), crlf), Some(true));
        assert_eq!(matches_source(Some(&stamp), lone_cr), Some(false));
        assert_eq!(matches_source(Some(&stamp), bom), Some(false));
        assert_eq!(matches_source(Some(&stamp), no_final_nl), Some(false));

        // Uppercase hex digests are accepted.
        let upper = json!({
            "algorithm": "sha256",
            "normalization": "lf-v1",
            "digest": stamp["digest"].as_str().unwrap().to_ascii_uppercase(),
        });
        assert_eq!(matches_source(Some(&upper), lf), Some(true));
    }

    #[test]
    fn missing_malformed_or_unknown_stamps_return_none() {
        let bytes = b"# Design\n";
        assert_eq!(matches_source(None, bytes), None);
        assert_eq!(matches_source(Some(&json!("not-an-object")), bytes), None);
        assert_eq!(
            matches_source(
                Some(&json!({"algorithm": "sha512", "normalization": "lf-v1", "digest": "a".repeat(64)})),
                bytes
            ),
            None
        );
        assert_eq!(
            matches_source(
                Some(&json!({"algorithm": "sha256", "normalization": "lf-v2", "digest": "a".repeat(64)})),
                bytes
            ),
            None
        );
        assert_eq!(
            matches_source(
                Some(&json!({"algorithm": "sha256", "normalization": "lf-v1", "digest": "short"})),
                bytes
            ),
            None
        );
        assert_eq!(
            matches_source(
                Some(&json!({"algorithm": "sha256", "normalization": "lf-v1", "digest": "g".repeat(64)})),
                bytes
            ),
            None
        );
    }
}
