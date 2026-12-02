use std::collections::BTreeSet;

use iroh::{RelayUrl, SecretKey};

/// What the forwarder is started with, from the environment.
pub(crate) struct Settings {
    pub secret: SecretKey,
    pub port: u16,
    pub relay: Option<RelayUrl>,
    pub allow: Option<BTreeSet<String>>,
    /// The software ids of the apps whose calls it forwards.
    pub software: BTreeSet<String>,
}

/// Reads the settings:
///
/// - `FORWARDER_SECRET`: the forwarder's key, 64 hex digits. Computers know the forwarder by the
///   public half of it.
/// - `FORWARDER_SOFTWARE`: the software ids of the apps whose calls it forwards
///   (`cortex_mesh::Config::software`), with commas between them.
/// - `FORWARDER_PORT`: the UDP port it listens on (default 7843).
/// - `FORWARDER_RELAY`: the relay computers find it through, by URL (the one beside it).
/// - `FORWARDER_ALLOW`: the ids of the only computers served, with commas between them; empty:
///   any computer.
pub(crate) fn settings() -> Result<Settings, String> {
    let secret = std::env::var("FORWARDER_SECRET").map_err(|_| "FORWARDER_SECRET is the forwarder's key".to_string())?;
    let secret: SecretKey = secret.trim().parse().map_err(|_| "FORWARDER_SECRET is not a key: it is 64 hex digits".to_string())?;
    let software: BTreeSet<String> = std::env::var("FORWARDER_SOFTWARE").unwrap_or_default().split(',').map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).collect();
    if software.is_empty() {
        return Err("FORWARDER_SOFTWARE names the apps whose calls the forwarder carries, by their software ids with commas between them".to_string());
    }
    let port = match std::env::var("FORWARDER_PORT") {
        Ok(text) if !text.trim().is_empty() => text.trim().parse::<u16>().map_err(|_| "FORWARDER_PORT is not a port".to_string())?,
        _ => 7843,
    };
    let relay = match std::env::var("FORWARDER_RELAY") {
        Ok(text) if !text.trim().is_empty() => Some(text.trim().parse::<RelayUrl>().map_err(|error| format!("FORWARDER_RELAY is not a relay's address: {error}"))?),
        _ => None,
    };
    let allow: BTreeSet<String> = std::env::var("FORWARDER_ALLOW").unwrap_or_default().split(',').map(|id| id.trim().to_lowercase()).filter(|id| !id.is_empty()).collect();
    Ok(Settings { secret, port, relay, allow: (!allow.is_empty()).then_some(allow), software })
}
