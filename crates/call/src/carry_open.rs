use std::sync::Arc;

use tokio::sync::mpsc;

use super::carry::{CARRY_ANSWER, Carried, CarryLine, PeerWire, carry_line};
use super::{Calls, ControlLine, ForwardLine, HubCommand, HubHandle, carry_keys, carry_offer, carry_offered, forward_room, our_hello, seal_carried, take_carried, verify_peer};

/// Opens a carried session with the computer `node`, whose key sorts higher: this computer's key
/// for it and the other's answer, then the hellos both ways and the check, exactly as a dialled
/// connection has them. The hub gets the session as a peer, or hears that it did not open. `first`
/// is how long to wait before it.
#[allow(clippy::too_many_arguments)]
pub(super) async fn carry_open(
    calls: Arc<Calls>,
    hub: HubHandle,
    call: String,
    node: String,
    id: u64,
    lines: mpsc::Sender<ForwardLine>,
    incoming: mpsc::Receiver<CarryLine>,
    first: std::time::Duration,
) {
    tokio::time::sleep(first).await;
    let failed = match open(&calls, &hub, &call, &node, id, lines, incoming).await {
        Ok(up) => hub.commands.send(up).await.err().map(|_| "the call ended here".to_string()),
        Err(error) => Some(error),
    };
    if let Some(error) = failed {
        tracing::info!(room = %hub.shared.room, %call, node = %&node[..node.len().min(10)], %error, "a computer in a call could not be reached through the forwarder either yet");
        let _ = hub.commands.send(HubCommand::CarryEnded { node, id, again: false }).await;
    }
}

async fn open(calls: &Calls, hub: &HubHandle, call: &str, node: &str, id: u64, lines: mpsc::Sender<ForwardLine>, mut incoming: mpsc::Receiver<CarryLine>) -> Result<HubCommand, String> {
    let ended = || "the connection to the forwarder ended".to_string();
    let silent = |_| "it did not answer".to_string();
    let mesh = calls.rooms.mesh().ok_or_else(|| "this computer is not on a mesh".to_string())?;
    let room = hub.shared.room.clone();
    let name = forward_room(&mesh.config.software, &room, call);
    let (secret, key, signature) = carry_offer(&mesh, &name, node, "")?;
    lines.send(carry_line(node, &CarryLine::Open { key: key.clone(), signature })).await.map_err(|_| ended())?;
    let answered = async {
        while let Some(line) = incoming.recv().await {
            if let CarryLine::Opened { to, key: theirs, signature } = line
                && to == key
            {
                return Ok((theirs, signature));
            }
        }
        Err(ended())
    };
    let (theirs, signature) = tokio::time::timeout(CARRY_ANSWER, answered).await.map_err(silent)??;
    if !carry_offered(&mesh, &name, node, &theirs, &key, &signature) {
        return Err("its answer is not signed by it".to_string());
    }
    let (mut seal, mut open) = carry_keys(&mesh, &name, node, secret, &key, &theirs)?;
    lines.send(seal_carried(&mut seal, node, &our_hello(calls, hub, call).await?)?).await.map_err(|_| ended())?;
    let hello = tokio::time::timeout(CARRY_ANSWER, take_carried(&mut open, &mut incoming)).await.map_err(silent)??;
    let Some(ControlLine::Hello { room: their_room, call: their_call, participants, proofs, decodes, hub: their_hub, companions }) = hello else {
        return Err("it did not say hello".to_string());
    };
    if their_room != room || their_call != call || !verify_peer(calls, node, &room, &participants, &proofs).await {
        let _ = lines.send(carry_line(node, &CarryLine::Close { session: open.session.clone() })).await;
        return Err("its participants are not in this call".to_string());
    }
    Ok(HubCommand::PeerUp { node: node.to_string(), hub: their_hub, participants, companions, decodes, wire: PeerWire::Carried(Box::new(Carried { id, seal, open, incoming, lines })) })
}
