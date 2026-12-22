//! Calls between the apps of a mesh: voice, video, shared screens and control of a shared screen,
//! carried between computers over the mesh's live connections (`docs/calls.md`).
//!
//! An app declares its rooms and who is in their calls ([`Rooms`]); this crate does the rest.
//! Each call someone is in on this computer has one hub ([`open_hub`], [`run_hub`]): an actor
//! that owns everything of the call's media on this computer and is the only thing that touches
//! it.
//!
//! - **Seats.** The client of each participant in the call here holds a seat ([`Calls::seat`]).
//!   It sends 20 ms of 48 kHz mono PCM and encoded video frames, and it gets the other
//!   participants' PCM and video.
//! - **Peers.** Each other computer someone is in the call on is a peer, reached over one live
//!   connection of the mesh (`cortex/live/2`). Of the two computers, the one whose key sorts lower
//!   dials ([`dial_peer`]) and the other accepts ([`Calls::serve_live`]); the other dials too a
//!   few seconds later when no connection came, since it may know of the call on the lower one's
//!   computer while that one never heard of it here. A computer the forwarder lists in the call is
//!   dialled too when neither heard of the other ([`connect_peers`]). Of two connections the lower one's dial
//!   stays. What a checked connection names is who is in the call there, also for the app's view
//!   of the call ([`Event::Named`]), and a dial answered "not in this call" takes that computer's
//!   participants out of it ([`peer_absent`]). Both check, before anything flows, that every
//!   participant the other names is a member of the room now and that the other computer is
//!   proven to speak for each of them ([`verify_peer`]). The check runs again on every change of
//!   the room's members.
//! - **Voice.** It is encoded here with Opus (libopus, 64 kbit/s, with a second of Deep
//!   Redundancy in every packet) and sent as one datagram per 20 ms. On arrival, lost packets are
//!   rebuilt from the next packet's redundancy ([`Voice`]), and the PCM goes to the seats.
//! - **Video.** It is passed on as the client encoded it: one unidirectional stream per group of
//!   pictures. A peer that cannot take everything is sent fewer temporal layers, and the client
//!   is asked for less when even the base layer does not get through. A shared screen is a second
//!   video of the same participant, passed on the same way.
//! - **Companions.** A client may send a second voice and picture beside its own, shown as a
//!   sender of its own that is that participant's ([`companion`]).
//! - **Control.** A participant may ask to use a sharer's pointer and keys; the sharer's computer
//!   keeps the grant and posts the input ([`control`]). Requests, answers and input travel on the
//!   control stream between computers.
//! - **The forwarder.** In a large call, or to a computer reached only through a relay, voice and
//!   video are not sent to each computer but once to the call forwarder (`docs/relay.md`), which
//!   hands them on ([`route_peers`]). They leave sealed under a key of this computer's own for
//!   the call and signed with another ([`seal_media`]); both are told to the other computers on
//!   the checked connections between them, never to the forwarder, so it can neither open nor
//!   make up anything ([`open_media`]). Two computers that cannot connect to each other at all
//!   have that control stream through it too, sealed between the two ([`carry`]).
//!
//! The hub ends when nobody is in the call on this computer any more.
//!
//! The wire names that tell one app's calls from another's are made from the app's declared
//! software id ([`cortex_mesh::Config::software`]): the forwarder's protocol
//! ([`forward_alpn`]), the name of a call on the forwarder ([`forward_room`]) and what forwarded
//! media is signed under.

mod control;
mod line;
mod rooms;
mod wire;

