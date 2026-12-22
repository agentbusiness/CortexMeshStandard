use std::collections::BTreeMap;
use std::time::Instant;

use super::{KEY_ASK_FIRST, KEY_ASK_LONGEST, KeyAsk, SeatState, Source, ask_key};

/// A group of the pictures of `source` here (camera, shared screen or companion) broke on its way to a path:
/// nothing more of it can be decoded there, so their client is asked for a key frame at once rather
/// than at its own next one. While groups keep breaking on that path the asks space out, doubling
/// up to `KEY_ASK_LONGEST`, so a key frame has time to get through; a quiet while starts over.
pub(super) fn ask_client_key(seats: &BTreeMap<String, SeatState>, source: &Source, screen: bool, ask: &mut KeyAsk, now: Instant) {
    if let Some(at) = ask.at {
        let since = now.duration_since(at);
        if since < ask.wait {
            return;
        }
        ask.wait = if since >= KEY_ASK_LONGEST * 2 { KEY_ASK_FIRST } else { (ask.wait * 2).min(KEY_ASK_LONGEST) };
    }
    ask.at = Some(now);
    ask_key(seats, source, screen);
}
