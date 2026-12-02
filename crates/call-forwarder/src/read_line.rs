use iroh::endpoint::RecvStream;

use cortex_call::ForwardLine;

/// The longest control line: the listeners of a computer in a large call.
const LONGEST_LINE: usize = 256 * 1024;

/// The next control line; `None` when the stream ended. `pending` holds what was read past the
/// line, for the next read. A line that is not one of the known kinds is skipped.
pub(crate) async fn read_line(recv: &mut RecvStream, pending: &mut Vec<u8>) -> Result<Option<ForwardLine>, String> {
    loop {
        if let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            match serde_json::from_slice::<ForwardLine>(&line[..end]) {
                Ok(line) => return Ok(Some(line)),
                Err(_) => continue,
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
