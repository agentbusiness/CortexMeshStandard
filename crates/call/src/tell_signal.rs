use serde_json::{Value as JsonValue, json};

use super::{HubState, SeatOut, shown};

/// Hands a signal of `from` to every client in the call here except `from`'s own:
/// `{"t":"signal","from","name","data"}`, the participant as clients name them.
pub(super) fn tell_signal(state: &HubState, from: &str, data: &JsonValue) {
    let (who, name) = shown(state, from);
    let message = SeatOut::Text(json!({ "t": "signal", "from": who, "name": name, "data": data }).to_string());
    for (participant, seat) in &state.seats {
        if participant != from {
            let _ = seat.out.try_send(message.clone());
        }
    }
}
