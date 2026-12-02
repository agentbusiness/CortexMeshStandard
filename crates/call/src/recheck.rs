use super::{Event, HubState, peer_removed, seat_released, send_senders};

/// The room's members changed: a participant here who is no longer a member is out of the call
/// ([`Event::Removed`]), and a computer that names anyone who is no longer a member is cut off.
/// The names are read again.
pub(super) async fn recheck(state: &mut HubState) {
    if let Ok(names) = state.calls.rooms.names().await {
        state.names = names;
    }
    let members = match state.calls.rooms.members(state.room.clone()).await {
        Ok(members) => members,
        Err(error) => {
            tracing::warn!(%error, "a call's room could not be read to check its members");
            return;
        }
    };
    let removed_here: Vec<String> = state.present().into_iter().filter(|participant| participant.node == state.me && !members.contains(&participant.who)).map(|participant| participant.who).collect();
    for who in removed_here {
        seat_released(state, &who);
        state.seats.remove(&who);
        state.happened(Event::Removed { who: &who });
    }
    let cut: Vec<String> = state.peers.iter().filter(|(_, peer)| peer.participants.iter().any(|who| !who.is_empty() && !members.contains(who))).map(|(node, _)| node.clone()).collect();
    for node in cut {
        if let Some(peer) = state.peers.remove(&node) {
            peer.connection.close(5u32.into(), b"not a member");
            peer_removed(state, &node, &peer.participants);
        }
    }
    send_senders(state);
}
