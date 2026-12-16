use std::time::Instant;

use super::{HubState, tell_links, watch_link};

/// How many looks pass before the clients are told again when nothing changed.
const TELL_EVERY: u8 = 8;

/// Looks at the path to every peer and to the forwarder (`watch_link`), and tells the clients when
/// one became another, when how far one is spared changed, and now and then.
pub(super) fn watch_links(state: &mut HubState) {
    let now = Instant::now();
    let mut moved = false;
    let forwarder_rtt = state.forward.as_ref().map_or(0, |forward| forward.link.rtt_ms);
    for (node, peer) in &mut state.peers {
        let Some(connection) = peer.way.direct() else {
            // Carried by the forwarder: the path that is watched is the one to it.
            peer.link.rtt_ms = forwarder_rtt;
            continue;
        };
        moved |= watch_link(&mut peer.link, connection, now, &state.room, &state.call, &node[..node.len().min(10)]);
    }
    if let Some(forward) = state.forward.as_mut() {
        moved |= watch_link(&mut forward.link, &forward.connection, now, &state.room, &state.call, "forwarder");
    }
    state.links_told = state.links_told.saturating_add(1);
    if moved || state.links_told >= TELL_EVERY {
        tell_links(state);
    }
}
