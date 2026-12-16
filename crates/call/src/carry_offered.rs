use cortex_mesh::{Mesh, identity};

use super::carry_statement;

/// Whether `key` is the key the computer `node` offered this one for a carried session of the
/// call named `room` on the forwarder, answering the key `to` (`carry_offer`): its mesh key signed
/// exactly that.
pub(super) fn carry_offered(mesh: &Mesh, room: &str, node: &str, key: &str, to: &str, signature: &str) -> bool {
    hex::decode(signature).is_ok_and(|signature| identity::verify(node, &carry_statement(&mesh.config.software, &[room, node, &mesh.me.hex(), key, to]), &signature))
}