mod ask_client_key;
mod ask_every_key;
mod ask_key;
mod carry;
mod carry_answer;
mod carry_ended;
mod carry_keys;
mod carry_nonce;
mod carry_offer;
mod carry_offered;
mod carry_open;
mod carry_statement;
mod carry_unreachable;
mod client_audio;
mod client_video;
mod close_hub;
mod companion;
mod connect_forwarder;
mod connect_peers;
mod control_asked;
mod controller_heard;
mod dial_forwarder;
mod dial_peer;
mod drop_asked;
mod end_grant;
mod flush_inputs;
mod forward_audio;
mod forward_carried;
mod forward_down;
mod forward_keyframe;
mod forward_members;
mod forward_room;
mod forward_unopened;
mod forward_up;
mod forward_video;
mod forwarder_now;
mod media_header;
mod media_signed;
mod new_encoder;
mod new_link;
mod new_sealer;
mod open_hub;
mod open_media;
mod our_hello;
mod our_participants_changed;
mod pace;
mod pace_links;
mod peer_absent;
mod peer_audio;
mod peer_control;
mod peer_down;
mod peer_key;
mod peer_key_again;
mod peer_keyframe;
mod peer_large;
mod peer_line;
mod peer_of;
mod peer_participants;
mod peer_removed;
mod peer_unreachable;
mod peer_up;
mod peer_video;
mod post_grant;
mod reach_forwarder;
mod read_carried;
mod read_control;
mod read_datagrams;
mod read_forward_group;
mod read_forward_lines;
mod read_forward_videos;
mod read_forward_voice;
mod read_group;
mod read_line;
mod read_videos;
mod recheck;
mod reply_controller;
mod request_keyframes;
mod room_changed;
mod route_peers;
mod run_hub;
mod seal_carried;
mod seal_media;
mod seat;
mod seat_audio;
mod seat_companion;
mod seat_control;
mod seat_control_answer;
mod seat_control_end;
mod seat_gone;
mod seat_hello;
mod seat_input;
mod seat_joined;
mod seat_keyframe;
mod seat_large;
mod seat_released;
mod seat_signal;
mod seat_state;
mod seat_video;
mod send_key;
mod send_senders;
mod sender_index;
mod serve_live;
mod shown;
mod start_carry;
mod still_here;
mod take_carried;
mod take_seat;
mod tell_client;
mod tell_large;
mod tell_links;
mod tell_pace;
mod tell_signal;
mod verify_peer;
mod video_to_forwarder;
mod voice;
mod voice_to_forwarder;
mod watch_control;
mod watch_link;
mod watch_links;
mod with_proofs;
mod write_carried;
mod write_control;
mod write_forward_line;
mod write_forward_lines;
mod write_forward_video;
mod write_line;
mod write_video;

pub use forward_room::forward_room;
pub use line::{LineHandle, LineNext, LinePut, VIDEO_QUEUE, VideoLine, line_drop, line_put, line_take, new_line, write_fresh};
pub use pace::{PICTURES_LEAST, PICTURES_START, Pace, Paced, PathNow, path_now};
pub use rooms::{Event, Forwarder, Joined, Present, Rooms, Share, Shown, Standing};
pub use seat::Seat;
pub use wire::{AUDIO, ForwardLine, ForwardMember, KEY_ASK_FIRST, KEY_ASK_LONGEST, SCREEN, SIGNATURE_BYTES, VIDEO, forward_alpn};

