use aes_gcm::Aes256Gcm;
use aes_gcm::aead::KeyInit;
use aes_gcm::aead::generic_array::GenericArray;
use cortex_mesh::Mesh;
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, Prk, Salt};
use sha2::{Digest, Sha256};

use super::carry::{CarryOpen, CarrySeal};
use super::carry_statement;

/// The keys of one carried session: what this computer's lines are sealed under and what the
/// other's are opened with, one key each way. Both computers make them from the two keys they
/// offered each other, so nobody else has them, and they are bound to the call, the two computers
/// and the two offers.
pub(super) fn carry_keys(mesh: &Mesh, room: &str, node: &str, secret: EphemeralPrivateKey, key: &str, their_key: &str) -> Result<(CarrySeal, CarryOpen), String> {
    let me = mesh.me.hex();
    let lower = me.as_str() < node;
    let (low, high, low_key, high_key) = if lower { (me.as_str(), node, key, their_key) } else { (node, me.as_str(), their_key, key) };
    let about = Sha256::digest(carry_statement(&mesh.config.software, &[room, low, high, low_key, high_key]));
    let theirs = hex::decode(their_key).map_err(|_| "the other computer's key for a carried session is not one".to_string())?;
    let shared: Prk = agree_ephemeral(secret, &UnparsedPublicKey::new(&X25519, theirs), |shared| Salt::new(HKDF_SHA256, b"cortex call carry 1").extract(shared))
        .map_err(|_| "the other computer's key for a carried session is not one".to_string())?;
    let cipher = |way: &[u8]| -> Result<Aes256Gcm, String> {
        let mut bytes = [0_u8; 32];
        shared.expand(&[way, about.as_slice()], HKDF_SHA256).and_then(|made| made.fill(&mut bytes)).map_err(|_| "the keys of a carried session could not be made".to_string())?;
        Ok(Aes256Gcm::new(GenericArray::from_slice(&bytes)))
    };
    let (from_lower, from_higher) = (cipher(b"from the lower")?, cipher(b"from the higher")?);
    let (ours, other) = if lower { (from_lower, from_higher) } else { (from_higher, from_lower) };
    let session = hex::encode(&about[..16]);
    Ok((CarrySeal { session: session.clone(), cipher: ours, number: 0 }, CarryOpen { session, cipher: other, number: 0 }))
}
