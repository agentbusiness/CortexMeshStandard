use std::time::Instant;

use serde_json::json;

use super::{HubState, SeatOut, tell_links, watch_link};

/// How many looks pass before the clients are told again when nothing changed.
const TELL_EVERY: u8 = 8;

/// Looks at the path to every peer and to the forwarder (`watch_link`), and sets the size every
/// client sends at: it follows the weakest path this computer sends on, and the number of computers
/// it sends to. The clients are told when anything moved, and now and then.
pub(super) fn watch_links(state: &mut HubState) {
    let now = Instant::now();
    let mut moved = false;
    let mut start_again = false;
    for (node, peer) in &mut state.peers {
        let (link_moved, more) = watch_link(&mut peer.link, &peer.connection, now, &state.room, &state.call, &node[..node.len().min(10)]);
        moved |= link_moved;
        start_again |= more;
    }
    if let Some(forward) = state.forward.as_mut() {
        let (link_moved, more) = watch_link(&mut forward.link, &forward.connection, now, &state.room, &state.call, "forwarder");
        moved |= link_moved;
        start_again |= more;
    }
    // What a computer sends grows with the computers it sends to directly; everything that goes
    // through the forwarder is sent once. From four sends on the pictures are 540p at most,
    // from six on 360p, which keeps what it sends near three megabits a second however many are
    // in the call. Otherwise the size follows the weakest path: a path that can take little is
    // sent a small picture rather than none (it was once left without any camera, and a picture
    // that stopped there came back only when that path recovered, which on a throttled relay
    // took half an hour).
    let through_forwarder = state.peers.values().any(|peer| peer.forwarded);
    let sends = state.peers.values().filter(|peer| !peer.forwarded).count() + usize::from(through_forwarder);
    let crowd = match sends {
        0..=3 => 0,
        4..=5 => 1,
        _ => 2,
    };
    let forwarder_limit = state.forward.as_ref().filter(|_| through_forwarder).map(|forward| forward.link.limit);
    let pressure = state.peers.values().filter(|peer| !peer.forwarded).map(|peer| peer.link.limit).chain(forwarder_limit).max().unwrap_or(0).max(crowd);
    if pressure != state.pressure {
        state.pressure = pressure;
        moved = true;
    }
    if start_again {
        // The cameras start afresh for the computer that is sent more: a key frame from each.
        let ask = SeatOut::Text(json!({ "t": "keyframe", "screen": false }).to_string());
        for seat in state.seats.values() {
            let _ = seat.out.try_send(ask.clone());
        }
    }
    state.links_told = state.links_told.saturating_add(1);
    if moved || state.links_told >= TELL_EVERY {
        tell_links(state);
    }
}
