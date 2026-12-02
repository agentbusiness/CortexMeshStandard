use serde_json::Value as JsonValue;

use super::{HubState, SeatOut};

/// One message to the client of `who` in the call here, when it has one open.
pub(super) fn tell_client(state: &HubState, who: &str, message: JsonValue) {
    if let Some(seat) = state.seats.get(who) {
        let _ = seat.out.try_send(SeatOut::Text(message.to_string()));
    }
}
