use std::collections::BTreeSet;
use std::time::Duration;

use cortex_mesh::service::lock;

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
///
/// When both presence lines between two computers were lost, neither knows to dial. The forwarder
/// lists every computer connected to it for the call ([`super::forward_members`]), so one it
/// lists that this computer has not heard of is dialled too. The list only says whom to dial:
/// who is there, and whether they may be in the call, is checked on the connection as for any
/// other. Each is taken up once for as long as it stays listed, so one that answers that nobody
/// is in it there, or whose participants have since left, is not dialled over and over. Until
/// 2026-12-16 such a pair saw and heard everyone in a call but each other.
pub(super) fn connect_peers(state: &mut HubState) {
    let present: BTreeSet<String> =
        state.present().into_iter().filter(|participant| participant.node != state.me && participant.standing != Standing::Out).map(|participant| participant.node).collect();
    let unwanted: Vec<String> = state.peers.keys().filter(|node| !present.contains(*node)).cloned().collect();
    for node in unwanted {
        if let Some(peer) = state.peers.remove(&node) {
            peer.way.close(0, b"not in the call");
            peer_removed(state, &node, &peer.participants);
        }
    }
    let listed = lock(&state.shared.listed).clone();
    state.unreachable.retain(|node| present.contains(node) || listed.contains(node));
    for node in present.union(&listed) {
        // One the forwarder carries is dialled on: a connection replaces it when one comes up.
        if state.peers.get(node).is_some_and(|peer| peer.way.direct().is_some()) {
            if listed.contains(node) {
                state.taken_up.insert(node.clone());
            }
            continue;
        }
        if state.dialing.contains(node) {
            continue;
        }
        if !present.contains(node) && !state.peers.contains_key(node) {
            if !state.taken_up.insert(node.clone()) {
                continue;
            }
            tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], "the forwarder lists a computer in a call that this computer had not heard is in it: it is dialled");
        }
        let first = if state.me.as_str() < node.as_str() { Duration::ZERO } else { SECOND_TURN };
        state.dialing.insert(node.clone());
        let handle = HubHandle { commands: state.commands.clone(), shared: state.shared.clone() };
        tokio::spawn(dial_peer(state.calls.clone(), handle, state.call.clone(), node.clone(), first));
    }
}
