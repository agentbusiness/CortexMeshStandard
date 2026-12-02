use cortex_mesh::live::RecvStream;

use super::ControlLine;

/// The longest control line: a hello with the statements for every participant of a computer.
const LONGEST_LINE: usize = 4 * 1024 * 1024;

/// The next control line; `None` when the stream ended. `pending` holds what was read past the
/// line, for the next read. A line that is not one of the known kinds is skipped.
pub(super) async fn read_line(recv: &mut RecvStream, pending: &mut Vec<u8>) -> Result<Option<ControlLine>, String> {
    loop {
        if let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            match serde_json::from_slice::<ControlLine>(&line[..end]) {
                Ok(line) => return Ok(Some(line)),
                Err(error) => {
                    tracing::debug!(%error, "a control line of a call could not be read");
                    continue;
                }
            }
        }
        if pending.len() > LONGEST_LINE {
            return Err("a control line was too long".to_string());
        }
        match recv.read_chunk(64 * 1024).await.map_err(|error| error.to_string())? {
            Some(chunk) => pending.extend_from_slice(&chunk),
            None => return Ok(None),
        }
    }
}
