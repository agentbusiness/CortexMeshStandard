use super::{Event, HubState, Standing, our_participants_changed, seat_released, tell_large};

/// The seat `id` of `who` closed. When it was that participant's seat, the seat is gone, and a
/// participant still in the call here is away until a seat of theirs opens the call again or they
/// leave ([`Event::Away`]). When nobody else is in the call anywhere, there is nobody to come back
/// to: they leave, and the call ends ([`Event::Alone`]).
pub(super) fn seat_gone(state: &mut HubState, id: u64, who: &str) {
    if state.seats.get(who).is_none_or(|seat| seat.id != id) {
        return;
    }
    seat_released(state, who);
    // Their companion goes with the seat that sent it.
    let companion = state.seats.remove(who).is_some_and(|seat| seat.companion.is_some());
    if companion {
        our_participants_changed(state);
    }
    tell_large(state);
    let present = state.present();
    let joined = present.iter().any(|participant| participant.who == who && participant.node == state.me && participant.standing == Standing::In);
    let lonely = !present.is_empty() && !present.iter().any(|participant| participant.who != who && participant.standing == Standing::In);
    if joined {
        state.happened(Event::Away { who });
    }
    if lonely {
        state.happened(Event::Alone { who });
    }
}
