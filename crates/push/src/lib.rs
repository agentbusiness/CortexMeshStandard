//! A push that carries no content, and the sealed token that asks for it.
//!
//! A phone that wants to be woken while its app is closed seals its push token ([`Token`]: the
//! token Apple's or Google's push service gave the app, the app's id there and the push
//! environment) to the push sender's public key, and hands the sealed bytes to the computers that
//! may wake it. Holding them is the right to ask that sender to wake that phone, and nothing more:
//! no computer sees the token, and the push says nothing (the phone asks its computers what to
//! show). The sender (`cortex-push-sender`, feature `sender`) opens them with its private key.
//!
//! The seal, version 1: `[1][ephemeral X25519 public key, 32][nonce, 12][ChaCha20-Poly1305
//! ciphertext and tag]`. Its key is HKDF-SHA256 with the salt `ephemeral public key ‖ recipient
//! public key`, the X25519 secret the two keys share as the input and [`LABEL`] as the info;
//! [`LABEL`] is the associated data too. What a phone seals is a [`Token`] as JSON:
//! `{"platform": "apns" | "fcm", "token", "app", "env": "production" | "sandbox"}`.

use std::fmt;

use curve25519_dalek::montgomery::MontgomeryPoint;
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

/// The version of the seal, its first byte.
pub const VERSION: u8 = 1;
/// The HKDF info and the associated data of every seal of [`VERSION`].
pub const LABEL: &[u8] = b"cortex-push/1";
/// The key of the alert's text in an iPhone app's `Localizable.strings`: a push to an iPhone names
/// it and carries no words, and the app's notification extension shows what its computers say.
pub const ALERT_KEY: &str = "WAKE";

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
/// The version, the ephemeral public key and the nonce.
const HEAD: usize = 1 + KEY_LEN + NONCE_LEN;

/// A phone's push token, as it is sealed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    /// Whose push service wakes the phone.
    pub platform: Platform,
    /// The token the system gave the app: Apple's in hexadecimal, Google's as it is.
    pub token: String,
    /// The app's id on the platform: its bundle id (Apple's topic) or its package name.
    pub app: String,
    /// The push environment the app was built for (Apple's development or production service).
    pub env: Env,
}

/// Whose push service wakes the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Apple Push Notification service.
    Apns,
    /// Firebase Cloud Messaging.
    Fcm,
}

/// The push environment an app was built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Env {
    /// The service of apps from the store (Google has no other).
    Production,
    /// Apple's development service, for an app built for development.
    Sandbox,
}

/// Why a token could not be sealed or opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The system gave no random bytes.
    Random,
    /// The recipient's key is not one a seal can be made to.
    Key,
    /// The text is too long to seal.
    TooLong,
    /// The sealed bytes are too short to be a seal.
    Short,
    /// The seal is of another version.
    Version(u8),
    /// It was not sealed to this key, or it was changed on the way.
    NotOpened,
    /// What was opened, or is to be sealed, is not a push token: why.
    Token(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Random => write!(f, "the system gave no random bytes to seal with; seal it again"),
            Error::Key => write!(f, "the push sender's key is not an X25519 public key a token can be sealed to; fetch the key again"),
            Error::TooLong => write!(f, "the text is too long to seal"),
            Error::Short => write!(f, "the sealed token is too short to be one; the phone seals its token again"),
            Error::Version(version) => write!(f, "the sealed token is of version {version}; version {VERSION} is opened here"),
            Error::NotOpened => write!(f, "the sealed token was not sealed to this key, or it was changed; the phone seals its token again"),
            Error::Token(why) => write!(f, "the sealed text is not a push token: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl Token {
    /// This token sealed to the push sender's public key.
    pub fn seal(&self, recipient_public: &[u8; 32]) -> Result<Vec<u8>, Error> {
        let text = serde_json::to_vec(self).map_err(|error| Error::Token(error.to_string()))?;
        seal(recipient_public, &text)
    }

    /// The token a phone sealed to the public half of `private`.
    pub fn open(private: &[u8; 32], sealed: &[u8]) -> Result<Token, Error> {
        let text = open(private, sealed)?;
        serde_json::from_slice(&text).map_err(|error| Error::Token(error.to_string()))
    }
}

/// The X25519 public key of `private`.
pub fn public_key(private: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(*private).to_bytes()
}

/// `plaintext` sealed to `recipient_public`, with a key of one use.
pub fn seal(recipient_public: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, Error> {
    let random = SystemRandom::new();
    let mut ephemeral = [0u8; KEY_LEN];
    random.fill(&mut ephemeral).map_err(|_| Error::Random)?;
    let mut nonce = [0u8; NONCE_LEN];
    random.fill(&mut nonce).map_err(|_| Error::Random)?;
    let ephemeral_public = public_key(&ephemeral);
    let key = seal_key(ephemeral, recipient_public, &ephemeral_public, recipient_public).ok_or(Error::Key)?;
    let mut sealed = Vec::with_capacity(HEAD + plaintext.len() + aead::CHACHA20_POLY1305.tag_len());
    sealed.push(VERSION);
    sealed.extend_from_slice(&ephemeral_public);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(plaintext);
    let tag = key.seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(LABEL), &mut sealed[HEAD..]).map_err(|_| Error::TooLong)?;
    sealed.extend_from_slice(tag.as_ref());
    Ok(sealed)
}

/// What was sealed to the public half of `private`.
pub fn open(private: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, Error> {
    if sealed.len() < HEAD + aead::CHACHA20_POLY1305.tag_len() {
        return Err(Error::Short);
    }
    if sealed[0] != VERSION {
        return Err(Error::Version(sealed[0]));
    }
    let mut ephemeral_public = [0u8; KEY_LEN];
    ephemeral_public.copy_from_slice(&sealed[1..1 + KEY_LEN]);
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&sealed[1 + KEY_LEN..HEAD]);
    let key = seal_key(*private, &ephemeral_public, &ephemeral_public, &public_key(private)).ok_or(Error::NotOpened)?;
    let mut text = sealed[HEAD..].to_vec();
    let length = key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(LABEL), &mut text).map_err(|_| Error::NotOpened)?.len();
    text.truncate(length);
    Ok(text)
}

/// The key of one seal: the secret `secret` shares with `other`, through HKDF with the seal's two
/// public keys. None for a key of low order, whose shared secret every key would know.
fn seal_key(secret: [u8; KEY_LEN], other: &[u8; KEY_LEN], ephemeral_public: &[u8; KEY_LEN], recipient_public: &[u8; KEY_LEN]) -> Option<LessSafeKey> {
    let shared = MontgomeryPoint(*other).mul_clamped(secret).to_bytes();
    if shared == [0u8; KEY_LEN] {
        return None;
    }
    let mut salt = [0u8; 2 * KEY_LEN];
    salt[..KEY_LEN].copy_from_slice(ephemeral_public);
    salt[KEY_LEN..].copy_from_slice(recipient_public);
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&shared);
    let info = [LABEL];
    let okm = prk.expand(&info, &aead::CHACHA20_POLY1305).ok()?;
    Some(LessSafeKey::new(UnboundKey::from(okm)))
}
