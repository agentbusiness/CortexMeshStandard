use super::{HubState, PeerState};

/// The other computer in the call that `who` is in it on, when one is.
pub(super) fn peer_of<'a>(state: &'a HubState, who: &str) -> Option<(&'a String, &'a PeerState)> {
    state.peers.iter().find(|(_, peer)| peer.participants.iter().any(|participant| participant == who))
}
