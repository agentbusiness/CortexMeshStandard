use serde_json::json;

use super::control::{idle_seconds, own_windows, share_area};
use super::{HubState, end_grant, tell_client};

/// While someone controls a screen shared here: the sharer's own mouse or keys since control was
/// given take it back at once; a share whose window or display is gone ends it; and a shared area
/// that moved is followed, and the sharer's client told where it is now (for the orange line round
/// it).
pub(super) fn watch_control(state: &mut HubState) {
    if state.grants.is_empty() {
        return;
    }
    let idle = idle_seconds();
    let own = own_windows();
    let sharers: Vec<String> = state.grants.keys().cloned().collect();
    for sharer in sharers {
        let Some(grant) = state.grants.get(&sharer) else { continue };
        let used_since = std::time::Instant::now().checked_duration_since(grant.since).is_some_and(|since| idle < since.as_secs_f64());
        let area = state.shares.get(&sharer).and_then(|source| share_area(source));
        let Some(area) = area.filter(|_| !used_since) else {
            end_grant(state, &sharer);
            continue;
        };
        let Some(grant) = state.grants.get_mut(&sharer) else { continue };
        grant.area = area;
        grant.own = own.clone();
        if grant.told == Some(area.rect) {
            continue;
        }
        grant.told = Some(area.rect);
        tell_client(state, &sharer, json!({ "t": "control_area", "rect": area.rect }));
    }
}
