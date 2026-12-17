use iroh::RelayUrl;

use super::{Calls, Forwarder};

/// The forwarder the app names for `call` of `room` after `tried` that could not be reached; `None`
/// also while this computer is on no mesh, or does not use the relay a program is found through.
pub(super) fn forwarder_now(calls: &Calls, room: &str, call: &str, tried: u32) -> Option<Forwarder> {
    let mesh = calls.rooms.mesh()?;
    calls.rooms.forwarder(room, call, tried).filter(|forwarder| match forwarder {
        Forwarder::Member(_) => true,
        Forwarder::Program { relay, .. } => relay.parse::<RelayUrl>().is_ok_and(|relay| mesh.relays_in_use().contains(&relay)),
    })
}
