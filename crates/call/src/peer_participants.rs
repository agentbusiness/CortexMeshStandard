use super::{ControlStateKind, Event, HubState, SenderKey, controller_heard, end_grant, send_senders, sender_index};

/// The computer `node` said who it is in the call for now and what it can decode, and proved it is able
/// to speak for each of them (`read_control` hands on only a checked line). Control given to
/// someone there who left ends, and so does control participants here held over a screen of someone there
/// who left. This computer's view of the call follows what it said ([`Event::Named`]).
pub(super) fn peer_participants(state: &mut HubState, node: &str, generation: u64, participants: Vec<String>, decodes: Vec<String>) {
    if state.peers.get(node).is_none_or(|peer| peer.generation != generation) {
        return;
    }
    let given: Vec<String> = state.grants.iter().filter(|(_, grant)| grant.node.as_deref() == Some(node) && !participants.contains(&grant.controller)).map(|(sharer, _)| sharer.clone()).collect();
    for sharer in given {
        end_grant(state, &sharer);
    }
    let before = state.peers.get(node).map(|peer| peer.participants.clone()).unwrap_or_default();
    let held: Vec<(String, String)> =
        state.controlling.iter().filter(|(_, sharer)| before.contains(sharer) && !participants.contains(sharer)).map(|(controller, sharer)| (controller.clone(), sharer.clone())).collect();
    for (controller, sharer) in held {
        controller_heard(state, &controller, &sharer, ControlStateKind::Ended);
    }
    let Some(peer) = state.peers.get_mut(node) else { return };
    peer.voices.retain(|who, _| participants.contains(who));
    peer.heard.clear();
    peer.participants = participants.clone();
    peer.decodes = decodes;
    for who in participants.iter().filter(|who| !who.is_empty()) {
        sender_index(state, SenderKey::There { node: node.to_string(), who: who.clone() });
    }
    state.happened(Event::Named { node, before: &before, participants: &participants });
    send_senders(state);
}
