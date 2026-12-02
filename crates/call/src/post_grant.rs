use super::HubState;
use super::control::InputEvent;

/// Posts one input of the participant who controls `sharer`'s screen, inside the area it covers.
pub(super) fn post_grant(state: &mut HubState, sharer: &str, event: &InputEvent) {
    if let Some(grant) = state.grants.get_mut(sharer) {
        grant.poster.post(event, &grant.area, &grant.own);
    }
}
