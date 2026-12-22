use bytes::Bytes;

use super::{HubState, SCREEN, SenderKey, VIDEO, client_video, sender_index, source_at};

/// One video frame from `node` of the participant at `place` in its list, of their camera or their
/// shared screen, or of the companion there: to every client here.
#[allow(clippy::too_many_arguments)]
pub(super) fn peer_video(state: &mut HubState, node: &str, generation: u64, place: u8, key: bool, _layer: u8, timestamp: u64, config: Option<Bytes>, chunk: Bytes, screen: bool) {
    let Some(peer) = state.peers.get(node).filter(|peer| peer.generation == generation) else { return };
    let Some(source) = source_at(&peer.participants, &peer.companions, place) else { return };
    let Some(index) = sender_index(state, SenderKey::There { node: node.to_string(), source }) else { return };
    let message = client_video(if screen { SCREEN } else { VIDEO }, index, key, timestamp, config.as_deref(), &chunk);
    for seat in state.seats.values() {
        let _ = seat.out.try_send(message.clone());
    }
}
