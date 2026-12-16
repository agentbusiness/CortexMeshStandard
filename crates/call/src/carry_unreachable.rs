use std::time::Duration;

use super::carry::{CarryLine, carry_line};
use super::{HubState, start_carry};

/// The computer `node` could not be reached over a connection, and the forwarder lists it in the
/// call: the forwarder carries the two, unless it does already. The one whose key sorts lower
/// opens the session, after `first`; the other asks it to.
pub(super) fn carry_unreachable(state: &mut HubState, node: &str, first: Duration) {
    if !state.unreachable.contains(node) || state.peers.contains_key(node) || state.carries.contains_key(node) {
        return;
    }
    let Some(forward) = state.forward.as_ref().filter(|forward| forward.members.contains(node)) else { return };
    if state.me.as_str() < node {
        start_carry(state, node, None, first);
    } else {
        let _ = forward.lines.try_send(carry_line(node, &CarryLine::Ask));
    }
}
