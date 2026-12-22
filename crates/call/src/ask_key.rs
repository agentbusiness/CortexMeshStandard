use std::collections::BTreeMap;

use serde_json::json;

use super::{SeatOut, SeatState, Source};

/// The client that sends the pictures of `source` here is asked for a key frame of them: of the
/// participant's camera or shared screen, or of their companion.
pub(super) fn ask_key(seats: &BTreeMap<String, SeatState>, source: &Source, screen: bool) {
    if let Some(seat) = seats.get(&source.who) {
        let _ = seat.out.try_send(SeatOut::Text(json!({ "t": "keyframe", "screen": screen, "companion": source.companion }).to_string()));
    }
}
