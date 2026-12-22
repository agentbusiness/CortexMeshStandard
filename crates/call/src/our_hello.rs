use cortex_mesh::service::lock;

use super::{Calls, ControlLine, HubHandle};

/// This computer's hello for `call`: who it is in the call for now, with its statements for them,
/// the companions its clients send, and what they decode.
pub(super) async fn our_hello(calls: &Calls, hub: &HubHandle, call: &str) -> Result<ControlLine, String> {
    let proofs = calls.rooms.proofs(hub.shared.room.clone()).await?;
    Ok(ControlLine::Hello {
        room: hub.shared.room.clone(),
        call: call.to_string(),
        participants: lock(&hub.shared.participants).clone(),
        proofs,
        decodes: lock(&hub.shared.decodes).clone(),
        hub: hub.shared.id.clone(),
        companions: lock(&hub.shared.companions).clone(),
    })
}
