use serde_json::json;

use super::{HubState, SeatOut};

/// Every client here hears how many bits a second its pictures may take now, its camera and its
/// shared screen together (`bitrate`), and how far that is spared (`level`, as a link's `limit`).
pub(super) fn tell_pace(state: &HubState) {
    let spared = state.peers.values().map(|peer| peer.link.pace.spared()).chain(state.forward.as_ref().map(|forward| forward.link.pace.spared())).max().unwrap_or(0);
    let pace = SeatOut::Text(json!({ "t": "pressure", "level": spared, "bitrate": state.pictures }).to_string());
    for seat in state.seats.values() {
        let _ = seat.out.try_send(pace.clone());
    }
}
