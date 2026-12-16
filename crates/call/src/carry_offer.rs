use cortex_mesh::Mesh;
use ring::agreement::{EphemeralPrivateKey, X25519};
use ring::rand::SystemRandom;

use super::carry_statement;

/// This computer's key for one carried session with `node`: the secret half, used once, the
/// public half as hexadecimal, and the signature of this computer's mesh key over it, the call
/// (`room`, its name on the forwarder), both computers, and the key it answers (`to`, empty when
/// it opens the session).
pub(super) fn carry_offer(mesh: &Mesh, room: &str, node: &str, to: &str) -> Result<(EphemeralPrivateKey, String, String), String> {
    let failed = |_| "a key for a carried session could not be made".to_string();
    let secret = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).map_err(failed)?;
    let key = hex::encode(secret.compute_public_key().map_err(failed)?.as_ref());
    let signature = hex::encode(mesh.me.sign(&carry_statement(&mesh.config.software, &[room, &mesh.me.hex(), node, &key, to])));
    Ok((secret, key, signature))
}
