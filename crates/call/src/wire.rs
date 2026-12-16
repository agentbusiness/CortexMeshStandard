//! What a call puts on the wire beside its control lines: the kinds of media, the forwarder's
//! protocol and its lines (`docs/calls.md`, *The wire*). The forwarder (`cortex-call-forwarder`)
//! takes them from here.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The kinds of media: the first byte of a client's binary message, of a voice datagram and of a
/// forwarded group of pictures.
pub const AUDIO: u8 = 0x01;
pub const VIDEO: u8 = 0x02;
/// A shared screen, laid out as the camera's video.
pub const SCREEN: u8 = 0x03;
/// The signature that ends every forwarded packet and frame.
pub const SIGNATURE_BYTES: usize = 64;
/// How soon a sender is asked again for a key frame after a group of its pictures broke on one
/// path: at first, and at the longest, the wait doubling while groups keep breaking, so a path
/// too slow for a key frame still gets one through.
pub const KEY_ASK_FIRST: Duration = Duration::from_secs(1);
pub const KEY_ASK_LONGEST: Duration = Duration::from_secs(8);

/// The protocol of a computer's connection to the call forwarder for the calls of the app whose
/// software id is `software` (`cortex_mesh::Config::software`): `<software>/forward/1`.
pub fn forward_alpn(software: &str) -> Vec<u8> {
    format!("{software}/forward/1").into_bytes()
}

/// One line of the control stream between a computer and the call forwarder, as a line of JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ForwardLine {
    /// The first line: the call this computer joins, by its name on the forwarder
    /// ([`crate::forward_room`]).
    Join { room: String },
    /// The computers this computer's media is for from now on.
    To { nodes: Vec<String> },
    /// Who is in the call, and the number each one's media arrives under.
    Members { members: Vec<ForwardMember> },
    /// A computer stopped getting a group of the pictures of this computer's participant at
    /// `place` (camera or shared screen, by `kind`): their client is asked for a key frame.
    Keyframe { place: u8, kind: u8 },
    /// A computer could not tell whose media arrived under a number: the forwarder tells it alone
    /// who is in the call again (`Members`). A forwarder before it skips the line.
    MembersAgain,
    /// One line of the session of two computers that cannot connect to each other
    /// (`docs/calls.md`, *The carried way*). To the forwarder, `node` is the computer it is for;
    /// from it, the computer it is from, as its connection was authenticated. What it says is
    /// between the two: the forwarder does not read it. A forwarder before it skips the line.
    Carry { node: String, line: serde_json::Value },
}

/// One computer connected to the forwarder for a call, and the number its media arrives under.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardMember {
    pub node: String,
    pub slot: u16,
}
