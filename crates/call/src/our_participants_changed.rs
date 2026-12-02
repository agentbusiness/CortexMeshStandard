use std::collections::BTreeSet;

use cortex_mesh::service::lock;

use super::{ControlLine, HubState, SenderKey, Standing, seat_released, send_senders, sender_index, tell_large};

/// Reads who is in the call on this computer and what its clients can decode, and when either
/// moved: every place keeps its participant (one who left leaves an empty place), the clients of
/// participants no longer in it here lose their seat, the other computers are told, and the
/// clients get the senders again.
pub(super) fn our_participants_changed(state: &mut HubState) {
    let here: BTreeSet<String> = state.present().into_iter().filter(|participant| participant.node == state.me && participant.standing != Standing::Out).map(|participant| participant.who).collect();
    let mut participants = state.participants.clone();
    for place in &mut participants {
        if !here.contains(place) {
            place.clear();
        }
    }
    for who in &here {
        if participants.contains(who) {
            continue;
        }
        match participants.iter_mut().find(|place| place.is_empty()) {
            Some(place) => *place = who.clone(),
            None => participants.push(who.clone()),
        }
    }
    while participants.last().is_some_and(String::is_empty) {
        participants.pop();
    }
    let gone: Vec<String> = state.seats.keys().filter(|who| !here.contains(*who)).cloned().collect();
    for who in &gone {
        seat_released(state, who);
    }
    state.seats.retain(|who, _| here.contains(who));
    tell_large(state);
    let mut decodes: Option<Vec<String>> = None;
    for seat in state.seats.values().filter(|seat| !seat.decodes.is_empty()) {
        decodes = Some(match decodes {
            None => seat.decodes.clone(),
            Some(known) => known.into_iter().filter(|codec| seat.decodes.contains(codec)).collect(),
        });
    }
    let decodes = decodes.unwrap_or_default();
    let moved = participants != state.participants || decodes != *lock(&state.shared.decodes);
    if !moved {
        return;
    }
    state.participants = participants.clone();
    *lock(&state.shared.participants) = participants.clone();
    *lock(&state.shared.decodes) = decodes.clone();
    for who in participants.iter().filter(|who| !who.is_empty()) {
        sender_index(state, SenderKey::Here(who.clone()));
    }
    for peer in state.peers.values() {
        // The statements are read when the line is written (`write_control`).
        if peer.control.try_send(ControlLine::Participants { participants: participants.clone(), proofs: Vec::new(), decodes: decodes.clone() }).is_err() {
            // Without it that computer goes on reading voice and video by the old places.
            tracing::warn!(room = %state.room, call = %state.call, "a computer in a call could not be told who is in it here: its control stream is full or closed");
        }
    }
    send_senders(state);
}
