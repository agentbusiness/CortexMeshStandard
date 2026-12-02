use super::{Event, HubState, connect_peers};

/// The computer `node` answered a dial for this call that nobody is in it there
/// (`serve_live`'s "not in this call"): it has no hub for the call, which it has exactly while
/// someone is in it there, with a seat or away. Whoever this computer still showed in the call on
/// `node` left it there; what said so never arrived here. Without this they stayed in this
/// computer's view, and it dialled that computer every few seconds until the call ended. The app
/// takes them out of this computer's view only ([`Event::Absent`]).
pub(super) fn peer_absent(state: &mut HubState, node: &str) {
    if state.peers.contains_key(node) {
        return;
    }
    if state.present().iter().any(|participant| participant.node == node) {
        tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], "a computer this one showed in a call has nobody in it there: they are shown as gone");
        state.happened(Event::Absent { node });
    }
    connect_peers(state);
}
