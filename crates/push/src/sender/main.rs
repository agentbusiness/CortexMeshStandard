//! The push sender: it wakes phones with a push that carries no content.
//!
//! A computer that holds a phone's sealed token ([`cortex_push::Token`]) sends it here when
//! something needs the phone's person; the sender opens it, and asks Apple's push service (HTTP/2,
//! a token signed with the developer team's push key) or Google's (Firebase Cloud Messaging, with a
//! service account) to wake that phone. It keeps no records: it forwards and forgets, and its log
//! never holds a token.
//!
//! - `GET /push/v1/key` → `{"key": "<base64>"}`: the X25519 public key phones seal their tokens to.
//! - `POST /push/v1/wake` `{"sealed": "<base64>"}` → 202 sent; 429 held back (a few wakes a minute
//!   per token); 410 the token can no longer wake the phone (sealed to a key this sender no longer
//!   holds, or the platform says it is gone: the phone seals its token again and gives it anew);
//!   503 the platform has no key here; 502 the platform refused or did not answer; 400 not a wake.
//!
//! It serves plain HTTP for the proxy in front of it, which ends TLS; its settings are in
//! [`settings`].

mod apns;
mod fcm;
mod jwt;
mod limit;
mod seal_key;
mod serve;
mod settings;
mod wake;

use std::sync::{Mutex, MutexGuard, PoisonError};

fn main() {
    tracing_subscriber::fmt().init();
    // The connections to Apple and Google take the crypto the seal takes. Err only when one is
    // installed already, which serves as well.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let settings = match settings::settings() {
        Ok(settings) => settings,
        Err(why) => {
            tracing::error!("the push sender cannot start: {why}");
            std::process::exit(1);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "the push sender cannot start its async runtime");
            std::process::exit(1);
        }
    };
    if let Err(why) = runtime.block_on(serve::serve(settings)) {
        tracing::error!("the push sender stopped: {why}");
        std::process::exit(1);
    }
}

/// The value behind `mutex`, also after a panic elsewhere left it poisoned (each value here is
/// whole between two statements).
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
