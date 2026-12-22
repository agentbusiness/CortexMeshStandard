use super::{HubState, new_encoder, our_participants_changed};

/// The client of `who` begins or ends to send a companion beside its own voice and pictures: the
/// companion takes a place here, or leaves it, and everyone in the call hears of it.
pub(super) fn seat_companion(state: &mut HubState, who: &str, on: bool) {
    let Some(seat) = state.seats.get_mut(who) else { return };
    if seat.companion.is_some() == on {
        return;
    }
    seat.companion = match on.then(new_encoder).transpose() {
        Ok(encoder) => encoder,
        Err(error) => {
            tracing::warn!(%error, "a voice encoder could not be made for a companion in a call");
            return;
        }
    };
    our_participants_changed(state);
}
