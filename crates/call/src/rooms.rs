//! What only the app knows of its calls ([`Rooms`]): which participants are members of a room,
//! who is in its call and on which computer, how a computer proves it speaks for a participant,
//! how a participant is shown, and what becomes of the call's events.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cortex_mesh::Mesh;
use cortex_mesh::live::{Connection, RecvStream, SendStream};
use cortex_protocol::BoxFuture;
use serde::Deserialize;
use serde_json::Value;

/// The app's rooms, as the calls ask about them. Participants are named everywhere by the app's
/// key for them (the same text on every computer). One value serves every room and call.
pub trait Rooms: Send + Sync + 'static {
    /// The mesh this computer is on now; `None` while it is on none (no call has media then).
    fn mesh(&self) -> Option<Arc<Mesh>>;

    /// The call forwarder `call` of `room` uses; `None`: there is none, and media goes only between
    /// the computers themselves. Every computer of the call answers the same one, or they hand
    /// nothing on to each other. `tried`: how many could not be reached one after the other; the app
    /// names its next one, beginning again after its last.
    fn forwarder(&self, room: &str, call: &str, tried: u32) -> Option<Forwarder>;

    /// A member asks this computer to hand on a call's media, as the app named it there
    /// ([`Forwarder::Member`]). An app that does runs the forwarder in itself
    /// (`cortex_call_forwarder::Forwarding`); any other closes the connection.
    fn forward(&self, joined: Joined) {
        joined.connection.close(4u32.into(), b"no forwarder");
    }

    /// Everyone the app knows in `call` of `room` now and on which computer, as this computer
    /// sees it; empty when `call` is not the room's call (any more). Read often and under no
    /// await: an answer from what the app holds in memory.
    fn present(&self, room: &str, call: &str) -> Vec<Present>;

    /// This computer's statements that it speaks for the participants it is in the call of `room`
    /// for, as [`Rooms::proven`] on another computer reads them, with whatever else shows that
    /// they belong in it. Sent with every hello and every change of who is in the call here.
    fn proofs(&self, room: String) -> BoxFuture<'static, Result<Vec<Value>, String>>;

    /// The participants the computer `node` (as the mesh authenticated it) proved it speaks for
    /// with `proofs`, shown for the call of `room`. Asked before [`Rooms::members`].
    fn proven(&self, room: String, node: String, proofs: Vec<Value>) -> BoxFuture<'static, Result<BTreeSet<String>, String>>;

    /// Who may be in the call of `room` now: its members, and whoever else the app lets in. Empty
    /// when there is no such room here.
    fn members(&self, room: String) -> BoxFuture<'static, Result<BTreeSet<String>, String>>;

    /// How seats show each participant the app knows, by its key for them.
    fn names(&self) -> BoxFuture<'static, Result<BTreeMap<String, Shown>, String>>;

    /// The app's key for a participant as a client names them (as [`Shown::id`] shows it).
    fn key(&self, named: &str) -> String;

    /// Something happened in `call` of `room` that the app keeps or shows (see [`Event`]). Called
    /// on the call's hub: it does not wait.
    fn happened(&self, room: &str, call: &str, event: Event<'_>);
}

/// Where the call forwarder is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forwarder {
    /// A program of its own: its id, and the relay it is found through. It is used only while this
    /// computer's mesh uses that relay.
    Program { id: String, relay: String },
    /// A member of the mesh that hands calls on ([`Rooms::forward`]).
    Member(String),
}

/// A connection on which a member joined a call's forwarding: the call's name there
/// ([`crate::forward_room`]), and the control stream with what was read past its first line.
pub struct Joined {
    pub room: String,
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
    pub pending: Vec<u8>,
}

/// One participant the app knows in a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Present {
    pub who: String,
    /// The computer they are in it on.
    pub node: String,
    pub standing: Standing,
}

/// Where a participant stands in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// In it, with a seat or about to take one.
    In,
    /// In it, on a computer that cannot be reached now or with their seat away.
    Away,
    /// Known in the call but not in it (asked and said no).
    Out,
}

/// A participant as seats show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// What a client names them by, and names them back with.
    pub id: String,
    pub name: String,
}

/// What a client shares, as it says it: what everyone is told (`kind`, `app`, `title`, as the
/// client and the app name them), and the desktop capture id that stays on this computer
/// (`source`: `screen:<display>:<n>` or `window:<window>:<n>`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Share {
    pub kind: String,
    pub app: String,
    #[serde(default)]
    pub title: String,
    pub source: String,
}

/// What happened in a call on this computer, for the app to keep or show.
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    /// The call's hub runs here: someone is in the call on this computer.
    Opened,
    /// The call's hub ended: nobody is in the call on this computer any more.
    Closed,
    /// A seat of `who`, who was away here, opened: they are in the call again.
    Back { who: &'a str },
    /// The seat of `who`, in the call here, closed while others are in it: they are away until a
    /// seat of theirs opens again or they leave.
    Away { who: &'a str },
    /// The seat of `who` closed while nobody else is in the call anywhere: there is nobody to come
    /// back to, and they leave it.
    Alone { who: &'a str },
    /// The client of `who` here said its microphone, camera and share.
    State { who: &'a str, muted: bool, camera: bool, share: Option<&'a Share> },
    /// `who`, in the call here, is no longer a member of the room: they are out of it.
    Removed { who: &'a str },
    /// The live connection to `node` came up (`up`) or was lost: the participants there are in
    /// the call again, or away. This computer's own view.
    Reachable { node: &'a str, up: bool },
    /// The checked connection to `node` names who is in the call there now (`participants`; `before`
    /// is what it named until now; an empty name keeps a place). Each was proven a member with
    /// `node` speaking for them, so this computer's view of the call follows it.
    Named { node: &'a str, before: &'a [String], participants: &'a [String] },
    /// `node` answered that nobody is in the call there: whoever this computer still shows in it
    /// on `node` left it. This computer's own view.
    Absent { node: &'a str },
}
