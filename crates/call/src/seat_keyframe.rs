use super::{ControlLine, HubState, SenderKey, ask_key};

/// A client here could not decode the picture of the sender at `index` (their camera, or their
/// shared screen) and asks for a key frame of it: that participant's client is asked when they are on
/// this computer, their computer when they are on another. Without it the picture would stay
/// broken until that sender's next key frame of its own.
pub(super) fn seat_keyframe(state: &HubState, asker: &str, index: usize, screen: bool) {
    if !state.seats.contains_key(asker) {
        return;
    }
    match state.senders.get(index).and_then(Option::as_ref) {
        Some(SenderKey::Here(source)) => ask_key(&state.seats, source, screen),
        Some(SenderKey::There { node, source }) => {
            if let Some(peer) = state.peers.get(node) {
                let _ = peer.control.try_send(ControlLine::Keyframe { who: source.who.clone(), screen, companion: source.companion });
            }
        }
        None => {}
    }
}
