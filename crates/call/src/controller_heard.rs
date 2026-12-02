use serde_json::json;

use super::{ControlStateKind, HubState, shown, tell_client};

/// The participant `controller`, in the call here, hears where their control of `sharer`'s screen
/// stands; the screen they control is remembered while it is theirs.
pub(super) fn controller_heard(state: &mut HubState, controller: &str, sharer: &str, kind: ControlStateKind) {
    match kind {
        ControlStateKind::Granted => {
            state.controlling.insert(controller.to_string(), sharer.to_string());
        }
        ControlStateKind::Declined | ControlStateKind::Ended => {
            if state.controlling.get(controller).is_some_and(|held| held == sharer) {
                state.controlling.remove(controller);
            }
        }
        ControlStateKind::Asking => {}
    }
    let (who, name) = shown(state, sharer);
    tell_client(state, controller, json!({ "t": "control", "role": "controller", "state": kind, "with": who, "name": name }));
}
