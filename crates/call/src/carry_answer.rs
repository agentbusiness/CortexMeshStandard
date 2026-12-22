use std::sync::Arc;

use tokio::sync::mpsc;

use super::carry::{CARRY_ANSWER, Carried, CarryLine, PeerWire, carry_line};
use super::{Calls, ControlLine, ForwardLine, HubCommand, HubHandle, carry_keys, carry_offer, carry_offered, forward_room, our_hello, seal_carried, take_carried, verify_peer};

/// Answers the carried session the computer `node`, whose key sorts lower, opened with `theirs`
/// (its key for it) and `signature`: this computer's key, then the other's hello, its check and
/// this computer's hello, exactly as an accepted connection has them. The hub gets the session as
/// a peer, or hears that it did not open.
#[allow(clippy::too_many_arguments)]
pub(super) async fn carry_answer(
    calls: Arc<Calls>,
    hub: HubHandle,
    call: String,
    node: String,
    id: u64,
    lines: mpsc::Sender<ForwardLine>,
    incoming: mpsc::Receiver<CarryLine>,
    theirs: String,
    signature: String,
) {
    let failed = match answer(&calls, &hub, &call, &node, id, lines, incoming, &theirs, &signature).await {
        Ok(up) => hub.commands.send(up).await.err().map(|_| "the call ended here".to_string()),
        Err(error) => Some(error),
    };
    if let Some(error) = failed {
        tracing::info!(room = %hub.shared.room, %call, node = %&node[..node.len().min(10)], %error, "a computer in a call that asked to be reached through the forwarder was not");
        let _ = hub.commands.send(HubCommand::CarryEnded { node, id, again: false }).await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn answer(
    calls: &Calls,
    hub: &HubHandle,
    call: &str,
    node: &str,
    id: u64,
    lines: mpsc::Sender<ForwardLine>,
    mut incoming: mpsc::Receiver<CarryLine>,
    theirs: &str,
    signature: &str,
) -> Result<HubCommand, String> {
    let ended = || "the connection to the forwarder ended".to_string();
    let mesh = calls.rooms.mesh().ok_or_else(|| "this computer is not on a mesh".to_string())?;
    let room = hub.shared.room.clone();
    let name = forward_room(&mesh.config.software, &room, call);
    if !carry_offered(&mesh, &name, node, theirs, "", signature) {
        return Err("its key is not signed by it".to_string());
    }
    let (secret, key, signature) = carry_offer(&mesh, &name, node, theirs)?;
    let (mut seal, mut open) = carry_keys(&mesh, &name, node, secret, &key, theirs)?;
    lines.send(carry_line(node, &CarryLine::Opened { to: theirs.to_string(), key, signature })).await.map_err(|_| ended())?;
    let hello = tokio::time::timeout(CARRY_ANSWER, take_carried(&mut open, &mut incoming)).await.map_err(|_| "it did not say hello in time".to_string())??;
    let Some(ControlLine::Hello { room: their_room, call: their_call, participants, proofs, decodes, hub: their_hub, companions }) = hello else {
        return Err("it did not say hello".to_string());
    };
    if their_room != room || their_call != call || !verify_peer(calls, node, &room, &participants, &proofs).await {
        let _ = lines.send(carry_line(node, &CarryLine::Close { session: open.session.clone() })).await;
        return Err("its participants are not in this call".to_string());
    }
    lines.send(seal_carried(&mut seal, node, &our_hello(calls, hub, call).await?)?).await.map_err(|_| ended())?;
    Ok(HubCommand::PeerUp { node: node.to_string(), hub: their_hub, participants, companions, decodes, wire: PeerWire::Carried(Box::new(Carried { id, seal, open, incoming, lines })) })
}
