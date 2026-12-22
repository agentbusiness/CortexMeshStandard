use std::collections::BTreeSet;

use super::{HubState, SenderKey, tell_large};

/// The client of `who` shows these senders large now (by the index it knows them under). Only
/// participants on other computers count: a picture from this computer reaches its client whole
/// anyway, and so does every companion.
/// Each computer is then told which of its participants are shown large here (`tell_large`).
pub(super) fn seat_large(state: &mut HubState, who: &str, indexes: &[usize]) {
    if !state.seats.contains_key(who) {
        return;
    }
    let shown: BTreeSet<(String, String)> = indexes
        .iter()
        .filter_map(|index| match state.senders.get(*index)? {
            Some(SenderKey::There { node, source }) if !source.companion => Some((node.clone(), source.who.clone())),
            _ => None,
        })
        .collect();
    state.large.insert(who.to_string(), shown);
    tell_large(state);
}
