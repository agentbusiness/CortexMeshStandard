use super::HubState;

/// A participant as a client names them: what it names them by, and their name.
pub(super) fn shown(state: &HubState, key: &str) -> (String, String) {
    let known = state.names.get(key);
    (known.map_or_else(|| key.to_string(), |participant| participant.id.clone()), known.map_or_else(|| key.to_string(), |participant| participant.name.clone()))
}
