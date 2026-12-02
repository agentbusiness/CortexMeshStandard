use super::{Event, HubState, connect_peers, peer_removed, send_senders};

/// The live connection `generation` to `node` ended: its participants show as away, control
/// given to anyone there or held over a screen there ends, and the computer whose turn it is
/// dials again.
pub(super) fn peer_down(state: &mut HubState, node: &str, generation: u64) {
    if state.peers.get(node).is_none_or(|peer| peer.generation != generation) {
        return;
    }
    let Some(peer) = state.peers.remove(node) else { return };
    tracing::info!(
        room = %state.room,
        call = %state.call,
        node = %&node[..node.len().min(10)],
        reason = ?peer.connection.close_reason(),
        path = %peer.link.path,
        rtt_ms = peer.link.rtt_ms,
        loss = peer.link.loss,
        limit = peer.link.limit,
        voice_sent = peer.link.voice_sent,
        voice_skipped = peer.link.voice_skipped,
        "the media connection to a computer in a call ended"
    );
    peer.connection.close(0u32.into(), b"lost");
    peer_removed(state, node, &peer.participants);
    state.happened(Event::Reachable { node, up: false });
    send_senders(state);
    connect_peers(state);
}
