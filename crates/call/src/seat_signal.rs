use serde_json::Value as JsonValue;

use super::{ControlLine, HubState, tell_signal};

/// A signal of the client of `who`, in the call here: handed to the other clients in the call on
/// this computer and sent to every other computer in the call, which hands it to its own clients
/// (`peer_control`). The hub does not read what it holds and keeps none of it; it reaches the
/// clients that are in the call at that moment and nobody else.
pub(super) fn seat_signal(state: &mut HubState, who: &str, data: JsonValue) {
    if !state.seats.contains_key(who) {
        return;
    }
    tell_signal(state, who, &data);
    for peer in state.peers.values() {
        let _ = peer.control.try_send(ControlLine::Signal { from: who.to_string(), data: data.clone() });
    }
}
