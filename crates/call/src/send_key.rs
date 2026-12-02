use super::{ControlLine, HubState};

/// The computer `node` is told this computer's keys for forwarded media in this call, on the
/// checked connection between the two.
pub(super) fn send_key(state: &HubState, node: &str) {
    let Some(peer) = state.peers.get(node) else { return };
    let line = ControlLine::Key { seal: hex::encode(state.sealer.key), sign: state.sealer.secret.public().to_string() };
    if peer.control.try_send(line).is_err() {
        tracing::warn!(room = %state.room, call = %state.call, "a computer in a call could not be told this computer's media keys: it is reached directly only");
    }
}
