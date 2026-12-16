use std::time::Duration;

use super::{HubState, carry_unreachable};

/// How long before a session that ended is opened again.
const AGAIN: Duration = Duration::from_secs(1);

/// The carried session `id` with the computer `node` ended, or did not open. One that was up and
/// broke is opened again (`again`) while that computer still cannot be reached otherwise; one that
/// did not open waits for the next dial that fails.
pub(super) fn carry_ended(state: &mut HubState, node: &str, id: u64, again: bool) {
    if state.carries.get(node).is_none_or(|carry| carry.id != id) {
        return;
    }
    state.carries.remove(node);
    if again {
        carry_unreachable(state, node, AGAIN);
    }
}
