use serde_json::json;

use super::{HubState, SeatOut, tell_pace};

/// Every client here hears how each participant on another computer is reached now: over which kind of
/// path, how long a round trip takes, how much is lost, and how much of the cameras that
/// computer is spared (`limit`, `Pace::spared`), and whether it is
/// sent them through the forwarder. The bits every client's pictures may take go with it
/// (`tell_pace`), so a client that has just joined sends at them too.
pub(super) fn tell_links(state: &mut HubState) {
    state.links_told = 0;
    let mut links = Vec::new();
    for peer in state.peers.values() {
        for who in peer.participants.iter().filter(|who| !who.is_empty()) {
            let shown = state.names.get(who).map_or_else(|| who.clone(), |participant| participant.id.clone());
            links.push(json!({ "email": shown, "path": peer.link.path, "rtt_ms": peer.link.rtt_ms, "loss": peer.link.loss, "limit": peer.link.pace.spared(), "forwarded": peer.forwarded }));
        }
    }
    let told = SeatOut::Text(json!({ "t": "links", "links": links }).to_string());
    for seat in state.seats.values() {
        let _ = seat.out.try_send(told.clone());
    }
    tell_pace(state);
}
