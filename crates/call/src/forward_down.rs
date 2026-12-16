use cortex_mesh::service::lock;

use super::{HubState, connect_forwarder, route_peers};

/// The connection `generation` to the forwarder ended: every computer is reached directly again
/// at once, what it carried ends, and the forwarder is dialled again.
pub(super) fn forward_down(state: &mut HubState, generation: u64) {
    if state.forward.as_ref().is_none_or(|forward| forward.generation != generation) {
        return;
    }
    let Some(forward) = state.forward.take() else { return };
    tracing::info!(
        room = %state.room,
        call = %state.call,
        reason = ?forward.connection.close_reason(),
        path = %forward.link.path,
        rtt_ms = forward.link.rtt_ms,
        loss = forward.link.loss,
        "the connection to the call forwarder ended"
    );
    forward.connection.close(0u32.into(), b"lost");
    lock(&state.shared.listed).clear();
    state.taken_up.clear();
    state.carries.clear();
    route_peers(state);
    connect_forwarder(state);
}