use ask_client_key::ask_client_key;
use ask_every_key::ask_every_key;
use ask_key::ask_key;
use carry::{Carry, PeerWire, Reach, Way};
use carry_answer::carry_answer;
use carry_ended::carry_ended;
use carry_keys::carry_keys;
use carry_nonce::carry_nonce;
use carry_offer::carry_offer;
use carry_offered::carry_offered;
use carry_open::carry_open;
use carry_statement::carry_statement;
use carry_unreachable::carry_unreachable;
use client_audio::client_audio;
use client_video::client_video;
use close_hub::close_hub;
use companion::{CompanionPlace, Source, checked_companions, place_of, source_at};
use connect_forwarder::connect_forwarder;
use connect_peers::connect_peers;
use control_asked::control_asked;
use controller_heard::controller_heard;
use dial_forwarder::dial_forwarder;
use dial_peer::dial_peer;
use drop_asked::drop_asked;
use end_grant::end_grant;
use flush_inputs::flush_inputs;
use forward_audio::forward_audio;
use forward_carried::forward_carried;
use forward_down::forward_down;
use forward_keyframe::forward_keyframe;
use forward_members::forward_members;
use forward_unopened::forward_unopened;
use forward_up::forward_up;
use forward_video::forward_video;
use forwarder_now::forwarder_now;
use media_header::media_header;
use media_signed::media_signed;
use new_encoder::new_encoder;
use new_link::new_link;
use new_sealer::new_sealer;
use open_hub::open_hub;
use open_media::open_media;
use our_hello::our_hello;
use our_participants_changed::our_participants_changed;
use pace_links::pace_links;
use peer_absent::peer_absent;
use peer_audio::peer_audio;
use peer_control::peer_control;
use peer_down::peer_down;
use peer_key::peer_key;
use peer_key_again::peer_key_again;
use peer_keyframe::peer_keyframe;
use peer_large::peer_large;
use peer_line::peer_line;
use peer_of::peer_of;
use peer_participants::peer_participants;
use peer_removed::peer_removed;
use peer_unreachable::peer_unreachable;
use peer_up::peer_up;
use peer_video::peer_video;
use post_grant::post_grant;
use reach_forwarder::reach_forwarder;
use read_carried::read_carried;
use read_control::read_control;
use read_datagrams::read_datagrams;
use read_forward_group::read_forward_group;
use read_forward_lines::read_forward_lines;
use read_forward_videos::read_forward_videos;
use read_forward_voice::read_forward_voice;
use read_group::read_group;
use read_line::read_line;
use read_videos::read_videos;
use recheck::recheck;
use reply_controller::reply_controller;
use request_keyframes::request_keyframes;
use room_changed::room_changed;
use route_peers::route_peers;
use run_hub::run_hub;
use seal_carried::seal_carried;
use seal_media::seal_media;
use seat_audio::seat_audio;
use seat_companion::seat_companion;
use seat_control::seat_control;
use seat_control_answer::seat_control_answer;
use seat_control_end::seat_control_end;
use seat_gone::seat_gone;
use seat_hello::seat_hello;
use seat_input::seat_input;
use seat_joined::seat_joined;
use seat_keyframe::seat_keyframe;
use seat_large::seat_large;
use seat_released::seat_released;
use seat_signal::seat_signal;
use seat_state::seat_state;
use seat_video::seat_video;
use send_key::send_key;
use send_senders::send_senders;
use sender_index::sender_index;
use shown::shown;
use start_carry::start_carry;
use still_here::still_here;
use take_carried::take_carried;
use tell_client::tell_client;
use tell_large::tell_large;
use tell_links::tell_links;
use tell_pace::tell_pace;
use tell_signal::tell_signal;
use verify_peer::verify_peer;
use video_to_forwarder::video_to_forwarder;
use voice::Voice;
use voice_to_forwarder::voice_to_forwarder;
use watch_control::watch_control;
use watch_link::watch_link;
use watch_links::watch_links;
use with_proofs::with_proofs;
use write_carried::write_carried;
use write_control::write_control;
use write_forward_line::write_forward_line;
use write_forward_lines::write_forward_lines;
use write_forward_video::write_forward_video;
use write_line::write_line;
use write_video::write_video;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use aes_gcm::Aes256Gcm;
use bytes::Bytes;
use cortex_mesh::identity::{PublicKey, SecretKey};
use cortex_mesh::live::{Connection, RecvStream, SendStream};
use cortex_mesh::service::lock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

use control::{Area, InputEvent, Poster, Rect};

/// 20 ms of 48 kHz mono audio.
const FRAME_SAMPLES: usize = 960;
/// One frame of PCM as the client sends it: 16-bit little-endian samples.
const PCM_BYTES: usize = FRAME_SAMPLES * 2;
/// The voice's bit rate with its redundancy.
const OPUS_BITRATE: u32 = 64_000;
/// How far back each packet carries the voice, in 10 ms frames: one second.
const DRED_FRAMES: u8 = 100;
/// The loss the encoder spends redundancy for.
const EXPECTED_LOSS: u8 = 20;
/// The longest gap rebuilt from redundancy, in packets; a longer one starts the voice afresh.
const LONGEST_GAP: u16 = 50;
/// The most one client's pictures take, its camera and its shared screen together, in bits a second.
const PICTURES_MOST: u32 = 4_500_000;
/// The most voice that may wait on its way to one peer, in bytes of datagrams: about six packets,
/// a little over a tenth of a second. A packet that would wait behind more is not sent to that
/// peer at all (the next one that goes carries the last second again), so a slow path makes the
/// voice thinner, never late.
const VOICE_WAITING_MOST: usize = 1100;
/// How often a hub looks at the path to each peer.
const LINK_WATCH: std::time::Duration = std::time::Duration::from_millis(500);
/// How often it looks at what each path can take of the pictures (`pace_links`).
const PACE_WATCH: std::time::Duration = std::time::Duration::from_millis(100);
/// From this many other computers in a call on (three computers in it), everything goes through
/// the forwarder: each computer then sends once, however many are in the call. It was five: with
/// three or four other computers each sent its picture to every one of them, about 4.5 Mbit/s
/// up, and calls of four stuttered on ordinary connections.
const FORWARD_FROM: usize = 2;
/// How long the way to a computer must stay the forwarder's before it is switched to it; back to
/// the direct way is at once.
const ROUTE_SETTLE: std::time::Duration = std::time::Duration::from_secs(3);
/// How often, at most, what forwarded media could not be opened without is asked for again
/// (`forward_unopened`): often enough that a picture comes back within seconds, rarely enough that
/// a sender that never answers costs a line now and then.
const ASK_AGAIN_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// The most forwarded voice that may wait on its way to the forwarder, in bytes of datagrams:
/// about six packets, as `VOICE_WAITING_MOST` is for a peer (a forwarded packet is longer by its
/// seal and signature). The forwarder holds each computer to the same.
pub const FORWARD_VOICE_WAITING_MOST: usize = 1700;
/// What a hub has waiting before its commands push back.
const HUB_QUEUE: usize = 1024;
/// What one seat has waiting on its way to its client.
pub const SEAT_QUEUE: usize = 512;
/// The input of a participant in control, as JSON (`control::InputEvent`), from a client.
const INPUT: u8 = 0x04;
/// 20 ms of the voice of a client's companion, and one frame of its picture, from the client; laid
/// out as its own.
const COMPANION_AUDIO: u8 = 0x05;
const COMPANION_VIDEO: u8 = 0x06;
/// How often a computer whose screen someone controls looks at its own mouse and keys and at
/// where the shared area is now.
const CONTROL_WATCH: std::time::Duration = std::time::Duration::from_millis(100);

