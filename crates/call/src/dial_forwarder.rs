use std::sync::Arc;
use std::time::Duration;

use super::{Calls, ForwardLine, HubCommand, HubHandle, forward_alpn, forward_room, forwarder_addr, write_forward_line};

/// The first wait between two tries, and the longest: a backoff timer, not a wait on an event.
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// How long one dial may take before the forwarder counts as unreachable for now.
const DIAL_TIMEOUT: Duration = Duration::from_secs(12);

/// Dials the call forwarder for the call until a connection is up or the hub is gone. A call
/// goes on without it: everything is then sent between the computers themselves.
pub(super) async fn dial_forwarder(calls: Arc<Calls>, hub: HubHandle, call: String) {
    let mut wait = FIRST_WAIT;
    loop {
        if hub.commands.is_closed() {
            break;
        }
        match try_dial(&calls, &hub, &call).await {
            Ok(()) => break,
            Err(error) => {
                tracing::info!(room = %hub.shared.room, %call, %error, retry_in_ms = wait.as_millis() as u64, "the call forwarder could not be reached yet");
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
    let _ = hub.commands.send(HubCommand::ForwardDialDone).await;
}

/// One try: the connection, and the line that says which call.
async fn try_dial(calls: &Calls, hub: &HubHandle, call: &str) -> Result<(), String> {
    let mesh = calls.rooms.mesh().ok_or_else(|| "this computer is not on a mesh".to_string())?;
    let address = forwarder_addr(calls).ok_or_else(|| "there is no call forwarder".to_string())?;
    let endpoint = mesh.endpoint().ok_or_else(|| "the mesh is not started".to_string())?;
    let software = &mesh.config.software;
    let connection = match tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(address, &forward_alpn(software))).await {
        Ok(Ok(connection)) => connection,
        Ok(Err(error)) => return Err(error.to_string()),
        Err(_) => return Err("it did not answer".to_string()),
    };
    let (mut send, recv) = connection.open_bi().await.map_err(|error| error.to_string())?;
    write_forward_line(&mut send, &ForwardLine::Join { room: forward_room(software, &hub.shared.room, call) }).await?;
    hub.commands.send(HubCommand::ForwardUp { connection, control: send, control_in: recv }).await.map_err(|_| "the call ended here".to_string())
}
