use std::time::Instant;

use super::{ASK_AGAIN_EVERY, ControlLine, ForwardLine, HubState, Unopened};

/// Media that came through the forwarder under the number `slot` (from `node`, when the number is
/// known) could not be opened here, for `why`. It is logged once in a call for each number and
/// reason, and what is missing is asked for again, at most every `ASK_AGAIN_EVERY`: the
/// forwarder's list of who is in the call when the number is unknown, the sender's keys when they
/// are missing or do not open it.
///
/// Until 2026-12-14 such media was passed by without a word: a computer whose list or keys went
/// missing heard and saw nothing of that sender for the rest of the call, and the sender, whose
/// way to it was the forwarder's, never learned of it.
pub(super) fn forward_unopened(state: &mut HubState, slot: u16, node: Option<&str>, why: Unopened) {
    if state.unopened.insert((slot, why)) {
        let short = node.map(|node| &node[..node.len().min(10)]);
        tracing::info!(room = %state.room, call = %state.call, slot, node = ?short, ?why, "media came through the forwarder that could not be opened here; what is missing is asked for again");
    }
    let now = Instant::now();
    let due = |asked: Option<Instant>| asked.is_none_or(|at| now.duration_since(at) >= ASK_AGAIN_EVERY);
    match why {
        Unopened::UnknownSlot => {
            if let Some(forward) = state.forward.as_mut()
                && due(forward.members_asked)
                && forward.lines.try_send(ForwardLine::MembersAgain).is_ok()
            {
                forward.members_asked = Some(now);
            }
        }
        Unopened::NoKey | Unopened::NotOpened => {
            if let Some(peer) = node.and_then(|node| state.peers.get_mut(node))
                && due(peer.key_asked)
                && peer.control.try_send(ControlLine::KeyAgain).is_ok()
            {
                peer.key_asked = Some(now);
            }
        }
        // Nothing to ask: the forwarder lists that computer, so `connect_peers` dials it, and its
        // keys come with the connection.
        Unopened::NoPeer => {}
    }
}
