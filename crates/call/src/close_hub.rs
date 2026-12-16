use cortex_mesh::service::lock;

use super::{Event, HubState};

/// Nobody is in the call on this computer any more: the hub is gone, every button and key held for
/// someone in control is let go, every connection of the call is closed and every seat's client
/// with it, and the app hears it ([`Event::Closed`]).
pub(super) fn close_hub(mut state: HubState) {
    for (_, mut grant) in state.grants.drain() {
        grant.poster.release_all(&grant.area);
    }
    {
        let mut hubs = lock(&state.calls.hubs);
        if hubs.get(&state.call).is_some_and(|handle| handle.commands.same_channel(&state.commands)) {
            hubs.remove(&state.call);
        }
    }
    for peer in state.peers.values() {
        peer.way.close(0, b"left the call");
    }
    if let Some(forward) = state.forward.take() {
        forward.connection.close(0u32.into(), b"left the call");
    }
    if let Some(mesh) = state.calls.rooms.mesh() {
        mesh.spare_line(false);
    }
    state.happened(Event::Closed);
}
