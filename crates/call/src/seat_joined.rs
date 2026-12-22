use tokio::sync::mpsc;

use super::{Event, HubState, SeatOut, SeatState, Standing, new_encoder, our_participants_changed, request_keyframes, send_senders};

/// A seat of `who` opened. A second seat of the same participant replaces the first. A
/// participant whose seat was away is back in the call ([`Event::Back`]). Everyone is asked for a
/// keyframe, so the new seat has pictures at once.
pub(super) fn seat_joined(state: &mut HubState, id: u64, who: String, out: mpsc::Sender<SeatOut>) {
    let encoder = match new_encoder() {
        Ok(encoder) => encoder,
        Err(error) => {
            tracing::warn!(%error, "a voice encoder could not be made for a call");
            return;
        }
    };
    state.seats.insert(who.clone(), SeatState { id, out, decodes: Vec::new(), encoder, companion: None });
    if state.present().iter().any(|participant| participant.who == who && participant.node == state.me && participant.standing == Standing::Away) {
        state.happened(Event::Back { who: &who });
    }
    our_participants_changed(state);
    send_senders(state);
    request_keyframes(state);
}
