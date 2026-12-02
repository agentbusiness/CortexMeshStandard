use std::sync::Arc;

use cortex_mesh::live::Connection;
use cortex_mesh::service::lock;

use super::{Calls, ControlLine, HubCommand, read_line, verify_peer, write_line};

/// A live connection another computer of the mesh dialled (`cortex/live/1`, admitted by the mesh
/// as a member's): its hello names a call someone is in on this computer, and every participant
/// it names is a member of the room now with that computer proven to speak for them, or it is
/// closed. Then this computer says hello back and the call's hub takes it.
pub(super) async fn serve_live(calls: Arc<Calls>, node: String, connection: Connection) {
    let Ok((mut send, mut recv)) = connection.accept_bi().await else { return };
    let mut pending = Vec::new();
    let short = node[..node.len().min(10)].to_string();
    let Ok(Some(ControlLine::Hello { room, call, participants, proofs, decodes, hub: their_hub })) = read_line(&mut recv, &mut pending).await else {
        tracing::info!(node = %short, "a computer opened a call's media connection and did not say hello");
        connection.close(5u32.into(), b"no hello");
        return;
    };
    let Some(hub) = lock(&calls.hubs).get(&call).filter(|hub| hub.shared.room == room).cloned() else {
        tracing::info!(node = %short, %room, %call, "a computer asked for a call's media that nobody here is in yet");
        connection.close(4u32.into(), b"not in this call");
        return;
    };
    if !verify_peer(&calls, &node, &room, &participants, &proofs).await {
        connection.close(5u32.into(), b"refused");
        return;
    }
    let proofs = match calls.rooms.proofs().await {
        Ok(proofs) => proofs,
        Err(error) => {
            tracing::warn!(%error, "this computer's participants could not be shown for a call");
            connection.close(6u32.into(), b"unavailable");
            return;
        }
    };
    let hello = ControlLine::Hello { room, call, participants: lock(&hub.shared.participants).clone(), proofs, decodes: lock(&hub.shared.decodes).clone(), hub: hub.shared.id.clone() };
    if write_line(&mut send, &hello).await.is_err() {
        return;
    }
    let _ = hub.commands.send(HubCommand::PeerUp { node, hub: their_hub, connection, participants, decodes, control: send, control_in: recv, pending, dialed: false }).await;
}
