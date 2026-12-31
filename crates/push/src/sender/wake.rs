//! One wake: the sealed token opened, its count taken, and its platform asked.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cortex_push::{Error, Platform, Token};
use hyper::StatusCode;
use serde::Deserialize;

use crate::apns::Apns;
use crate::fcm::Fcm;
use crate::limit::{Held, PER_WINDOW, WINDOW};
use crate::serve::{KEY_PATH, Sender};

/// How a platform answered.
pub(crate) enum Outcome {
    /// It took the push.
    Sent,
    /// It holds the push back: why.
    Held(String),
    /// The token can no longer wake the phone: why.
    Gone(String),
    /// It refused, or did not answer: why.
    Failed(String),
    /// The opened token is not one of that platform: why.
    Malformed(String),
}

/// A wake's body.
#[derive(Deserialize)]
struct Wake {
    sealed: String,
}

/// The platform a token goes to.
enum Via<'a> {
    Apns(&'a Apns),
    Fcm(&'a Fcm),
}

/// The answer to the wake `body`: its status and why (nothing when it was sent).
pub(crate) async fn wake(sender: &Sender, body: &[u8]) -> (StatusCode, String) {
    let Ok(wake) = serde_json::from_slice::<Wake>(body) else {
        return (StatusCode::BAD_REQUEST, "a wake is {\"sealed\": \"<base64>\"}".to_string());
    };
    let Ok(sealed) = STANDARD.decode(wake.sealed.trim()) else {
        return (StatusCode::BAD_REQUEST, "`sealed` is not base64".to_string());
    };
    let token = match Token::open(&sender.seal, &sealed) {
        Ok(token) => token,
        Err(Error::NotOpened) => return (StatusCode::GONE, format!("this token was not sealed to this sender's key: the phone seals it again to the key at {KEY_PATH}")),
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()),
    };
    let via = match (token.platform, &sender.apns, &sender.fcm) {
        (Platform::Apns, Some(apns), _) => Via::Apns(apns),
        (Platform::Fcm, _, Some(fcm)) => Via::Fcm(fcm),
        (Platform::Apns, None, _) => return (StatusCode::SERVICE_UNAVAILABLE, "this sender has no Apple push key, so it wakes no iPhones (APNS_KEY_FILE)".to_string()),
        (Platform::Fcm, _, None) => return (StatusCode::SERVICE_UNAVAILABLE, "this sender has no Firebase service account, so it wakes no Android phones (FCM_CREDENTIALS_FILE)".to_string()),
    };
    if let Err(held) = sender.limit.take(&token.token) {
        let why = match held {
            Held::Token => format!("this phone was woken {PER_WINDOW} times in the last {} seconds: wake it again later", WINDOW.as_secs()),
            Held::Full => "the sender counts too many phones' wakes right now: wake it again later".to_string(),
        };
        return (StatusCode::TOO_MANY_REQUESTS, why);
    }
    let outcome = match via {
        Via::Apns(apns) => apns.wake(&sender.client, &token).await,
        Via::Fcm(fcm) => fcm.wake(&sender.client, &token).await,
    };
    let (status, why) = match outcome {
        Outcome::Sent => (StatusCode::ACCEPTED, String::new()),
        Outcome::Held(why) => (StatusCode::TOO_MANY_REQUESTS, why),
        Outcome::Gone(why) => (StatusCode::GONE, why),
        Outcome::Failed(why) => (StatusCode::BAD_GATEWAY, why),
        Outcome::Malformed(why) => (StatusCode::BAD_REQUEST, why),
    };
    // The token itself is never written down.
    tracing::info!(platform = ?token.platform, app = %token.app, status = status.as_u16(), "{}", if why.is_empty() { "sent" } else { why.as_str() });
    (status, why)
}
