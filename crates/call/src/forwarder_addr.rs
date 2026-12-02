use iroh::{EndpointAddr, EndpointId, RelayUrl};

use super::Calls;

/// Where this computer reaches the call forwarder the app declares ([`crate::Rooms::forwarder`]):
/// through the relay it names, and only while this computer's mesh uses that relay. `None` when
/// the app declares none, this computer is on no mesh, or it uses another relay.
pub(crate) fn forwarder_addr(calls: &Calls) -> Option<EndpointAddr> {
    let forwarder = calls.rooms.forwarder()?;
    let relay = forwarder.relay.parse::<RelayUrl>().ok()?;
    if !calls.rooms.mesh()?.relays_in_use().contains(&relay) {
        return None;
    }
    let id = forwarder.id.parse::<EndpointId>().ok()?;
    Some(EndpointAddr::new(id).with_relay_url(relay))
}
