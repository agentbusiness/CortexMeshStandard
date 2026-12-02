use serde_json::json;

use super::{ControlAction, ControlStateKind, HubState, end_grant, reply_controller, shown, tell_client};

/// `controller` (on this computer when `node` is `None`) asks to control the screen `sharer`
/// shares here, or hands it back. A request for a screen not shared is declined; one already given
/// is answered as given; otherwise the sharer's client shows the request and the asker hears that it
/// is asked. Handing back ends the control, or takes the request away.
pub(super) fn control_asked(state: &mut HubState, controller: &str, node: Option<&str>, sharer: &str, action: ControlAction) {
    if !state.seats.contains_key(sharer) || controller == sharer {
        return;
    }
    match action {
        ControlAction::Request => {
            if !state.shares.contains_key(sharer) {
                reply_controller(state, controller, node, sharer, ControlStateKind::Declined);
                return;
            }
            if state.grants.get(sharer).is_some_and(|grant| grant.controller == controller && grant.node.as_deref() == node) {
                reply_controller(state, controller, node, sharer, ControlStateKind::Granted);
                return;
            }
            state.asked.entry(sharer.to_string()).or_default().insert(controller.to_string(), node.map(str::to_string));
            let (who, name) = shown(state, controller);
            tell_client(state, sharer, json!({ "t": "control_request", "from": who, "name": name }));
            reply_controller(state, controller, node, sharer, ControlStateKind::Asking);
        }
        ControlAction::Release => {
            if state.grants.get(sharer).is_some_and(|grant| grant.controller == controller && grant.node.as_deref() == node) {
                end_grant(state, sharer);
                return;
            }
            let withdrawn = state.asked.get_mut(sharer).is_some_and(|asked| asked.remove(controller).is_some());
            if withdrawn {
                let (who, name) = shown(state, controller);
                tell_client(state, sharer, json!({ "t": "control", "role": "sharer", "state": ControlStateKind::Ended, "with": who, "name": name }));
                reply_controller(state, controller, node, sharer, ControlStateKind::Ended);
            }
        }
    }
}
