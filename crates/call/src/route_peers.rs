use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::json;

use super::{FORWARD_FROM, ForwardLine, HubState, ROUTE_SETTLE, SeatOut};

/// Decides, for every other computer, whether this computer's voice and video reach it directly
/// or through the forwarder, and tells the forwarder who its media is for.
///
/// Through the forwarder: every computer that is not on this computer's own network (a direct
/// path over the internet, a relay, or one not known yet), and, when the call is large, the ones
/// on it too (this computer then sends once, however many are in it); only while both computers
/// are connected to the forwarder and that computer told its keys. A hole-punched path between
/// two homes or offices goes through home routers and carrier NAT with nothing to absorb loss;
/// the forwarder is one well-connected hop that sends each computer what its link can take. A way must have been the
/// forwarder's for a few seconds before it is taken; the way back to direct is taken at once.
/// One look after a change the clients are asked for key frames, so pictures start on the new way.
pub(super) fn route_peers(state: &mut HubState) {
    let now = Instant::now();
    if state.route_changed {
        state.route_changed = false;
        for screen in [false, true] {
            let ask = SeatOut::Text(json!({ "t": "keyframe", "screen": screen }).to_string());
            for seat in state.seats.values() {
                let _ = seat.out.try_send(ask.clone());
            }
        }
    }
    let crowded = state.peers.len() >= FORWARD_FROM;
    let computers = state.peers.len() + 1;
    let mut to = BTreeSet::new();
    for (node, peer) in &mut state.peers {
        let reachable = state.forward.as_ref().is_some_and(|forward| forward.members.contains(node)) && peer.key.is_some();
        let want = reachable && (crowded || peer.link.path != "lan");
        if want != peer.route_wanted {
            peer.route_wanted = want;
            peer.route_since = now;
        }
        let settle = if want { ROUTE_SETTLE } else { Duration::ZERO };
        if peer.forwarded != want && now.duration_since(peer.route_since) >= settle {
            peer.forwarded = want;
            peer.videos.clear();
            state.route_changed = true;
            tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], forwarded = want, path = %peer.link.path, computers, "the way a computer in a call is sent voice and video changed");
        }
        if peer.forwarded {
            to.insert(node.clone());
        }
    }
    if let Some(forward) = state.forward.as_mut()
        && forward.to != to
    {
        if to.is_empty() {
            forward.videos.clear();
        }
        if forward.lines.try_send(ForwardLine::To { nodes: to.iter().cloned().collect() }).is_ok() {
            forward.to = to;
        }
    }
}
