use std::collections::hash_map::Entry;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cortex_call::{KEY_ASK_FIRST, LineHandle, LinePut, line_drop, line_put, new_line};

use crate::ask_key::ask_key;
use crate::write_video::write_video;
use crate::{Frame, OutKey, Paths, Sending, VideoOut, lock};

/// How long a computer must take every frame before it is sent one more temporal layer.
const RAISE_AFTER: Duration = Duration::from_secs(4);

/// One video frame of a computer: to every computer it named that is in the room, on that
/// sender's stream to it. A computer whose path takes less is sent fewer temporal layers, and none
/// of it while much waits there (`watch_down`). A computer that is behind is sent fewer temporal layers, and after a
/// base-layer frame that could not be sent, nothing more of that group: it could not be decoded.
/// The sender is then asked for a key frame (spaced out while that computer keeps falling
/// behind), and a key frame always goes in ahead of what is left of the old group.
pub(crate) fn forward_frame(sending: &Sending, kind: u8, place: u8, frame: Frame) {
    let mut paths = lock(&sending.paths);
    let Paths { listeners, outs } = &mut *paths;
    let now = Instant::now();
    for listener in listeners.iter() {
        let key = OutKey { to: listener.node, place, kind };
        let out = match outs.entry(key) {
            Entry::Occupied(occupied) => occupied.into_mut(),
            Entry::Vacant(vacant) => {
                let line = new_line();
                tokio::spawn(write_video(listener.connection.clone(), kind, sending.slot, place, line.clone()));
                vacant.insert(VideoOut { epoch: listener.epoch, line: LineHandle(line), key_asked: None, key_wait: KEY_ASK_FIRST, max_layer: u8::MAX, last_drop: None, broken: false, stopped: false })
            }
        };
        listener.down.offer(frame.layer, frame.record.len());
        if listener.down.stopped.load(Ordering::Relaxed) {
            if !out.stopped {
                out.stopped = true;
                out.broken = true;
                line_drop(&out.line.0);
            }
            continue;
        }
        if std::mem::take(&mut out.stopped) && !frame.key {
            ask_key(sending, out, kind, place, now);
        }
        if frame.layer > out.max_layer.min(listener.down.top.load(Ordering::Relaxed)) {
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
                listener.down.behind.store(true, Ordering::Relaxed);
                if frame.layer > 0 {
                    out.max_layer = frame.layer - 1;
                } else {
                    out.broken = true;
                    ask_key(sending, out, kind, place, now);
                }
            }
            LinePut::Closed => {
                outs.remove(&key);
            }
        }
    }
}