/// The calls of an app on this computer: the hubs of the calls someone is in here, and the app's
/// rooms they ask about. An app makes one ([`Calls::new`]) and keeps it.
pub struct Calls {
    rooms: Arc<dyn Rooms>,
    /// The hubs of the calls someone is in on this computer, by call.
    hubs: Mutex<HashMap<String, HubHandle>>,
    /// The number of the last seat taken.
    seats: AtomicU64,
}

impl Calls {
    /// The calls of the app whose rooms `rooms` answers for.
    pub fn new(rooms: Arc<dyn Rooms>) -> Arc<Calls> {
        Arc::new(Calls { rooms, hubs: Mutex::new(HashMap::new()), seats: AtomicU64::new(0) })
    }

    /// The hub of `call` in `room` runs on this computer from now on, if it did not already. The
    /// app opens it when someone here starts or joins the call.
    pub fn open(self: &Arc<Self>, room: &str, call: &str) {
        open_hub(self, room, call);
    }

    /// Whether someone is in a call on this computer now.
    pub fn on_here(&self) -> bool {
        !lock(&self.hubs).is_empty()
    }

    /// The client of `who`, who is in `call` of `room` on this computer, takes its seat: the
    /// call's hub is opened when it is not yet. Answers the seat, which the client's messages go
    /// to, and what is on its way to the client; that ends when `who` is no longer in the call
    /// here.
    ///
    /// # Errors
    ///
    /// When the call cannot be opened here (this computer is on no mesh), or it ended meanwhile.
    pub async fn seat(self: &Arc<Self>, room: &str, call: &str, who: &str) -> Result<(Seat, mpsc::Receiver<SeatOut>), String> {
        take_seat::take_seat(self, room, call, who).await
    }

    /// A live connection a member dialled (`cortex/live/2`, admitted by the mesh): the app's
    /// [`cortex_mesh::Host::serve_live`] hands it here.
    pub async fn serve_live(self: Arc<Self>, node: String, connection: Connection) {
        serve_live::serve_live(self, node, connection).await;
    }

    /// Something moved in the app's rooms: who is in a call of `room` (`None`: of every room), and
    /// with `members`, who is a member of it. Every hub of such a room reads the room again.
    pub async fn changed(&self, room: Option<&str>, members: bool) {
        let hubs: Vec<HubHandle> = lock(&self.hubs).values().filter(|hub| room.is_none_or(|room| hub.shared.room == room)).cloned().collect();
        for hub in hubs {
            let _ = hub.commands.send(HubCommand::RoomChanged { members }).await;
        }
    }
}

/// One message to a seat's client.
#[derive(Debug, Clone)]
pub enum SeatOut {
    Text(String),
    Binary(Bytes),
}

