//! The signed tokens Apple's and Google's services take (JSON Web Tokens), and the PEM files their
//! keys come in.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::Value;

/// What a token's signature covers: its header and claims, each base64url without padding.
pub(crate) fn signing_input(header: &Value, claims: &Value) -> String {
    format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()))
}

/// The token: what was signed and its signature.
pub(crate) fn finish(signing_input: String, signature: &[u8]) -> String {
    format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(signature))
}

/// The DER bytes of the PEM block `label` in `text`.
pub(crate) fn pem(text: &str, label: &str) -> Option<Vec<u8>> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let body: String = text.lines().map(str::trim).skip_while(|line| *line != begin).skip(1).take_while(|line| *line != end).collect();
    if body.is_empty() {
        return None;
    }
    STANDARD.decode(body).ok()
}

/// Seconds since 1970, as tokens and Apple's expiry count time.
pub(crate) fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}
