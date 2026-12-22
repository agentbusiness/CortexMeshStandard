use super::{HubState, Source, ask_key};

/// The computer `node` asks for a keyframe of one participant here, of their camera or their shared
/// screen, or of their companion: their client is asked.
pub(super) fn peer_keyframe(state: &HubState, node: &str, source: &Source, screen: bool) {
    if !state.peers.contains_key(node) {
        return;
    }
    ask_key(&state.seats, source, screen);
}
