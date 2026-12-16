use super::{HubHandle, HubState, dial_forwarder, forwarder_addr};

/// The call's connection to the forwarder is dialled, when there is a forwarder and no connection
/// is up or on its way: from the moment someone is in the call here, before any other computer is
/// reached. The forwarder lists only who is connected to it, and that list is how computers that
/// heard nothing of each other find each other (`connect_peers`). Until 2026-12-16 it waited for a
/// first connected computer, so one that reached nobody was listed nowhere.
pub(super) fn connect_forwarder(state: &mut HubState) {
    if state.forward.is_some() || state.forward_dialing || forwarder_addr(&state.calls).is_none() {
        return;
    }
    state.forward_dialing = true;
    let handle = HubHandle { commands: state.commands.clone(), shared: state.shared.clone() };
    tokio::spawn(dial_forwarder(state.calls.clone(), handle, state.call.clone()));
}
