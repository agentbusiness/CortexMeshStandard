//! A person's pass (`cortex_protocol::contracts::chat::PersonPass`): made and signed by the app
//! that holds the person's key, checked here when a member's call carries one, and a key
//! succession checked for the app that decides which key it believes for an email.

use cortex_protocol::contracts::chat::{self, KeyChain, PersonPass, PersonProof, PersonRef};

/// The person a call's `person_proof` stands for, with the key that signed it: the pass names
/// that email, was made on `from` (the member the connection belongs to, never a field of the
/// call) for `me`, has not ended (clocks may differ by [`chat::PASS_CLOCK_TOLERANCE_MS`]; an end
/// further ahead than a pass lasts is refused) and is signed by `proof.key`.
pub fn proof_stands(proof: &PersonProof, from: &str, me: &str, now_ms: u64) -> Option<PersonRef> {
    let pass = &proof.pass;
    let email = chat::email_key(&pass.email);
    if email.is_empty() || email != pass.email || pass.signature.is_empty() || proof.key.is_empty() {
        return None;
    }
    if from.is_empty() || pass.from != from || pass.to != me {
        return None;
    }
    let ended = pass.expires_ms.saturating_add(chat::PASS_CLOCK_TOLERANCE_MS) < now_ms;
    let too_far = pass.expires_ms > now_ms.saturating_add(chat::PASS_LIFETIME_MS).saturating_add(chat::PASS_CLOCK_TOLERANCE_MS);
    if ended || too_far || !verify_hex(&proof.key, &chat::statement_bytes(chat::PASS_PURPOSE, &chat::pass_bytes(pass)), &pass.signature) {
        return None;
    }
    Some(PersonRef::new(&email, &proof.name))
}

/// A pass for `email` from `from` to `to` that ends at `expires_ms`, signed by `sign` (the
/// person's key signing the bytes it is given, hexadecimal out).
pub fn make_pass(email: &str, from: &str, to: &str, expires_ms: u64, sign: impl FnOnce(&[u8]) -> String) -> PersonPass {
    let mut pass = PersonPass { email: chat::email_key(email), from: from.to_owned(), to: to.to_owned(), expires_ms, signature: String::new() };
    pass.signature = sign(&chat::statement_bytes(chat::PASS_PURPOSE, &chat::pass_bytes(&pass)));
    pass
}

/// Whether `chain` leads, for `email`, from `known` (a key the app already believes) to `key`:
/// it starts at `known` or passes through it, and every link after it is signed by the key
/// before.
pub fn chain_leads(email: &str, chain: &KeyChain, known: &str, key: &str) -> bool {
    if known.is_empty() || key.is_empty() {
        return false;
    }
    let mut previous = chain.first.as_str();
    let mut reached = previous == known;
    for link in &chain.links {
        if link.person_key.is_empty() || !verify_hex(previous, &chat::link_bytes(email, previous, &link.person_key, &link.stamp), &link.signature) {
            return false;
        }
        previous = link.person_key.as_str();
        reached |= previous == known;
    }
    reached && previous == key
}

/// Whether the answering node `node` sealed `text` for `message` in `room`.
pub fn seal_stands(seal: &chat::Seal, room: &str, message: &str, text: &str) -> bool {
    verify_hex(&seal.node, &chat::reply_bytes(room, message, text), &seal.signature)
}

/// An Ed25519 signature in hexadecimal by a key in a node id's form.
pub fn verify_hex(key: &str, message: &[u8], signature: &str) -> bool {
    hex::decode(signature.trim()).is_ok_and(|bytes| crate::identity::verify(key, message, &bytes))
}

impl crate::service::Mesh {
    /// This node's seal over an agent's words in a room ([`chat::reply_bytes`]).
    pub fn seal_reply(&self, room: &str, message: &str, text: &str) -> chat::Seal {
        chat::Seal { node: self.me.hex(), signature: hex::encode(self.me.sign(&chat::reply_bytes(room, message, text))) }
    }
}
