use super::{HubState, send_key};

/// The computer `node` could not open what this computer sent it through the forwarder, and
/// asked on its connection now: it is told this computer's keys again.
pub(super) fn peer_key_again(state: &HubState, node: &str, generation: u64) {
    if state.peers.get(node).is_some_and(|peer| peer.generation == generation) {
        send_key(state, node);
    }
}
