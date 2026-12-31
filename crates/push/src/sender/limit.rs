//! How often one token may be woken: a few times a minute. Held in memory only, by a digest of the
//! token; a count whose minute ended starts again, and ended ones make room when it is full.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ring::digest::{SHA256, digest};

/// Wakes one token may have in [`WINDOW`].
pub(crate) const PER_WINDOW: u32 = 5;
/// The stretch the wakes are counted in.
pub(crate) const WINDOW: Duration = Duration::from_secs(60);
/// The most tokens counted at once; a token past them waits until a minute frees room.
const MOST: usize = 100_000;

/// The wakes of each token in its current minute.
#[derive(Default)]
pub(crate) struct Limit {
    seen: Mutex<HashMap<[u8; 32], Window>>,
}

struct Window {
    start: Instant,
    count: u32,
}

/// Why a wake waits.
pub(crate) enum Held {
    /// This token had its wakes this minute.
    Token,
    /// So many tokens are counted that no more can be.
    Full,
}

impl Limit {
    /// Counts one wake of `token`, or says why it waits.
    pub(crate) fn take(&self, token: &str) -> Result<(), Held> {
        let mut key = [0u8; 32];
        key.copy_from_slice(digest(&SHA256, token.as_bytes()).as_ref());
        let now = Instant::now();
        let mut seen = crate::lock(&self.seen);
        if seen.len() >= MOST && !seen.contains_key(&key) {
            seen.retain(|_, window| now.duration_since(window.start) < WINDOW);
            if seen.len() >= MOST {
                return Err(Held::Full);
            }
        }
        let window = seen.entry(key).or_insert(Window { start: now, count: 0 });
        if now.duration_since(window.start) >= WINDOW {
            *window = Window { start: now, count: 0 };
        }
        if window.count >= PER_WINDOW {
            return Err(Held::Token);
        }
        window.count += 1;
        Ok(())
    }
}
