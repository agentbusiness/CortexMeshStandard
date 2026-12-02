use cortex_mesh::live::SendStream;
use tokio::sync::mpsc;

use super::{ForwardLine, write_forward_line};

/// Writes the lines a hub has for the forwarder until the connection is gone.
pub(super) async fn write_forward_lines(mut send: SendStream, mut lines: mpsc::Receiver<ForwardLine>) {
    while let Some(line) = lines.recv().await {
        if write_forward_line(&mut send, &line).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}
