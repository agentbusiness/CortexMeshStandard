//! What one path in a call is sent of the pictures, so that the voice is never late behind them.
//!
//! A path that is sent more than it carries does not lose it at first: the network in between
//! (a mobile router, a hotel) keeps it waiting, for seconds, and the voice waits behind it. The
//! round trip shows it at once, long before anything is lost, so that is what is watched: how much
//! longer it is than the path's own shortest. Pictures start small and grow while nothing waits;
//! as soon as something waits they shrink, and when much waits they stop until it is gone.
//!
//! Measured on 2026-12-16 with this rule and the one before it (which sent 4.5 Mbit/s from the
//! first moment and looked only at 800 ms or 8 % loss), over a path throttled to a fixed rate
//! behind a deep queue: voice that arrived within 300 ms went from 33 % to 96 % at 250 kbit/s, from
//! 62 % to 99 % at 800 kbit/s, and from 83 % to 100 % at 2 Mbit/s, with 30 pictures a second
//! instead of 7 to 9.

use std::time::{Duration, Instant};

use cortex_mesh::live::Connection;

/// The pictures a path is sent to begin with, and at least, in bits a second.
pub const PICTURES_START: u32 = 400_000;
pub const PICTURES_LEAST: u32 = 100_000;

/// How much longer than its shortest the round trip may be: up to the first, pictures may grow;
/// from the second, they shrink; from the third, they stop until it is below the fourth.
const EASY: Duration = Duration::from_millis(60);
const WAITING: Duration = Duration::from_millis(120);
const MUCH_WAITING: Duration = Duration::from_millis(250);
const GONE: Duration = Duration::from_millis(100);

/// The shortest round trip is of the last one to two of these: a path can become a longer one.
const SHORTEST_OVER: Duration = Duration::from_secs(30);
/// With pictures stopped this long, what still makes the round trip long is not theirs.
const STOPPED_MOST: Duration = Duration::from_secs(20);
/// How long after a change before pictures shrink again, and how long they grow after one.
const SHRINK_GAP: Duration = Duration::from_millis(750);
const GROW_GAP: Duration = Duration::from_secs(1);
const GROW_GAP_SLOW: Duration = Duration::from_secs(2);
/// How long the rate that was too much is remembered: below it pictures grow fast, near it slowly.
const REMEMBER: Duration = Duration::from_secs(15);
/// How long after something last waited a path still counts as weak.
const WEAK_FOR: Duration = Duration::from_secs(30);
/// Bytes sent since the last packet from the other side, from which its silence counts as waiting.
const SILENT_BYTES: u64 = 3000;
/// What was sent is measured over this long.
const MEASURE: Duration = Duration::from_millis(500);

/// One look at a connection: its round trip and its totals.
#[derive(Debug, Clone, Copy)]
pub struct PathNow {
    pub rtt: Duration,
    /// Packets that arrived, and bytes that were sent, since it came up.
    pub received: u64,
    pub sent: u64,
}

/// What one look at a path changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paced {
    Same,
    /// The pictures may take more, or must take less.
    Moved,
    /// Much waits on the path: no picture is sent, and what is on its way is dropped.
    Stopped,
    /// Pictures go again, from a key frame.
    Resumed,
}

/// The pictures one path is sent (see the module).
#[derive(Debug)]
pub struct Pace {
    rate: u32,
    most: u32,
    /// The shortest round trip in this stretch of time and in the one before, and since when.
    shortest: Option<Duration>,
    before: Option<Duration>,
    since: Instant,
    /// Packets heard at the last look that heard one, when, and what had been sent by then.
    heard: (u64, Instant, u64),
    /// What is sent, in bits a second, and where its measure began.
    sending: u32,
    measured: (u64, Instant),
    changed: Instant,
    grow_gap: Duration,
    /// The rate that was too much, and when.
    too_much: Option<(u32, Instant)>,
    stopped: Option<Instant>,
    /// When something last waited on this path, while that is not long ago.
    waited: Option<Instant>,
}

impl Pace {
    /// A path just came up: it is sent pictures of `start` bits a second, and never more than
    /// `most`.
    pub fn new(start: u32, most: u32, now: Instant) -> Pace {
        Pace {
            rate: start.min(most),
            most,
            shortest: None,
            before: None,
            since: now,
            heard: (0, now, 0),
            sending: 0,
            measured: (0, now),
            changed: now,
            grow_gap: GROW_GAP,
            too_much: None,
            stopped: None,
            waited: None,
        }
    }

    /// What the pictures on this path may take, in bits a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Whether no picture is sent now.
    pub fn stopped(&self) -> bool {
        self.stopped.is_some()
    }

