use std::time::Duration;

use cortex_mesh::Mesh;
use cortex_mesh::live::Connection;
use iroh::{EndpointAddr, EndpointId, RelayUrl};

use super::{Forwarder, forward_alpn};

/// How long one dial may take before the forwarder counts as unreachable for now.
const DIAL_TIMEOUT: Duration = Duration::from_secs(12);

/// A connection to the call forwarder the app named: to a program through the relay it is found
/// through, to a member as to any member.
pub(super) async fn reach_forwarder(mesh: &Mesh, forwarder: Forwarder) -> Result<Connection, String> {
    let (id, relay) = match forwarder {
        Forwarder::Member(node) => return mesh.dial_live(&node).await.map_err(|error| error.message),
        Forwarder::Program { id, relay } => (id, relay),
    };
    let relay = relay.parse::<RelayUrl>().map_err(|error| error.to_string())?;
    let id = id.parse::<EndpointId>().map_err(|error| error.to_string())?;
    let endpoint = mesh.endpoint().ok_or_else(|| "the mesh is not started".to_string())?;
    match tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(EndpointAddr::new(id).with_relay_url(relay), &forward_alpn(&mesh.config.software))).await {
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("it did not answer".to_string()),
    }
}
