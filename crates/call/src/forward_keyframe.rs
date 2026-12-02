use serde_json::json;

use super::{HubState, SeatOut};

/// The forwarder could not hand on a group of the pictures of this computer's participant at `place`
/// to some computer (it spaces these out per computer): their client is asked for a key frame, so
/// that computer's picture of them starts again at once.
pub(super) fn forward_keyframe(state: &HubState, generation: u64, place: u8, screen: bool) {
    if state.forward.as_ref().is_none_or(|forward| forward.generation != generation) {
        return;
    }
    let Some(who) = state.participants.get(usize::from(place)).filter(|who| !who.is_empty()) else { return };
    if let Some(seat) = state.seats.get(who) {
        let _ = seat.out.try_send(SeatOut::Text(json!({ "t": "keyframe", "screen": screen }).to_string()));
    }
}
