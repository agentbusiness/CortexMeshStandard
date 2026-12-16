use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cortex_call::{Pace, Paced, path_now};
use iroh::endpoint::Connection;

use crate::downlink::Downlink;

/// How often a computer's path is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// Over how long what there is for it is measured before its layers are chosen again.
const CHOOSE: Duration = Duration::from_millis(1000);
/// The pictures it is sent to begin with, and at most: many people's together, in bits a second.
const START: u32 = 2_000_000;
const MOST: u32 = 100_000_000;

/// Looks at the path to one computer for as long as it is connected, and keeps what it is sent of
/// everyone's pictures to what the path takes without the voice waiting behind them, by the
/// same rule as in the app ([`Pace`]): fewer temporal layers, and none at all while much waits.
/// One computer on a weak path gets less, and nobody else does.
pub(crate) async fn watch_down(connection: Connection, down: Arc<Downlink>) {
    let mut pace = Pace::new(START, MOST, Instant::now());
    let mut looks = tokio::time::interval(LOOK);
    looks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut chosen = Instant::now();
    loop {
        looks.tick().await;
        if connection.close_reason().is_some() {
            return;
        }
        let Some(path) = path_now(&connection) else { continue };
        let now = Instant::now();
        let paced = pace.look(path, down.behind.swap(false, Ordering::Relaxed), now);
        match paced {
            Paced::Stopped => {
                down.stopped.store(true, Ordering::Relaxed);
                tracing::info!(node = %connection.remote_id().fmt_short(), rtt_ms = path.rtt.as_millis() as u64, "a computer's path is behind: it is sent no pictures until the voice is on time again");
            }
            Paced::Resumed => {
                down.stopped.store(false, Ordering::Relaxed);
                tracing::info!(node = %connection.remote_id().fmt_short(), rtt_ms = path.rtt.as_millis() as u64, rate = pace.rate(), "a computer is sent pictures again");
            }
            Paced::Same | Paced::Moved => {}
        }
        let long = now.duration_since(chosen);
        if long >= CHOOSE || paced == Paced::Resumed {
            chosen = now;
            down.top.store(down.fits(pace.rate(), long.as_secs_f64()), Ordering::Relaxed);
        }
    }
}
