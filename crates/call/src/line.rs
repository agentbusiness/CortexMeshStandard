//! The video waiting for one writer, on a computer in a call and on the forwarder alike: at most
//! [`VIDEO_QUEUE`] frames, all of the group being sent. A key frame always gets in: it starts a
//! new group, what still waits of the old one is dropped, and the writer leaves what it is writing
//! of it ([`write_fresh`]). A slow path is then never behind by more than the group it is on, and
//! a picture that stopped starts again at the next key frame, never after the old frames have
//! crawled through.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use cortex_mesh::live::SendStream;
use cortex_mesh::service::lock;
use tokio::sync::Notify;

/// Video frames waiting for one writer; when it is full the path is behind.
pub const VIDEO_QUEUE: usize = 8;

/// The frames waiting for one writer (see the module).
pub struct VideoLine<T> {
    waiting: Mutex<LineWaiting<T>>,
    /// Woken when a frame is put in, or the line is closed.
    put: Notify,
    /// Woken when a key frame starts a new group, or the line is closed.
    fresh: Notify,
}

struct LineWaiting<T> {
    /// Each frame with the number of its group.
    frames: VecDeque<(T, u64)>,
    group: u64,
    /// The group being written is given up ([`line_drop`]).
    dropped: bool,
    /// The holder dropped its end, or the writer stopped.
    closed: bool,
}

/// What a writer does next.
pub enum LineNext<T> {
    /// Write this frame, of the group with this number.
    Frame(T, u64),
    /// Reset the stream: nothing more of its group is sent ([`line_drop`]).
    Drop,
}

/// What became of a frame put in a [`VideoLine`].
pub enum LinePut {
    Taken,
    Full,
    Closed,
}

/// The holder's end of a [`VideoLine`]: dropping it closes the line, and the writer resets the
/// stream (what is left of it is of no use).
pub struct LineHandle<T>(pub Arc<VideoLine<T>>);

impl<T> Drop for LineHandle<T> {
    fn drop(&mut self) {
        let mut waiting = lock(&self.0.waiting);
        waiting.closed = true;
        waiting.frames.clear();
        drop(waiting);
        self.0.fresh.notify_one();
        self.0.put.notify_one();
    }
}

impl<T> VideoLine<T> {
    /// The writer stopped: nothing more is taken.
    pub fn close(&self) {
        lock(&self.waiting).closed = true;
    }
}

/// An empty [`VideoLine`], for a writer that has not started yet.
pub fn new_line<T>() -> Arc<VideoLine<T>> {
    Arc::new(VideoLine { waiting: Mutex::new(LineWaiting { frames: VecDeque::new(), group: 0, dropped: false, closed: false }), put: Notify::new(), fresh: Notify::new() })
}

/// Puts one frame in `line`. A key frame is always taken: what waits of the old group is dropped
/// and the writer is told to leave it. Any other frame is refused when [`VIDEO_QUEUE`] already
/// wait (the path is behind).
pub fn line_put<T>(line: &VideoLine<T>, frame: T, key: bool) -> LinePut {
    let mut waiting = lock(&line.waiting);
    if waiting.closed {
        return LinePut::Closed;
    }
    if key {
        waiting.frames.clear();
        waiting.group += 1;
    } else if waiting.frames.len() >= VIDEO_QUEUE {
        return LinePut::Full;
    }
    let group = waiting.group;
    waiting.frames.push_back((frame, group));
    drop(waiting);
    if key {
        line.fresh.notify_one();
    }
    line.put.notify_one();
    LinePut::Taken
}

/// Gives up the group being sent: what waits of it is dropped, the writer leaves what it is
/// writing and resets the stream, so nothing of it stands before the voice. The next frame put in
/// must be a key frame.
pub fn line_drop<T>(line: &VideoLine<T>) {
    let mut waiting = lock(&line.waiting);
    waiting.frames.clear();
    waiting.group += 1;
    waiting.dropped = true;
    drop(waiting);
    line.fresh.notify_one();
    line.put.notify_one();
}

/// What the writer of `line` does next, waiting for it; `None` once the line is closed (whatever
/// still waits then is of no use).
pub async fn line_take<T>(line: &VideoLine<T>) -> Option<LineNext<T>> {
    loop {
        {
            let mut waiting = lock(&line.waiting);
            if waiting.closed {
                return None;
            }
            if std::mem::take(&mut waiting.dropped) {
                return Some(LineNext::Drop);
            }
            if let Some((frame, group)) = waiting.frames.pop_front() {
                return Some(LineNext::Frame(frame, group));
            }
        }
        line.put.notified().await;
    }
}

/// Writes `bytes` of the group `group` on `open`, unless a newer group starts (or the line closes)
/// first: then the write is left half done and `None` comes back, and the caller resets the
/// stream. `Some(false)` when the stream failed.
pub async fn write_fresh<T>(open: &mut SendStream, bytes: &[u8], line: &VideoLine<T>, group: u64) -> Option<bool> {
    let write = open.write_all(bytes);
    tokio::pin!(write);
    loop {
        tokio::select! {
            written = &mut write => return Some(written.is_ok()),
            () = line.fresh.notified() => {
                let stale = {
                    let waiting = lock(&line.waiting);
                    waiting.closed || waiting.group != group
                };
                if stale {
                    return None;
                }
            }
        }
    }
}