/// One line of the control stream between two computers in a call. Participants are named by
/// the app's key for them; the wire's fields for them are `people` and `email`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum ControlLine {
    /// Who the computer is in the call for, its statements that it speaks for them, and what it
    /// can decode. The first line both ways.
    Hello {
        room: String,
        call: String,
        #[serde(rename = "people")]
        participants: Vec<String>,
        #[serde(default)]
        proofs: Vec<Value>,
        #[serde(default)]
        decodes: Vec<String>,
        /// Which hub of that computer says it: a new one each time the call opens there. A
        /// connection from another hub of the same computer replaces the old one whatever its
        /// turn, as the old one belongs to a hub that is gone. Empty from a build before it.
        #[serde(default)]
        hub: String,
        /// The companions its clients send, each at a place whose name is empty. A build before
        /// them says none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        companions: Vec<CompanionPlace>,
    },
    /// The writing computer wants the reading one to hand a call's media on
    /// ([`ForwardLine::Join`], the first line of the forwarder's own wire): everything after it is
    /// the forwarder's.
    Join { room: String },
    /// Who it is in the call for now (an empty name keeps a place), its statements for them, and
    /// what it can decode. Checked like a hello: a computer speaks only for participants it has
    /// proved it speaks for.
    #[serde(rename = "people")]
    Participants {
        #[serde(rename = "people")]
        participants: Vec<String>,
        #[serde(default)]
        proofs: Vec<Value>,
        #[serde(default)]
        decodes: Vec<String>,
        /// As the hello's.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        companions: Vec<CompanionPlace>,
    },
    /// Send a keyframe of this participant's video, or of their shared screen, or of their
    /// companion.
    Keyframe {
        #[serde(rename = "email")]
        who: String,
        #[serde(default)]
        screen: bool,
        #[serde(default)]
        companion: bool,
    },
    /// `from` asks to control `to`'s shared screen, or hands control back.
    Control { from: String, to: String, action: ControlAction },
    /// Where `from`'s computer stands on `to`'s control of `from`'s screen.
    ControlState { from: String, to: String, state: ControlStateKind },
    /// One input of `from`, who controls `to`'s screen.
    Input { from: String, to: String, event: InputEvent },
    /// Something `from`'s client tells every client in the call.
    Signal { from: String, data: Value },
    /// The keys of this computer's forwarded media in this call, as hexadecimal: the one that
    /// opens it and the one its signatures are checked with. Told only here, on the checked
    /// connection between the two computers.
    Key { seal: String, sign: String },
    /// The writing computer could not open what the reading computer sent it through the
    /// forwarder: the reading computer tells its keys again (`Key`). A build before it skips the
    /// line.
    KeyAgain,
    /// Which of the reading computer's participants the writing computer shows large on any of
    /// its clients now. Their cameras go to it whole; the others' only in their base layer
    /// (`seat_video`). A computer that never says it is sent everything, as a build without this
    /// line expects.
    Large {
        #[serde(rename = "people")]
        participants: Vec<String>,
    },
}

/// What a participant asks about control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ControlAction {
    Request,
    Release,
}

/// Where a request for control stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ControlStateKind {
    Asking,
    Granted,
    Declined,
    Ended,
}

/// Control given to one participant over a screen shared here.
struct Grant {
    /// Who controls, by the app's key for them.
    controller: String,
    /// The computer they control from; `None` for a seat on this computer.
    node: Option<String>,
    area: Area,
    poster: Poster,
    /// This app's own windows, where input never lands; read again while control lasts.
    own: Vec<Rect>,
    /// The area the sharer's client was last told of.
    told: Option<Rect>,
    since: Instant,
}

/// One encoded video frame of a participant, on its way to one peer.
#[derive(Debug, Clone)]
struct VideoPacket {
    /// The participant's place in this computer's list.
    index: u8,
    key: bool,
    layer: u8,
    timestamp: u64,
    /// The decoder's configuration as JSON, on a key frame.
    config: Option<Bytes>,
    chunk: Bytes,
    /// A shared screen, not the camera.
    screen: bool,
}

/// One sealed video frame on its way to the forwarder: `[length u32][layer][key][counter
/// u64][sealed][signature]`.
#[derive(Debug, Clone)]
struct ForwardPacket {
    kind: u8,
    /// The participant's place in this computer's list.
    place: u8,
    key: bool,
    record: Bytes,
}

