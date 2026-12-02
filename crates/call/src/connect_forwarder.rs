use super::{HubHandle, HubState, dial_forwarder, forwarder_addr};

/// The call's connection to the forwarder is dialled, when there is a forwarder, another
/// computer is in the call, and no connection is up or on its way.
pub(super) fn connect_forwarder(state: &mut HubState) {
    if state.forward.is_some() || state.forward_dialing || state.peers.is_empty() || forwarder_addr(&state.calls).is_none() {
        return;
    }
    state.forward_dialing = true;
    let handle = HubHandle { commands: state.commands.clone(), shared: state.shared.clone() };
    tokio::spawn(dial_forwarder(state.calls.clone(), handle, state.call.clone()));
}
