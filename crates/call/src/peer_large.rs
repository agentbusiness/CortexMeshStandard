use super::HubState;

/// The computer `node` said which of the participants here it shows large on its clients now: their
/// cameras go to it whole, everyone else's in their base layer only (`seat_video`).
pub(super) fn peer_large(state: &mut HubState, node: &str, generation: u64, participants: Vec<String>) {
    let Some(peer) = state.peers.get_mut(node).filter(|peer| peer.generation == generation) else { return };
    peer.large_wanted = Some(participants.into_iter().collect());
}
