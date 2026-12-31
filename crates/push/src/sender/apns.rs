//! Apple's push service: an alert that names [`cortex_push::ALERT_KEY`] and carries no words,
//! marked for the app's notification extension, which asks the phone's computers what to show.
//! Apple is shown a token signed with the developer team's push key (ES256), made again every 40
//! minutes: Apple takes one for an hour and refuses one renewed more often than every 20.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cortex_push::{ALERT_KEY, Env, Token};
use reqwest::Client;
use reqwest::header::HeaderValue;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde_json::{Value, json};

use crate::jwt;
use crate::wake::Outcome;

const PRODUCTION: &str = "api.push.apple.com";
const SANDBOX: &str = "api.sandbox.push.apple.com";
/// How long a signed token is used before another is made.
const RENEW: Duration = Duration::from_secs(40 * 60);
/// How long Apple keeps a push for a phone that cannot be reached.
const KEEP_S: u64 = 60 * 60;
/// The longest token taken (Apple's are 32 bytes in hexadecimal today, and may grow).
const TOKEN_MOST: usize = 400;

/// Apple's push service with the team's key.
pub(crate) struct Apns {
    key: EcdsaKeyPair,
    key_id: String,
    team_id: String,
    /// The signed token shown to Apple, and when it was made.
    bearer: Mutex<Option<(String, Instant)>>,
}

impl Apns {
    /// The push key in `file` (the `.p8` file Apple gives, a P-256 key in PKCS#8), with its id and
    /// the team's.
    pub(crate) fn load(file: &Path, key_id: String, team_id: String) -> Result<Apns, String> {
        let text = std::fs::read_to_string(file).map_err(|error| format!("APNS_KEY_FILE {} cannot be read: {error}", file.display()))?;
        let der = jwt::pem(&text, "PRIVATE KEY").ok_or_else(|| format!("APNS_KEY_FILE {} holds no private key (-----BEGIN PRIVATE KEY-----)", file.display()))?;
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &SystemRandom::new())
            .map_err(|error| format!("APNS_KEY_FILE {} is not an Apple push key (a P-256 key): {error}", file.display()))?;
        Ok(Apns { key, key_id, team_id, bearer: Mutex::new(None) })
    }

    /// Asks Apple to wake the phone of `token`.
    pub(crate) async fn wake(&self, client: &Client, token: &Token) -> Outcome {
        if token.token.is_empty() || token.token.len() > TOKEN_MOST || !token.token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Outcome::Malformed("an Apple push token is hexadecimal".to_string());
        }
        if token.app.is_empty() {
            return Outcome::Malformed("the app's id is missing".to_string());
        }
        let Ok(topic) = HeaderValue::from_str(&token.app) else {
            return Outcome::Malformed("the app's id is not a bundle id".to_string());
        };
        let bearer = match self.bearer() {
            Ok(bearer) => bearer,
            Err(why) => return Outcome::Failed(why),
        };
        let host = match token.env {
            Env::Production => PRODUCTION,
            Env::Sandbox => SANDBOX,
        };
        let payload = json!({"aps": {"alert": {"loc-key": ALERT_KEY}, "mutable-content": 1}}).to_string();
        let sent = client
            .post(format!("https://{host}/3/device/{}", token.token))
            .header("authorization", format!("bearer {bearer}"))
            .header("apns-topic", topic)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .header("apns-expiration", (jwt::now_s() + KEEP_S).to_string())
            // A phone woken twice before it looks shows one notification.
            .header("apns-collapse-id", "wake")
            .header("content-type", "application/json")
            .body(payload)
            .send()
            .await;
        // The address holds the token: errors are told without it.
        let answer = match sent {
            Ok(answer) => answer,
            Err(error) => return Outcome::Failed(format!("Apple's push service did not answer: {}", error.without_url())),
        };
        let status = answer.status().as_u16();
        if status == 200 {
            return Outcome::Sent;
        }
        let body = answer.bytes().await.unwrap_or_default();
        let reason = serde_json::from_slice::<Value>(&body).ok().and_then(|value| value.get("reason").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
        match (status, reason.as_str()) {
            (410, _) | (400, "BadDeviceToken" | "DeviceTokenNotForTopic") => Outcome::Gone(format!("Apple no longer takes this push token ({reason})")),
            (429, _) => Outcome::Held(format!("Apple holds back pushes to this phone ({reason})")),
            (403, _) => {
                // The signed token itself was refused: the next wake makes another.
                *crate::lock(&self.bearer) = None;
                Outcome::Failed(format!("Apple refused the sender's push key: {status} {reason}"))
            }
            _ => Outcome::Failed(format!("Apple's push service answered {status} {reason}")),
        }
    }

    /// The signed token Apple is shown now.
    fn bearer(&self) -> Result<String, String> {
        let mut held = crate::lock(&self.bearer);
        if let Some((bearer, made)) = held.as_ref()
            && made.elapsed() < RENEW
        {
            return Ok(bearer.clone());
        }
        let input = jwt::signing_input(&json!({"alg": "ES256", "kid": self.key_id}), &json!({"iss": self.team_id, "iat": jwt::now_s()}));
        let signature = self.key.sign(&SystemRandom::new(), input.as_bytes()).map_err(|_| "the Apple push key did not sign".to_string())?;
        let bearer = jwt::finish(input, signature.as_ref());
        *held = Some((bearer.clone(), Instant::now()));
        Ok(bearer)
    }
}
