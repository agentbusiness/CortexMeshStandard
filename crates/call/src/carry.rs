//! A pair of computers in a call that cannot connect to each other, carried by the call forwarder
//! (`docs/calls.md`, *The carried way*).
//!
//! What a pair needs of each other beside the media is its control stream: the hellos, the check,
//! the media keys and the lines after them. Between two computers that both reach the forwarder
//! and not each other, those lines go through it, sealed end to end: each makes a key for this
//! one session, signs it with its mesh key ([`carry_offer`]), and both derive the keys the lines
//! are sealed under ([`carry_keys`]). The forwarder hands the lines on and can neither read, make
//! up, reorder nor repeat one. Voice and video then go through it as in any large call.
//!
//! The computer whose key sorts lower opens the session ([`carry_open`]) and the other answers
//! ([`carry_answer`]); the other asks for it when it is the one that finds the lower one out of
//! reach. A direct connection, whenever one comes up, replaces it.

use std::sync::Arc;

use aes_gcm::Aes256Gcm;
use cortex_mesh::live::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc};

use super::ForwardLine;

/// How long one computer waits for the other's next line while a session opens: a handshake's
/// wait, after which the next failed dial opens another.
pub(super) const CARRY_ANSWER: std::time::Duration = std::time::Duration::from_secs(10);
/// What one session has waiting to be opened. A line past it is lost, which ends the session.
pub(super) const CARRY_QUEUE: usize = 256;
/// The longest control line carried, in bytes before it is sealed: sealed and encoded it stays
/// under the longest line the forwarder takes.
pub(super) const LONGEST_CARRIED: usize = 180 * 1024;

/// One line of a carried session between two computers, as the forwarder hands it on
/// ([`ForwardLine::Carry`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub(super) enum CarryLine {
    /// The writing computer cannot reach the reading one, whose turn it is to open a session.
    Ask,
    /// Opens a session: the writing computer's key for it, signed with its mesh key.
    Open { key: String, signature: String },
    /// Answers the session opened with the key `to`.
    Opened { to: String, key: String, signature: String },
    /// One control line, sealed. `number` counts this direction's lines from 0.
    Sealed { session: String, number: u64, sealed: String },
    /// The session is over on the writing computer, or was never known there.
    Close { session: String },
}

/// Seals this computer's lines of one session.
pub(super) struct CarrySeal {
    pub session: String,
    pub cipher: Aes256Gcm,
    pub number: u64,
}

/// Opens the other computer's lines of one session, each once and in order.
pub(super) struct CarryOpen {
    pub session: String,
    pub cipher: Aes256Gcm,
    pub number: u64,
}

/// A session as the hub hands it lines.
pub(super) struct Carry {
    /// Which session: a later one with the same computer replaces it.
    pub id: u64,
    pub incoming: mpsc::Sender<CarryLine>,
}

/// A session both computers checked, as it becomes a peer.
pub(super) struct Carried {
    pub id: u64,
    pub seal: CarrySeal,
    pub open: CarryOpen,
    pub incoming: mpsc::Receiver<CarryLine>,
    /// The way to the forwarder it goes over.
    pub lines: mpsc::Sender<ForwardLine>,
}

/// What a checked computer is reached over, as dialing, accepting or carrying hands it to the hub.
pub(super) enum PeerWire {
    /// A live connection: its control stream both ways, what was read past the hello, and whether
    /// this computer dialled it.
    Direct {
        connection: Connection,
        control: SendStream,
        control_in: RecvStream,
        pending: Vec<u8>,
        dialed: bool,
    },
    Carried(Box<Carried>),
}

/// The way to a computer in the call.
pub(super) enum Way {
    Direct(Connection),
    Carried { node: String, session: String, lines: mpsc::Sender<ForwardLine>, stop: Arc<Notify> },
}

impl Way {
    /// The live connection to it; `None` when the forwarder carries the pair.
    pub(super) fn direct(&self) -> Option<&Connection> {
        match self {
            Way::Direct(connection) => Some(connection),
            Way::Carried { .. } => None,
        }
    }

    /// Ends it, and the other computer hears it.
    pub(super) fn close(&self, code: u32, reason: &[u8]) {
        match self {
            Way::Direct(connection) => connection.close(code.into(), reason),
            Way::Carried { node, session, lines, stop } => {
                let _ = lines.try_send(carry_line(node, &CarryLine::Close { session: session.clone() }));
                stop.notify_one();
            }
        }
    }

    /// Why it ended, for the log.
    pub(super) fn ended(&self) -> String {
        match self {
            Way::Direct(connection) => format!("{:?}", connection.close_reason()),
            Way::Carried { .. } => "the forwarder carries it no more".to_string(),
        }
    }
}

/// How a computer in the call is reached now, as its dial asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    Not,
    Carried,
    Direct,
}

/// `line` for the computer `node`, as the forwarder is told it.
pub(super) fn carry_line(node: &str, line: &CarryLine) -> ForwardLine {
    ForwardLine::Carry { node: node.to_string(), line: serde_json::to_value(line).unwrap_or_default() }
}
