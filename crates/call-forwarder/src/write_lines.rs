use bytes::Bytes;
use iroh::endpoint::SendStream;
use tokio::sync::mpsc;

use cortex_call::ForwardLine;

/// `line` as it goes on a control stream: a line of JSON.
pub(crate) fn encode(line: &ForwardLine) -> Bytes {
    let mut text = serde_json::to_vec(line).unwrap_or_default();
    text.push(b'\n');
    text.into()
}

/// Writes the lines the forwarder has for one computer until the computer is gone.
pub(crate) async fn write_lines(mut send: SendStream, mut lines: mpsc::Receiver<Bytes>) {
    while let Some(line) = lines.recv().await {
        if send.write_chunk(line).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}
