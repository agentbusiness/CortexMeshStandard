use std::collections::BTreeSet;

use super::{ControlLine, HubState};

/// Tells every other computer which of its participants a client here shows large now, when that moved
/// since it was last told. Clients of participants no longer seated here count for nothing.
pub(super) fn tell_large(state: &mut HubState) {
    let seated: Vec<&String> = state.seats.keys().collect();
    state.large.retain(|who, _| seated.contains(&who));
    for (node, peer) in &mut state.peers {
        let shown: BTreeSet<String> = state.large.values().flatten().filter(|(on, _)| on == node).map(|(_, who)| who.clone()).collect();
        if peer.large_told.as_ref() == Some(&shown) {
            continue;
        }
        if peer.control.try_send(ControlLine::Large { participants: shown.iter().cloned().collect() }).is_ok() {
            peer.large_told = Some(shown);
        }
    }
}
