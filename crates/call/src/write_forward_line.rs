use cortex_mesh::live::SendStream;

use super::ForwardLine;

/// One line to the forwarder, as a line of JSON.
pub(super) async fn write_forward_line(send: &mut SendStream, line: &ForwardLine) -> Result<(), String> {
    let mut text = serde_json::to_vec(line).map_err(|error| error.to_string())?;
    text.push(b'\n');
    send.write_all(&text).await.map_err(|error| error.to_string())
}
