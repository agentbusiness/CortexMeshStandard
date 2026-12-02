use std::time::{Duration, Instant};

use serde_json::json;

use super::control::{Poster, may_post, own_windows, share_area};
use super::{ControlStateKind, Grant, HubState, end_grant, reply_controller, shown, tell_client};

/// Input in this long after Allow is the sharer's hand leaving the button, not taking control back.
const SETTLE: Duration = Duration::from_millis(500);

/// The sharer `sharer` answers a request to control what they share. Declined: the asker hears it.
/// Allowed: control is given once this computer may post input (otherwise the sharer's client is
/// told why, and the request stays for them to allow again), to this one participant, for this share,
/// in the area it covers now; whoever had it before loses it.
pub(super) fn seat_control_answer(state: &mut HubState, sharer: &str, to: &str, allow: bool) {
    let controller = state.calls.rooms.key(to);
    let Some(node) = state.asked.get_mut(sharer).and_then(|asked| asked.remove(&controller)) else { return };
    if !allow {
        reply_controller(state, &controller, node.as_deref(), sharer, ControlStateKind::Declined);
        return;
    }
    if !may_post() {
        state.asked.entry(sharer.to_string()).or_default().insert(controller, node);
        let reason = if cfg!(target_os = "macos") { "accessibility" } else { "platform" };
        tell_client(state, sharer, json!({ "t": "control_unavailable", "reason": reason }));
        return;
    }
    let Some(area) = state.shares.get(sharer).and_then(|source| share_area(source)) else {
        // The sharer's client keeps the request until it hears how it ended.
        let (who, _) = shown(state, &controller);
        tell_client(state, sharer, json!({ "t": "control", "role": "sharer", "state": ControlStateKind::Declined, "with": who }));
        reply_controller(state, &controller, node.as_deref(), sharer, ControlStateKind::Declined);
        return;
    };
    end_grant(state, sharer);
    // One screen at a time per participant: control they hold of another one ends.
    let prior: Vec<String> = state.grants.iter().filter(|(_, grant)| grant.controller == controller && grant.node == node).map(|(held, _)| held.clone()).collect();
    for held in prior {
        end_grant(state, &held);
    }
    state.grants.insert(
        sharer.to_string(),
        Grant { controller: controller.clone(), node: node.clone(), area, poster: Poster::default(), own: own_windows(), told: Some(area.rect), since: Instant::now() + SETTLE },
    );
    let (who, name) = shown(state, &controller);
    tell_client(state, sharer, json!({ "t": "control", "role": "sharer", "state": ControlStateKind::Granted, "with": who, "name": name }));
    tell_client(state, sharer, json!({ "t": "control_area", "rect": area.rect }));
    reply_controller(state, &controller, node.as_deref(), sharer, ControlStateKind::Granted);
}
