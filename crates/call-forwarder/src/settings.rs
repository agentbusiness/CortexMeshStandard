use std::collections::BTreeSet;

use iroh::{PublicKey, RelayUrl, SecretKey};

/// What the forwarder is started with, from the environment.
pub(crate) struct Settings {
    pub secret: SecretKey,
    pub port: u16,
    pub relay: Option<RelayUrl>,
    pub allow: Option<BTreeSet<PublicKey>>,
}

/// Reads the settings:
///
/// - `FORWARDER_SECRET`: the forwarder's key, 64 hex digits. Computers know the forwarder by the
///   public half of it.
/// - `FORWARDER_PORT`: the UDP port it listens on (default 7843).
/// - `FORWARDER_RELAY`: the relay computers find it through, by URL (the one beside it).
/// - `FORWARDER_ALLOW`: the ids of the only computers served, with commas between them; empty:
///   any computer. An id that is not one stops the forwarder from starting.
pub(crate) fn settings() -> Result<Settings, String> {
    let secret = std::env::var("FORWARDER_SECRET").map_err(|_| "FORWARDER_SECRET is the forwarder's key".to_string())?;
    let secret: SecretKey = secret.trim().parse().map_err(|_| "FORWARDER_SECRET is not a key: it is 64 hex digits".to_string())?;
    let port = match std::env::var("FORWARDER_PORT") {
        Ok(text) if !text.trim().is_empty() => text.trim().parse::<u16>().map_err(|_| "FORWARDER_PORT is not a port".to_string())?,
        _ => 7843,
    };
    let relay = match std::env::var("FORWARDER_RELAY") {
        Ok(text) if !text.trim().is_empty() => Some(text.trim().parse::<RelayUrl>().map_err(|error| format!("FORWARDER_RELAY is not a relay's address: {error}"))?),
        _ => None,
    };
    let mut allow = BTreeSet::new();
    for id in std::env::var("FORWARDER_ALLOW").unwrap_or_default().split(',').map(str::trim).filter(|id| !id.is_empty()) {
        allow.insert(id.parse::<PublicKey>().map_err(|_| format!("FORWARDER_ALLOW has `{id}`, which is not a computer's id"))?);
    }
    Ok(Settings { secret, port, relay, allow: (!allow.is_empty()).then_some(allow) })
}
