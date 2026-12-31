//! Google's push service (Firebase Cloud Messaging, HTTP v1): a data message of high priority with
//! no words, which wakes the app so it asks the phone's computers what to show. The sender signs in
//! with the Firebase project's service account (an RS256 token for Google's OAuth address) and keeps
//! the access token it is given until five minutes before it ends.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cortex_push::Token;
use reqwest::Client;
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::jwt;
use crate::wake::Outcome;

/// What the access token may do: send messages, nothing else.
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// How long before its end an access token is no longer used.
const MARGIN: Duration = Duration::from_secs(5 * 60);
/// How long a signed sign-in token is good for (Google takes an hour at most).
const SIGN_IN_S: u64 = 60 * 60;
/// The longest token taken.
const TOKEN_MOST: usize = 4096;

/// A service account, as Google gives it.
#[derive(Deserialize)]
struct Account {
    #[serde(rename = "type")]
    kind: String,
    project_id: String,
    private_key_id: String,
    private_key: String,
    client_email: String,
    token_uri: String,
}

/// Google's answer to a sign-in.
#[derive(Deserialize)]
struct Granted {
    access_token: String,
    expires_in: u64,
}

/// Google's push service with the project's service account.
pub(crate) struct Fcm {
    key: RsaKeyPair,
    key_id: String,
    email: String,
    token_uri: String,
    send_url: String,
    /// The access token, and when it is no longer used.
    access: Mutex<Option<(String, Instant)>>,
}

impl Fcm {
    /// The service account in `file` (the JSON key Google gives for the Firebase project).
    pub(crate) fn load(file: &Path) -> Result<Fcm, String> {
        let text = std::fs::read_to_string(file).map_err(|error| format!("FCM_CREDENTIALS_FILE {} cannot be read: {error}", file.display()))?;
        let account: Account = serde_json::from_str(&text).map_err(|error| format!("FCM_CREDENTIALS_FILE {} is not a service account's key: {error}", file.display()))?;
        if account.kind != "service_account" {
            return Err(format!("FCM_CREDENTIALS_FILE {} is a key of type `{}`, not a service account's", file.display(), account.kind));
        }
        let der = jwt::pem(&account.private_key, "PRIVATE KEY").ok_or_else(|| format!("FCM_CREDENTIALS_FILE {} holds no private key", file.display()))?;
        let key = RsaKeyPair::from_pkcs8(&der).map_err(|error| format!("FCM_CREDENTIALS_FILE {} holds a private key that is not an RSA key: {error}", file.display()))?;
        Ok(Fcm {
            key,
            key_id: account.private_key_id,
            email: account.client_email,
            token_uri: account.token_uri,
            send_url: format!("https://fcm.googleapis.com/v1/projects/{}/messages:send", account.project_id),
            access: Mutex::new(None),
        })
    }

    /// Asks Google to wake the phone of `token`.
    pub(crate) async fn wake(&self, client: &Client, token: &Token) -> Outcome {
        if token.token.is_empty() || token.token.len() > TOKEN_MOST {
            return Outcome::Malformed("a Firebase push token is missing or too long".to_string());
        }
        if token.app.is_empty() {
            return Outcome::Malformed("the app's id is missing".to_string());
        }
        let access = match self.access(client).await {
            Ok(access) => access,
            Err(why) => return Outcome::Failed(why),
        };
        // Only the app of that package takes it; a phone woken twice before it looks wakes once.
        let message = json!({"message": {
            "token": token.token,
            "data": {"wake": "1"},
            "android": {"priority": "HIGH", "ttl": "3600s", "collapse_key": "wake", "restricted_package_name": token.app},
        }});
        let sent = client.post(&self.send_url).header("authorization", format!("Bearer {access}")).header("content-type", "application/json").body(message.to_string()).send().await;
        let answer = match sent {
            Ok(answer) => answer,
            Err(error) => return Outcome::Failed(format!("Google's push service did not answer: {}", error.without_url())),
        };
        let status = answer.status().as_u16();
        if status == 200 {
            return Outcome::Sent;
        }
        // Google's words may repeat what was sent: only its codes are told on.
        let body = answer.bytes().await.unwrap_or_default();
        let error = serde_json::from_slice::<Value>(&body).ok().and_then(|value| value.get("error").cloned()).unwrap_or(Value::Null);
        let code = error
            .get("details")
            .and_then(Value::as_array)
            .and_then(|details| details.iter().find_map(|detail| detail.get("errorCode").and_then(Value::as_str)))
            .or_else(|| error.get("status").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        match code.as_str() {
            "UNREGISTERED" | "SENDER_ID_MISMATCH" => Outcome::Gone(format!("Google no longer takes this push token ({code})")),
            "QUOTA_EXCEEDED" => Outcome::Held(format!("Google holds back pushes to this phone ({code})")),
            _ if status == 401 => {
                // The access token was refused: the next wake signs in again.
                *crate::lock(&self.access) = None;
                Outcome::Failed(format!("Google refused the sender's service account: {status} {code}"))
            }
            _ => Outcome::Failed(format!("Google's push service answered {status} {code}")),
        }
    }

    /// The access token to send with, signing in when the one held ends soon.
    async fn access(&self, client: &Client) -> Result<String, String> {
        let held = crate::lock(&self.access).as_ref().filter(|(_, until)| Instant::now() < *until).map(|(access, _)| access.clone());
        if let Some(access) = held {
            return Ok(access);
        }
        let now = jwt::now_s();
        let input = jwt::signing_input(
            &json!({"alg": "RS256", "typ": "JWT", "kid": self.key_id}),
            &json!({"iss": self.email, "scope": SCOPE, "aud": self.token_uri, "iat": now, "exp": now + SIGN_IN_S}),
        );
        let mut signature = vec![0u8; self.key.public().modulus_len()];
        self.key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), input.as_bytes(), &mut signature).map_err(|_| "the Firebase service account's key did not sign".to_string())?;
        let body = format!("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}", jwt::finish(input, &signature));
        let answer = client
            .post(&self.token_uri)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|error| format!("Google's sign-in did not answer: {}", error.without_url()))?;
        let status = answer.status().as_u16();
        let bytes = answer.bytes().await.map_err(|error| format!("Google's sign-in answer could not be read: {}", error.without_url()))?;
        if status != 200 {
            let code = serde_json::from_slice::<Value>(&bytes).ok().and_then(|value| value.get("error").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
            return Err(format!("Google refused the sender's service account: {status} {code}"));
        }
        let granted: Granted = serde_json::from_slice(&bytes).map_err(|error| format!("Google's sign-in answered with no access token: {error}"))?;
        let until = Instant::now() + Duration::from_secs(granted.expires_in.min(SIGN_IN_S)).saturating_sub(MARGIN);
        *crate::lock(&self.access) = Some((granted.access_token.clone(), until));
        Ok(granted.access_token)
    }
}
