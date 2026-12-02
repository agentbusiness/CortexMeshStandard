use std::collections::BTreeSet;
use std::time::Duration;

use super::{HubHandle, HubState, Standing, dial_peer, peer_removed};

/// How long the computer whose key sorts higher leaves the first turn to the other before it
/// dials itself.
const SECOND_TURN: Duration = Duration::from_secs(3);

/// Every other computer someone is in the call on gets a live connection, and a computer nobody
/// is in it on any more loses its own. Of two computers, the one whose key sorts lower dials at
/// once; the other dials when no connection came within a few seconds. It used to only wait,
/// and when the lower one never heard that someone was in the call here (a presence line between
/// them was lost) the two never connected: one showed the other's participants as
/// connecting for the whole call, the other did not show them at all. Its dial names its participants,
/// and the lower one's view takes them in ([`crate::Event::Named`]).
pub(super) fn connect_peers(state: &mut HubState) {
    let wanted: BTreeSet<String> =
        state.present().into_iter().filter(|participant| participant.node != state.me && participant.standing != Standing::Out).map(|participant| participant.node).collect();
    let unwanted: Vec<String> = state.peers.keys().filter(|node| !wanted.contains(*node)).cloned().collect();
    for node in unwanted {
        if let Some(peer) = state.peers.remove(&node) {
            peer.connection.close(0u32.into(), b"not in the call");
            peer_removed(state, &node, &peer.participants);
        }
    }
    for node in wanted {
        if state.peers.contains_key(&node) || state.dialing.contains(&node) {
            continue;
        }
        let first = if state.me.as_str() < node.as_str() { Duration::ZERO } else { SECOND_TURN };
        state.dialing.insert(node.clone());
        let handle = HubHandle { commands: state.commands.clone(), shared: state.shared.clone() };
        tokio::spawn(dial_peer(state.calls.clone(), handle, state.call.clone(), node, first));
    }
}