/// What a hub is told.
enum HubCommand {
    SeatJoined {
        id: u64,
        who: String,
        out: mpsc::Sender<SeatOut>,
    },
    SeatGone {
        id: u64,
        who: String,
    },
    SeatHello {
        who: String,
        decodes: Vec<String>,
    },
    SeatState {
        who: String,
        muted: bool,
        camera: bool,
        screen: Option<Share>,
    },
    /// The client of `who` begins or ends to send a companion.
    SeatCompanion {
        who: String,
        on: bool,
    },
    SeatAudio {
        source: Source,
        pcm: Bytes,
    },
    SeatVideo {
        source: Source,
        frame: Bytes,
        screen: bool,
    },
    SeatControl {
        who: String,
        to: String,
        action: ControlAction,
    },
    SeatControlAnswer {
        who: String,
        to: String,
        allow: bool,
    },
    SeatControlEnd {
        who: String,
    },
    SeatInput {
        who: String,
        event: Bytes,
    },
    SeatSignal {
        who: String,
        data: Value,
    },
    SeatKeyframe {
        who: String,
        index: usize,
        screen: bool,
    },
    /// The senders (by their seat index) the client of `who` shows large now.
    SeatLarge {
        who: String,
        indexes: Vec<usize>,
    },
    /// Which of its participants' cameras `node` shows large on any of its clients now.
    PeerLarge {
        node: String,
        generation: u64,
        participants: Vec<String>,
    },
    /// A checked computer, and what it is reached over.
    PeerUp {
        node: String,
        hub: String,
        participants: Vec<String>,
        companions: Vec<CompanionPlace>,
        decodes: Vec<String>,
        wire: PeerWire,
    },
    /// A dial of `node` found no way to it.
    PeerUnreachable {
        node: String,
    },
    /// A dial of `node` was answered that nobody is in the call there.
    PeerAbsent {
        node: String,
    },
    /// How `node` is reached now, asked by its dial before each try.
    Linked {
        node: String,
        answer: tokio::sync::oneshot::Sender<Reach>,
    },
    PeerDown {
        node: String,
        generation: u64,
    },
    PeerPeople {
        node: String,
        generation: u64,
        participants: Vec<String>,
        companions: Vec<CompanionPlace>,
        decodes: Vec<String>,
    },
    PeerKeyframe {
        node: String,
        source: Source,
        screen: bool,
    },
    PeerControl {
        node: String,
        generation: u64,
        line: ControlLine,
    },
    PeerAudio {
        node: String,
        generation: u64,
        datagram: Bytes,
    },
    PeerVideo {
        node: String,
        generation: u64,
        index: u8,
        key: bool,
        layer: u8,
        timestamp: u64,
        config: Option<Bytes>,
        chunk: Bytes,
        screen: bool,
    },
    DialDone {
        node: String,
    },
    PeerKey {
        node: String,
        generation: u64,
        seal: String,
        sign: String,
    },
    PeerKeyAgain {
        node: String,
        generation: u64,
    },
    /// The connection to the forwarder: the control stream both ways.
    ForwardUp {
        connection: Connection,
        control: SendStream,
        control_in: RecvStream,
    },
    ForwardDown {
        generation: u64,
    },
    ForwardMembers {
        generation: u64,
        members: Vec<ForwardMember>,
    },
    /// A line the forwarder carried from `node`.
    ForwardCarried {
        generation: u64,
        node: String,
        line: Value,
    },
    /// The carried session `id` with `node` ended, or did not open; `again`: it broke, and is
    /// opened again.
    CarryEnded {
        node: String,
        id: u64,
        again: bool,
    },
    ForwardAudio {
        generation: u64,
        datagram: Bytes,
    },
    ForwardVideo {
        generation: u64,
        slot: u16,
        kind: u8,
        place: u8,
        layer: u8,
        key: bool,
        counter: u64,
        sealed: Bytes,
        signature: Bytes,
    },
    ForwardDialDone,
    /// The forwarder could not hand on a group of this computer's participant at `place`.
    ForwardKeyframe {
        generation: u64,
        place: u8,
        screen: bool,
    },
    /// The app said its room moved: who is in the call, and with `members`, who is a member.
    RoomChanged {
        members: bool,
    },
}

/// What dialing and accepting read of a hub without asking it: its room, who it is in the call
/// for, what its clients can decode and whom the forwarder lists, as of the hub's last change.
struct HubShared {
    /// This hub, as its hello names it to the other computers.
    id: String,
    room: String,
    participants: Mutex<Vec<String>>,
    companions: Mutex<Vec<CompanionPlace>>,
    decodes: Mutex<Vec<String>>,
    /// The other computers the forwarder lists in the call now; empty while it is not connected.
    listed: Mutex<BTreeSet<String>>,
}

