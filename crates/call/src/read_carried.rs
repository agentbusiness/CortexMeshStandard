use std::sync::Arc;

use tokio::sync::{Notify, mpsc};

use super::carry::{CarryLine, CarryOpen, carry_line};
use super::{Calls, ForwardLine, HubCommand, peer_line, take_carried};

/// Reads the lines the forwarder carries from the computer `node` until the session ends or
/// `stop` ends it, and hands each to the hub (`peer_line`); then the hub hears that the computer
/// is reached no more. A line that fails its check closes the session, and it is not opened again
/// for it.
#[allow(clippy::too_many_arguments)]
pub(super) async fn read_carried(
    calls: Arc<Calls>,
    room: String,
    node: String,
    id: u64,
    generation: u64,
    mut open: CarryOpen,
    mut incoming: mpsc::Receiver<CarryLine>,
    forward: mpsc::Sender<ForwardLine>,
    stop: Arc<Notify>,
    commands: mpsc::Sender<HubCommand>,
) {
    let again = loop {
        let taken = tokio::select! {
            taken = take_carried(&mut open, &mut incoming) => taken,
            () = stop.notified() => break false,
        };
        let line = match taken {
            Ok(Some(line)) => line,
            Ok(None) => break false,
            Err(error) => {
                tracing::info!(%room, node = %&node[..node.len().min(10)], %error, "what the forwarder carried between this computer and another in a call ended");
                let _ = forward.send(carry_line(&node, &CarryLine::Close { session: open.session.clone() })).await;
                break true;
            }
        };
        match peer_line(&calls, &room, &node, generation, line).await {
            Ok(Some(command)) => {
                if commands.send(command).await.is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(()) => {
                let _ = forward.send(carry_line(&node, &CarryLine::Close { session: open.session.clone() })).await;
                break false;
            }
        }
    };
    let _ = commands.send(HubCommand::PeerDown { node: node.clone(), generation }).await;
    let _ = commands.send(HubCommand::CarryEnded { node, id, again }).await;
}
