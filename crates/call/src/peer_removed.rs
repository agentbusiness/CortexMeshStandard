use super::{ControlStateKind, HubState, controller_heard, end_grant};

/// The computer `node`, which was in the call for `participants`, is no longer connected: control given
/// to anyone there ends, and so does control participants here held over a screen there.
pub(super) fn peer_removed(state: &mut HubState, node: &str, participants: &[String]) {
    let given: Vec<String> = state.grants.iter().filter(|(_, grant)| grant.node.as_deref() == Some(node)).map(|(sharer, _)| sharer.clone()).collect();
    for sharer in given {
        end_grant(state, &sharer);
    }
    let held: Vec<(String, String)> = state.controlling.iter().filter(|(_, sharer)| participants.contains(sharer)).map(|(controller, sharer)| (controller.clone(), sharer.clone())).collect();
    for (controller, sharer) in held {
        controller_heard(state, &controller, &sharer, ControlStateKind::Ended);
    }
}
