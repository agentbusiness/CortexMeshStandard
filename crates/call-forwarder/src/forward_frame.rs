use std::sync::Mutex;
use std::time::{Duration, Instant};

use cortex_call::{ForwardLine, KEY_ASK_FIRST, KEY_ASK_LONGEST, LineHandle, LinePut, line_put, new_line};

use crate::write_video::write_video;
use crate::{Frame, OutKey, Room, VideoOut};

/// How long a computer must take every frame before it is sent one more temporal layer.
const RAISE_AFTER: Duration = Duration::from_secs(4);

/// One video frame of the computer `node`: to every computer it named that is in the room, on
/// that sender's stream to it. A computer that is behind is sent fewer temporal layers, and after
/// a base-layer frame that could not be sent, nothing more of that group: it could not be
/// decoded. The sender is then asked for a key frame (spaced out while that computer keeps
/// falling behind), and a key frame always goes in ahead of what is left of the old group.
pub(crate) fn forward_frame(room: &Mutex<Room>, node: &str, kind: u8, place: u8, frame: Frame) {
    let mut held = room.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let held = &mut *held;
    let Some(sender) = held.members.get(node) else { return };
    let slot = sender.slot;
    let now = Instant::now();
    for other in &sender.to {
        let Some(listener) = held.members.get(other) else { continue };
        let key = OutKey { to: other.clone(), slot, place, kind };
        let out = held.outs.entry(key.clone()).or_insert_with(|| {
            let line = new_line();
            tokio::spawn(write_video(listener.connection.clone(), kind, slot, place, line.clone()));
            VideoOut { line: LineHandle(line), key_asked: None, key_wait: KEY_ASK_FIRST, max_layer: u8::MAX, last_drop: None, broken: false }
        });
        if frame.layer > out.max_layer {
            continue;
        }
        if out.broken {
            if !frame.key {
                continue;
            }
            out.broken = false;
        }
        match line_put(&out.line.0, frame.clone(), frame.key) {
            LinePut::Taken => {
                if out.max_layer != u8::MAX && out.last_drop.is_some_and(|dropped| now.duration_since(dropped) >= RAISE_AFTER) {
                    out.max_layer = if out.max_layer >= 2 { u8::MAX } else { out.max_layer + 1 };
                    out.last_drop = Some(now);
                }
            }
            LinePut::Full => {
                out.last_drop = Some(now);
                if frame.layer > 0 {
                    out.max_layer = frame.layer - 1;
                } else {
                    out.broken = true;
                    if out.key_asked.is_none_or(|at| now.duration_since(at) >= out.key_wait) {
                        if let Some(at) = out.key_asked {
                            let since = now.duration_since(at);
                            out.key_wait = if since >= KEY_ASK_LONGEST * 2 { KEY_ASK_FIRST } else { (out.key_wait * 2).min(KEY_ASK_LONGEST) };
                        }
                        out.key_asked = Some(now);
                        let _ = sender.lines.try_send(ForwardLine::Keyframe { place, kind });
                    }
                }
            }
            LinePut::Closed => {
                held.outs.remove(&key);
            }
        }
    }
}
