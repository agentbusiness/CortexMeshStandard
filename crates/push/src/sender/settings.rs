//! What the sender is started with, from the environment.

use std::path::Path;

use crate::apns::Apns;
use crate::fcm::Fcm;

/// The port the sender listens on when `PUSH_PORT` names none.
const PORT: u16 = 7844;

/// The sender's settings.
pub(crate) struct Settings {
    /// The HTTP port, for the proxy in front.
    pub port: u16,
    /// The X25519 private key phones seal their tokens to the public half of.
    pub seal: [u8; 32],
    /// Apple's push service, when its key is given.
    pub apns: Option<Apns>,
    /// Google's, when its service account is given.
    pub fcm: Option<Fcm>,
}

/// Reads the settings:
///
/// - `PUSH_PORT`: the HTTP port (default 7844), for the proxy in front, which ends TLS.
/// - `PUSH_SEAL_KEY_FILE`: the seal key, base64 of 32 random bytes on one line, a secret the place
///   the sender runs keeps for it (made once: `head -c 32 /dev/urandom | base64`). A new key makes
///   every phone seal its token again.
/// - `APNS_KEY_FILE`, `APNS_KEY_ID`, `APNS_TEAM_ID`: Apple's push key (the `.p8` file), its id and
///   the developer team's id; all three or none.
/// - `FCM_CREDENTIALS_FILE`: the Firebase project's service account, as Google gives it (JSON).
///
/// At least one platform is given; a file that cannot be read or is not that key stops the sender
/// from starting.
pub(crate) fn settings() -> Result<Settings, String> {
    let port = match var("PUSH_PORT") {
        Some(text) => text.parse::<u16>().map_err(|_| format!("PUSH_PORT is not a port: {text}"))?,
        None => PORT,
    };
    let seal_file = var("PUSH_SEAL_KEY_FILE").ok_or_else(|| "PUSH_SEAL_KEY_FILE names no seal key: give it a secret file of 32 random bytes in base64 (`head -c 32 /dev/urandom | base64`)".to_string())?;
    let seal = crate::seal_key::read(Path::new(&seal_file))?;
    let apns = match (var("APNS_KEY_FILE"), var("APNS_KEY_ID"), var("APNS_TEAM_ID")) {
        (Some(file), Some(key_id), Some(team_id)) => Some(Apns::load(Path::new(&file), key_id, team_id)?),
        (None, None, None) => None,
        _ => return Err("APNS_KEY_FILE, APNS_KEY_ID and APNS_TEAM_ID go together: give all three, or none for no iPhones".to_string()),
    };
    let fcm = match var("FCM_CREDENTIALS_FILE") {
        Some(file) => Some(Fcm::load(Path::new(&file))?),
        None => None,
    };
    if apns.is_none() && fcm.is_none() {
        return Err("it has no platform to send to: give Apple's push key (APNS_KEY_FILE, APNS_KEY_ID, APNS_TEAM_ID), Firebase's service account (FCM_CREDENTIALS_FILE), or both".to_string());
    }
    Ok(Settings { port, seal, apns, fcm })
}

/// The environment variable `name`, trimmed; None when it is unset or empty.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}
