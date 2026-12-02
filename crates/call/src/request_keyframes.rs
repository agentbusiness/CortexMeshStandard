use serde_json::json;

use super::{ControlLine, HubState, SeatOut};

/// Every sender of the call is asked for a keyframe of their camera and of any screen they share:
/// the clients here directly, the participants on other computers through their computer.
pub(super) fn request_keyframes(state: &HubState) {
    for screen in [false, true] {
        let ask = SeatOut::Text(json!({ "t": "keyframe", "screen": screen }).to_string());
        for seat in state.seats.values() {
            let _ = seat.out.try_send(ask.clone());
        }
        for peer in state.peers.values() {
            for who in peer.participants.iter().filter(|who| !who.is_empty()) {
                let _ = peer.control.try_send(ControlLine::Keyframe { who: who.clone(), screen });
            }
        }
    }
}
