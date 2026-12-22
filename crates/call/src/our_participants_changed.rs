use std::collections::BTreeSet;

use cortex_mesh::service::lock;

use super::{CompanionPlace, ControlLine, HubState, SenderKey, Source, Standing, seat_released, send_senders, sender_index, tell_large};

/// Reads who is in the call on this computer, which companions its clients send and what they can
/// decode, and when any of it moved: every place keeps its participant or companion (one that left
/// leaves an empty place), the clients of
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
    let sends_companion = |who: &String| here.contains(who) && state.seats.get(who).is_some_and(|seat| seat.companion.is_some());
    let mut companions = state.companions.clone();
    companions.retain(|companion| sends_companion(&companion.of));
    for who in &here {
        if participants.contains(who) {
            continue;
        }
        let place = free_place(&participants, &companions);
        if place >= participants.len() {
            participants.resize(place + 1, String::new());
        }
        participants[place] = who.clone();
    }
    for who in state.seats.keys().filter(|who| sends_companion(who)) {
        if !companions.iter().any(|companion| companion.of == *who) {
            companions.push(CompanionPlace { place: free_place(&participants, &companions), of: who.clone() });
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
    let moved = participants != state.participants || companions != state.companions || decodes != *lock(&state.shared.decodes);
    if !moved {
        return;
    }
    state.participants = participants.clone();
    *lock(&state.shared.participants) = participants.clone();
    state.companions = companions.clone();
    *lock(&state.shared.companions) = companions.clone();
    *lock(&state.shared.decodes) = decodes.clone();
    for who in participants.iter().filter(|who| !who.is_empty()) {
        sender_index(state, SenderKey::Here(Source { who: who.clone(), companion: false }));
    }
    for companion in &companions {
        sender_index(state, SenderKey::Here(Source { who: companion.of.clone(), companion: true }));
    }
    for peer in state.peers.values() {
        // The statements are read when the line is written (`write_control`).
        if peer.control.try_send(ControlLine::Participants { participants: participants.clone(), proofs: Vec::new(), decodes: decodes.clone(), companions: companions.clone() }).is_err() {
            // Without it that computer goes on reading voice and video by the old places.
            tracing::warn!(room = %state.room, call = %state.call, "a computer in a call could not be told who is in it here: its control stream is full or closed");
        }
    }
    send_senders(state);
}

/// The first place that is nobody's: no participant's and no companion's.
fn free_place(participants: &[String], companions: &[CompanionPlace]) -> usize {
    let mut place = 0;
    while participants.get(place).is_some_and(|who| !who.is_empty()) || companions.iter().any(|companion| companion.place == place) {
        place += 1;
    }
    place
}
