use std::time::Instant;

use cortex_call::{ForwardLine, KEY_ASK_FIRST, KEY_ASK_LONGEST};

use crate::write_lines::encode;
use crate::{Sending, VideoOut};

/// A group broke on its way to one computer: the sender is asked for a key frame, spaced out while
/// that computer keeps falling behind.
pub(crate) fn ask_key(sending: &Sending, out: &mut VideoOut, kind: u8, place: u8, now: Instant) {
    if out.key_asked.is_some_and(|at| now.duration_since(at) < out.key_wait) {
        return;
    }
    if let Some(at) = out.key_asked {
        let since = now.duration_since(at);
        out.key_wait = if since >= KEY_ASK_LONGEST * 2 { KEY_ASK_FIRST } else { (out.key_wait * 2).min(KEY_ASK_LONGEST) };
    }
    out.key_asked = Some(now);
    let _ = sending.lines.try_send(encode(&ForwardLine::Keyframe { place, kind }));
}
