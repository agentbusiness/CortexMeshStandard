use std::sync::Arc;

use cortex_mesh::live::SendStream;
use tokio::sync::mpsc;

use super::{Calls, ControlLine, write_line};

/// Writes the lines a hub has for one peer's control stream until the peer is gone.
///
/// A line that says who this computer is in the call for leaves with this computer's
/// statements that it speaks for them, read at that moment: the other computer checks it as it checked the hello. When
/// they cannot be read the line leaves without them, and the other computer refuses it if it
/// names anyone.
pub(super) async fn write_control(calls: Arc<Calls>, mut send: SendStream, mut lines: mpsc::Receiver<ControlLine>) {
    while let Some(line) = lines.recv().await {
        let line = match line {
            ControlLine::Participants { participants, decodes, .. } => {
                let proofs = match calls.rooms.proofs().await {
                    Ok(proofs) => proofs,
                    Err(error) => {
                        tracing::warn!(%error, "this computer's participants could not be shown for a call");
                        Vec::new()
                    }
                };
                ControlLine::Participants { participants, proofs, decodes }
            }
            line => line,
        };
        if write_line(&mut send, &line).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}
