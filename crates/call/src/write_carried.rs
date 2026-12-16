use std::sync::Arc;

use tokio::sync::mpsc;

use super::carry::CarrySeal;
use super::{Calls, ControlLine, ForwardLine, seal_carried, with_proofs};

/// Writes the lines a hub has for the computer `node`, sealed, to the forwarder that carries
/// them, until the peer is gone.
pub(super) async fn write_carried(calls: Arc<Calls>, room: String, node: String, mut seal: CarrySeal, forward: mpsc::Sender<ForwardLine>, mut lines: mpsc::Receiver<ControlLine>) {
    while let Some(line) = lines.recv().await {
        let line = with_proofs(&calls, &room, line).await;
        match seal_carried(&mut seal, &node, &line) {
            Ok(sealed) => {
                if forward.send(sealed).await.is_err() {
                    return;
                }
            }
            Err(error) => tracing::warn!(%room, node = %&node[..node.len().min(10)], %error, "a line for a computer in a call was not sent"),
        }
    }
}
