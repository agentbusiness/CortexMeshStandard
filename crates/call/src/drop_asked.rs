use super::{ControlStateKind, HubState, reply_controller};

/// Every request to control what `sharer` shares is dropped, and each asker hears it was declined.
pub(super) fn drop_asked(state: &mut HubState, sharer: &str) {
    let Some(asked) = state.asked.remove(sharer) else { return };
    for (controller, node) in asked {
        reply_controller(state, &controller, node.as_deref(), sharer, ControlStateKind::Declined);
    }
}
