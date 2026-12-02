use super::{ControlAction, HubState, drop_asked, end_grant, seat_control};

/// The client of `who` is leaving the call here (its socket closed, or the participant left or was
/// removed): control ends, of what they shared and of what they controlled, and any request to
/// control their share is declined.
pub(super) fn seat_released(state: &mut HubState, who: &str) {
    if let Some(sharer) = state.controlling.get(who).cloned() {
        seat_control(state, who, &sharer, ControlAction::Release);
    }
    let held: Vec<String> = state.grants.iter().filter(|(sharer, grant)| *sharer == who || (grant.controller == who && grant.node.is_none())).map(|(sharer, _)| sharer.clone()).collect();
    for sharer in held {
        end_grant(state, &sharer);
    }
    state.shares.remove(who);
    drop_asked(state, who);
}
