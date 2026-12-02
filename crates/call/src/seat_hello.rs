use super::{HubState, our_participants_changed};

/// A client said which codecs it can decode: what this computer says it decodes follows.
pub(super) fn seat_hello(state: &mut HubState, who: &str, decodes: Vec<String>) {
    let Some(seat) = state.seats.get_mut(who) else { return };
    seat.decodes = decodes;
    our_participants_changed(state);
}
