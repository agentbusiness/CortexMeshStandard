use serde_json::json;

use super::{ControlStateKind, HubState, reply_controller, shown, tell_client};

/// Control of `sharer`'s screen ends, if anyone had it: every button and key the controller still
/// held is let go, and both are told.
pub(super) fn end_grant(state: &mut HubState, sharer: &str) {
    let Some(mut grant) = state.grants.remove(sharer) else { return };
    grant.poster.release_all(&grant.area);
    let (who, name) = shown(state, &grant.controller);
    tell_client(state, sharer, json!({ "t": "control", "role": "sharer", "state": ControlStateKind::Ended, "with": who, "name": name }));
    reply_controller(state, &grant.controller, grant.node.as_deref(), sharer, ControlStateKind::Ended);
}