    /// How far the path is spared, for the people who look at the call: 0 not at all (also while
    /// its pictures only start small, or are small because little moves in them), 1 and 2 smaller pictures, 3 the smallest or none.
    pub fn spared(&self) -> u8 {
        match self.rate {
            _ if self.stopped() => 3,
            _ if self.waited.is_none() => 0,
            1_200_000.. => 0,
            500_000.. => 1,
            200_000.. => 2,
            _ => 3,
        }
    }

    /// The connection goes another way now: the round trip of the old one says nothing of it.
    pub fn path_changed(&mut self, now: Instant) {
        self.shortest = None;
        self.before = None;
        self.since = now;
    }

    /// One look at the path, about ten times a second. `behind`: since the last look voice or
    /// pictures had to wait here, or much of what was sent was lost.
    pub fn look(&mut self, path: PathNow, behind: bool, now: Instant) -> Paced {
        self.measure(path, now);
        let over = self.waits(path, now);
        if self.too_much.is_some_and(|(_, at)| now.duration_since(at) >= REMEMBER) {
            self.too_much = None;
        }
        if self.waited.is_some_and(|at| now.duration_since(at) >= WEAK_FOR) {
            self.waited = None;
        }
        let since = now.duration_since(self.changed);
        if let Some(at) = self.stopped {
            let gave_up = now.duration_since(at) >= STOPPED_MOST;
            if gave_up {
                self.path_changed(now);
            }
            if gave_up || over < GONE {
                self.stopped = None;
                self.change(self.rate, GROW_GAP, now);
                return Paced::Resumed;
            }
            return Paced::Same;
        }
        // What the path could not take is what went out, which may be less than it was allowed.
        let took = self.rate.min(self.sending.max(PICTURES_LEAST));
        if over > MUCH_WAITING {
            self.too_much = Some((took, now));
            self.waited = Some(now);
            self.stopped = Some(now);
            self.change((took / 4).clamp(PICTURES_LEAST, PICTURES_START), GROW_GAP, now);
            return Paced::Stopped;
        }
        if behind || over > WAITING {
            if since < SHRINK_GAP {
                return Paced::Same;
            }
            self.too_much = Some((took, now));
            self.waited = Some(now);
            self.change((took / 5 * 3).max(PICTURES_LEAST), GROW_GAP_SLOW, now);
            return Paced::Moved;
        }
        // A rate that is not used is not known to fit: it grows only as what is sent does.
        if over < EASY && since >= self.grow_gap && self.rate < self.most && self.rate / 2 <= self.sending {
            let fast = self.rate.saturating_add(self.rate / 2);
            if self.too_much.is_none_or(|(much, _)| fast < much) {
                self.change(fast.min(self.most), GROW_GAP, now);
            } else {
                self.change(self.rate.saturating_add(self.rate / 10).min(self.most), GROW_GAP_SLOW, now);
            }
            return Paced::Moved;
        }
        Paced::Same
    }

    fn change(&mut self, rate: u32, grow_gap: Duration, now: Instant) {
        self.rate = rate;
        self.grow_gap = grow_gap;
        self.changed = now;
    }

    /// What is sent, in bits a second, smoothed.
    fn measure(&mut self, path: PathNow, now: Instant) {
        let (bytes, at) = self.measured;
        let long = now.duration_since(at);
        if long >= MEASURE {
            let bits = (path.sent.saturating_sub(bytes) as f64 * 8.0 / long.as_secs_f64()) as u32;
            self.sending = self.sending / 2 + bits / 2;
            self.measured = (path.sent, now);
        }
    }

    /// How long what is sent waits on the way now: how much longer the round trip is than the
    /// shortest, or how long nothing has come back for what was sent (the round trip is only
    /// known once an answer arrives, which is late exactly when much waits).
    fn waits(&mut self, path: PathNow, now: Instant) -> Duration {
        if now.duration_since(self.since) >= SHORTEST_OVER {
            self.before = self.shortest.take();
            self.since = now;
        }
        let shortest = self.shortest.map_or(path.rtt, |shortest| shortest.min(path.rtt));
        self.shortest = Some(shortest);
        let shortest = self.before.map_or(shortest, |before| before.min(shortest));
        if path.received != self.heard.0 {
            self.heard = (path.received, now, path.sent);
        }
        let mut waits = path.rtt.saturating_sub(shortest);
        let silent = now.duration_since(self.heard.1);
        if path.sent.saturating_sub(self.heard.2) >= SILENT_BYTES && silent > shortest + EASY * 3 {
            waits = waits.max(silent - shortest - EASY);
        }
        waits
    }
}

/// One look at `connection` for [`Pace::look`]; `None` while it has no path.
pub fn path_now(connection: &Connection) -> Option<PathNow> {
    let rtt = connection.paths().iter().find(|path| path.is_selected()).map(|path| path.rtt())?;
    let stats = connection.stats();
    Some(PathNow { rtt, received: stats.udp_rx.datagrams, sent: stats.udp_tx.bytes })
}