/// A hub as others reach it.
#[derive(Clone)]
struct HubHandle {
    commands: mpsc::Sender<HubCommand>,
    shared: Arc<HubShared>,
}

/// A seat in the call on this computer.
struct SeatState {
    /// Which seat: a participant who opens the call in a second client replaces the first.
    id: u64,
    out: mpsc::Sender<SeatOut>,
    decodes: Vec<String>,
    encoder: opusic_c::Encoder,
    /// The voice of the companion the client sends, while it sends one.
    companion: Option<opusic_c::Encoder>,
}

/// When a client was last asked for a key frame because a group broke on one path, and how long
/// until it may be asked again.
struct KeyAsk {
    at: Option<Instant>,
    wait: std::time::Duration,
}

/// One participant's video on its way to one peer.
struct VideoOut {
    line: LineHandle<VideoPacket>,
    key_ask: KeyAsk,
    /// The highest temporal layer sent; frames above it are left out.
    max_layer: u8,
    last_drop: Option<Instant>,
    /// A base-layer frame was left out: nothing after it can be decoded, so nothing more of this
    /// group is sent, and the stream goes on at the next key frame.
    broken: bool,
}

/// The path to one peer as the hub last saw it, and what is sent over it because of that
/// (`watch_links`).
struct Link {
    /// `lan`, `direct`, `relay`, or empty before the first look.
    path: String,
    rtt_ms: u32,
    /// Packets lost of those sent lately, in percent, smoothed.
    loss: u8,
    /// The connection's totals at the last look.
    sent_packets: u64,
    lost_packets: u64,
    /// The room for datagrams when none waits: what waits is this less the room now.
    datagram_room: usize,
    /// The pictures it is sent.
    pace: Pace,
    /// Since the last look: voice was not sent because voice was already waiting, and video found
    /// its queue full.
    voice_held: bool,
    video_blocked: bool,
    /// Over the whole connection, for the log.
    voice_sent: u64,
    voice_skipped: u64,
    voice_refused: u64,
    logged: Instant,
}

/// This computer's keys for the media it sends through the forwarder in one call.
struct Sealer {
    /// What the other computers open the media with.
    key: [u8; 32],
    cipher: Aes256Gcm,
    /// What every packet and frame is signed with.
    secret: SecretKey,
    /// The number of the next packet or frame; never used twice under one key.
    count: u64,
}

/// Another computer's keys for the media it sends through the forwarder.
struct PeerKey {
    cipher: Aes256Gcm,
    sign: PublicKey,
}

/// One participant's video on its way to the forwarder.
struct ForwardOut {
    line: LineHandle<ForwardPacket>,
    key_ask: KeyAsk,
    max_layer: u8,
    last_drop: Option<Instant>,
    broken: bool,
}

/// The connection to the call forwarder.
struct Forward {
    generation: u64,
    connection: Connection,
    lines: mpsc::Sender<ForwardLine>,
    /// The computer behind each number media arrives under.
    slots: HashMap<u16, String>,
    /// The computers connected to the forwarder for this call.
    members: BTreeSet<String>,
    /// The computers this computer's media is for, as the forwarder was last told.
    to: BTreeSet<String>,
    /// By this computer's participant.
    videos: HashMap<String, ForwardOut>,
    link: Link,
    /// When the forwarder was last asked who is in the call (`ForwardLine::MembersAgain`).
    members_asked: Option<Instant>,
}

