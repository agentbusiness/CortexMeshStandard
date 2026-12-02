use serde_json::json;

use super::{HubState, SeatOut};

/// Every client here hears how each participant on another computer is reached now: over which kind of
/// path, how long a round trip takes, how much is lost, and how much of the cameras that
/// computer is sent (`limit`: 0 everything, 1 fewer pictures, 2 and 3 a smaller picture), and whether it is
/// sent them through the forwarder. The picture size
/// every client sends at goes with it, so a client that has just joined sends at it too.
pub(super) fn tell_links(state: &mut HubState) {
    state.links_told = 0;
    let mut links = Vec::new();
    for peer in state.peers.values() {
        for who in peer.participants.iter().filter(|who| !who.is_empty()) {
            let shown = state.names.get(who).map_or_else(|| who.clone(), |participant| participant.id.clone());
            links.push(json!({ "email": shown, "path": peer.link.path, "rtt_ms": peer.link.rtt_ms, "loss": peer.link.loss, "limit": peer.link.limit, "forwarded": peer.forwarded }));
        }
    }
    let told = SeatOut::Text(json!({ "t": "links", "links": links }).to_string());
    let pressure = SeatOut::Text(json!({ "t": "pressure", "level": state.pressure }).to_string());
    for seat in state.seats.values() {
        let _ = seat.out.try_send(told.clone());
        let _ = seat.out.try_send(pressure.clone());
    }
}
