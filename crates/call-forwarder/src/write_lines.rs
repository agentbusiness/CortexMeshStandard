use iroh::endpoint::SendStream;
use tokio::sync::mpsc;

use cortex_call::ForwardLine;

/// Writes the lines the forwarder has for one computer, each as a line of JSON, until the
/// computer is gone.
pub(crate) async fn write_lines(mut send: SendStream, mut lines: mpsc::Receiver<ForwardLine>) {
    while let Some(line) = lines.recv().await {
        let Ok(mut text) = serde_json::to_vec(&line) else { continue };
        text.push(b'\n');
        if send.write_all(&text).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}