/// Another computer in the call, over a live connection or carried by the forwarder.
struct PeerState {
    generation: u64,
    way: Way,
    /// Dialled by the computer whose key sorts lower: of two connections between the same two
    /// computers, this one stays (`peer_up`).
    preferred: bool,
    /// Which hub of that computer the connection is with (its hello's `hub`).
    hub: String,
    /// Its participants by their place in its list; an empty name keeps a place.
    participants: Vec<String>,
    /// The companions of its participants, by theirs.
    companions: Vec<CompanionPlace>,
    decodes: Vec<String>,
    control: mpsc::Sender<ControlLine>,
    /// Input of participants here in control of a screen there, held back in order while
    /// `control` was full.
    input_backlog: VecDeque<ControlLine>,
    /// By sender.
    voices: HashMap<Source, Voice>,
    /// By the sender's place: the last packet number heard.
    heard: HashMap<u8, u16>,
    /// By this computer's participant.
    videos: HashMap<String, VideoOut>,
    link: Link,
    /// Its keys for forwarded media, once it told them.
    key: Option<PeerKey>,
    /// When it was last asked to tell them again (`ControlLine::KeyAgain`).
    key_asked: Option<Instant>,
    /// This computer's voice and video reach it through the forwarder, not directly.
    forwarded: bool,
    /// Which way it should be reached, and since when that has been so.
    route_wanted: bool,
    route_since: Instant,
    /// Which of the participants here it said it shows large (`ControlLine::Large`); `None` until
    /// it says, and then it is sent every camera whole.
    large_wanted: Option<BTreeSet<String>>,
    /// What it was last told of its own participants shown large here.
    large_told: Option<BTreeSet<String>>,
}

/// Who a seat index stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SenderKey {
    Here(Source),
    There { node: String, source: Source },
}

/// Everything a hub owns.
struct HubState {
    calls: Arc<Calls>,
    room: String,
    call: String,
    me: String,
    shared: Arc<HubShared>,
    commands: mpsc::Sender<HubCommand>,
    /// What every forwarded packet's and frame's signature is over first (`media_signed`).
    signed: Vec<u8>,
    /// How seats show each participant, by the app's key for them.
    names: BTreeMap<String, Shown>,
    seats: BTreeMap<String, SeatState>,
    /// By sender: the number of their next voice packet. Kept across their seats, so a
    /// seat that opens again goes on counting where the last one stopped.
    numbers: HashMap<Source, u16>,
    /// This computer's participants in the call by their place; an empty name keeps a place.
    participants: Vec<String>,
    /// The companions the clients here send, by theirs.
    companions: Vec<CompanionPlace>,
    peers: BTreeMap<String, PeerState>,
    /// The seat index of each sender; a `None` keeps a place.
    senders: Vec<Option<SenderKey>>,
    dialing: BTreeSet<String>,
    /// The computers the forwarder lists that were connected or dialled since it lists them
    /// (`connect_peers`).
    taken_up: BTreeSet<String>,
    /// The computers a dial found no way to since a connection to them was last up
    /// (`carry_unreachable`).
    unreachable: BTreeSet<String>,
    /// The carried sessions opening or up, by computer.
    carries: BTreeMap<String, Carry>,
    next_generation: u64,
    /// What every client's pictures may take now, in bits a second (`pace_links`).
    pictures: u32,
    /// Looks at the paths since the clients were last told of them.
    links_told: u8,
    /// What each participant here shares, by its desktop capture id.
    shares: HashMap<String, String>,
    /// Control given over a screen shared here, by the sharer.
    grants: HashMap<String, Grant>,
    /// Who asked to control a screen shared here, by sharer, with the computer they asked from.
    asked: HashMap<String, BTreeMap<String, Option<String>>>,
    /// The screen each participant here controls, by controller: the sharer.
    controlling: HashMap<String, String>,
    sealer: Sealer,
    forward: Option<Forward>,
    forward_dialing: bool,
    /// The way to a computer changed at the last look: the clients are asked for key frames at
    /// this one, when the forwarder has heard who the media is for.
    route_changed: bool,
    /// By the seat's participant here: the participants of other computers that client shows
    /// large.
    large: BTreeMap<String, BTreeSet<(String, String)>>,
    /// The numbers on the forwarder whose media could not be opened here, and why: each is logged
    /// once in a call.
    unopened: HashSet<(u16, Unopened)>,
}

/// Why media that came through the forwarder could not be opened here (`forward_unopened`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Unopened {
    /// The forwarder's list of who is in the call names nobody under its number.
    UnknownSlot,
    /// The computer under its number has no connection with this one.
    NoPeer,
    /// That computer has not told its keys on its connection now.
    NoKey,
    /// Its keys did not open it, or its signature did not stand under them.
    NotOpened,
}

impl HubState {
    /// Tells the app something happened in this call.
    fn happened(&self, event: Event<'_>) {
        self.calls.rooms.happened(&self.room, &self.call, event);
    }

    /// Who is in this call now, as the app keeps it.
    fn present(&self) -> Vec<Present> {
        self.calls.rooms.present(&self.room, &self.call)
    }
}
