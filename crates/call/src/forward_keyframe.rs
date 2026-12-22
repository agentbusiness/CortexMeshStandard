use super::{HubState, ask_key, source_at};

/// The forwarder could not hand on a group of the pictures of this computer's participant or companion at `place`
/// to some computer (it spaces these out per computer): their client is asked for a key frame, so
/// that computer's picture of them starts again at once.
pub(super) fn forward_keyframe(state: &HubState, generation: u64, place: u8, screen: bool) {
    if state.forward.as_ref().is_none_or(|forward| forward.generation != generation) {
        return;
    }
    if let Some(source) = source_at(&state.participants, &state.companions, place) {
        ask_key(&state.seats, &source, screen);
    }
}
