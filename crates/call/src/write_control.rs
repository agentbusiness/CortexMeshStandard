use std::sync::Arc;

use cortex_mesh::live::SendStream;
use tokio::sync::mpsc;

use super::{Calls, ControlLine, with_proofs, write_line};

/// Writes the lines a hub has for one peer's control stream until the peer is gone.
pub(super) async fn write_control(calls: Arc<Calls>, room: String, mut send: SendStream, mut lines: mpsc::Receiver<ControlLine>) {
    while let Some(line) = lines.recv().await {
        let line = with_proofs(&calls, &room, line).await;
        if write_line(&mut send, &line).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}
