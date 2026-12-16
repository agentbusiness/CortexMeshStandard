use std::time::Duration;

use super::{HubState, carry_unreachable};

/// A dial of the computer `node` found no way to it: the forwarder carries the two, when it lists
/// that computer, now or as soon as it does (`forward_members`). Until 2026-12-16 two computers
/// that could not connect to each other never saw or heard each other in a call, however well
/// each reached everyone else.
pub(super) fn peer_unreachable(state: &mut HubState, node: &str) {
    if state.peers.contains_key(node) {
        return;
    }
    state.unreachable.insert(node.to_string());
    carry_unreachable(state, node, Duration::ZERO);
}
