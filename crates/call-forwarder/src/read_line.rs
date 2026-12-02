use iroh::endpoint::RecvStream;

use cortex_call::ForwardLine;

/// The longest control line: the listeners of a computer in a large call.
const LONGEST_LINE: usize = 256 * 1024;

/// The next control line; `None` when the stream ended. `pending` holds what was read past the
/// line, for the next read. A line that is not one of the known kinds is skipped.
pub(crate) async fn read_line(recv: &mut RecvStream, pending: &mut Vec<u8>) -> Result<Option<ForwardLine>, String> {
    let mut searched = 0;
    loop {
        if let Some(found) = pending[searched..].iter().position(|byte| *byte == b'\n') {
            let end = searched + found;
            let line = serde_json::from_slice::<ForwardLine>(&pending[..end]);
            pending.drain(..=end);
            searched = 0;
            match line {
                Ok(line) => return Ok(Some(line)),
                Err(_) => continue,
            }
        }
        if pending.len() > LONGEST_LINE {
            return Err("a control line was too long".to_string());
        }
        searched = pending.len();
        match recv.read_chunk(64 * 1024).await.map_err(|error| error.to_string())? {
            Some(chunk) => pending.extend_from_slice(&chunk),
            None => return Ok(None),
        }
    }
}
