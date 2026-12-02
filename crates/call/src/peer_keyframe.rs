use serde_json::json;

use super::{HubState, SeatOut};

/// The computer `node` asks for a keyframe of one participant here, of their camera or their shared
/// screen: their client is asked.
pub(super) fn peer_keyframe(state: &HubState, node: &str, who: &str, screen: bool) {
    if !state.peers.contains_key(node) {
        return;
    }
    if let Some(seat) = state.seats.get(who) {
        let _ = seat.out.try_send(SeatOut::Text(json!({ "t": "keyframe", "screen": screen }).to_string()));
    }
}
