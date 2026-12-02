//! The call forwarder (`docs/relay.md`, *The forwarder*).
//!
//! Computers in a call normally send their voice and video to each other. In a large call, or
//! between two computers whose only path is a relay, each sends them here once instead, sealed
//! and signed, and the forwarder hands them to the computers the sender names. It never has a
//! key: it cannot open what it carries, and what it would make up fails the listeners' check.
//!
//! One connection per computer per call, on the forwarding protocol of the app it forwards for
//! (`<software>/forward/1`, [`cortex_call::forward_alpn`]). That app is fixed when its forwarder
//! is built: the app's forwarder binary is one call, `cortex_call_forwarder::main("<software>")`.
//!
//! - **Control**, the first two-way stream, as lines of JSON ([`cortex_call::ForwardLine`]): the
//!   computer joins a call by a name only the call's computers can work out, and says which
//!   computers its media is for; the forwarder says who is in the call and the number each one's
//!   media arrives under.
//! - **Voice**, one datagram per packet: `[0x01][place][counter u64][sealed][signature]` in,
//!   `[0x01][sender u16][place][counter u64][sealed][signature]` out. A computer whose path has
//!   voice waiting is not sent the packet: voice is never queued behind itself.
//! - **Video**, one stream per group of pictures: `[kind][place]` in, `[kind][sender u16][place]`
//!   out, then frames `[length u32][layer][key][counter u64][sealed][signature]`. A computer that
//!   is behind is sent fewer layers, and after a base-layer frame that could not be sent, nothing
//!   until the next key frame, which the sender is asked for at once (`ForwardLine::Keyframe`). A
//!   key frame always goes ahead of what is left of the old group, and the old stream is dropped
//!   even mid-frame ([`cortex_call::write_fresh`]): a slow computer is never behind by more than
//!   one group.

mod forward_frame;
mod forward_voice;
mod handler;
mod join_room;
mod leave_room;
mod read_control;
mod read_group;
mod read_line;
mod read_videos;
mod read_voice;
mod run;
mod serve_member;
mod settings;
mod tell_members;
mod write_lines;
mod write_video;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use cortex_call::{ForwardLine, LineHandle};
use iroh::endpoint::Connection;
use tokio::sync::mpsc;

/// The largest video frame taken.
pub(crate) const LARGEST_FRAME: usize = 8 * 1024 * 1024;
/// The longest name of a call, and the most computers one may name as its listeners.
pub(crate) const LONGEST_ROOM: usize = 128;
pub(crate) const MOST_LISTENERS: usize = 256;

/// Everything the forwarder holds.
pub(crate) struct Forwarder {
    /// The only computers served, by id; `None`: any computer.
    pub allow: Option<BTreeSet<String>>,
    pub rooms: Mutex<HashMap<String, Arc<Mutex<Room>>>>,
}

/// The computers of one call that are connected now.
#[derive(Default)]
pub(crate) struct Room {
    pub members: BTreeMap<String, Member>,
    pub next_slot: u16,
    pub next_epoch: u64,
    pub outs: HashMap<OutKey, VideoOut>,
}

/// One computer in a call.
pub(crate) struct Member {
    /// The number its media arrives under at the others.
    pub slot: u16,
    /// Which connection of that computer: a later one replaces an earlier one.
    pub epoch: u64,
    pub connection: Connection,
    pub lines: mpsc::Sender<ForwardLine>,
    /// The computers its media is for.
    pub to: BTreeSet<String>,
    /// The room for datagrams when none waits: what waits is this less the room now.
    pub datagram_room: usize,
}

/// One sender's video on its way to one computer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct OutKey {
    pub to: String,
    pub slot: u16,
    pub place: u8,
    pub kind: u8,
}

pub(crate) struct VideoOut {
    pub line: LineHandle<Frame>,
    /// When the sender was last asked for a key frame for this computer, and how long until it
    /// may be asked again.
    pub key_asked: Option<Instant>,
    pub key_wait: Duration,
    /// The highest temporal layer sent; frames above it are left out.
    pub max_layer: u8,
    pub last_drop: Option<Instant>,
    /// A base-layer frame was left out: nothing more of this group is sent.
    pub broken: bool,
}

/// One sealed video frame as it travels: `[length u32][layer][key][counter u64][sealed][signature]`.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    pub key: bool,
    pub layer: u8,
    pub record: Bytes,
}

/// The forwarder's whole `main`, for the calls of the app whose software id is `software`
/// (`cortex_mesh::Config::software`). The rest of its settings come from the environment
/// ([`settings`]).
pub fn main(software: &str) {
    tracing_subscriber::fmt().init();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "the call forwarder cannot start its async runtime");
            std::process::exit(1);
        }
    };
    if let Err(error) = runtime.block_on(run::run(software)) {
        tracing::error!(%error, "the call forwarder stopped");
        std::process::exit(1);
    }
}
