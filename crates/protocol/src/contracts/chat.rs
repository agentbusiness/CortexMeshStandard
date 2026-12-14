//! Chat with an agent another app hosts, and an agent writing to a person: the `chat.agent` and
//! `chat.person` services, the person a chat is with ([`PersonRef`]) and the pass that proves it
//! ([`PersonPass`]).
//!
//! - **An app that hosts an agent** shares [`AGENT_SERVICE`] (audience `apps`). Another app asks
//!   it with [`methods::MESSAGE_SEND`]: the answer streams as [`TurnItem`]s and ends with
//!   [`TurnItem::Done`] or [`TurnItem::Failed`]; a Cancel frame stops the turn. A turn is keyed by
//!   `(conversation, message)`: asking the same key again never starts a second turn, it follows
//!   the one that runs or replays the one that ended ([`methods::TURN_READ`]).
//! - **An app that shows a person's chats** shares [`PERSON_SERVICE`] (audience `apps`): an agent
//!   writes to the person with [`methods::PERSON_MESSAGE_SEND`] when no stream is open, say to
//!   deliver an answer whose stream broke or to tell them something later. `key` makes it
//!   idempotent.
//! - **Files** go by reference, never inline: an ask names them ([`FileOffer`] in `files`) and
//!   the agent's app pulls each from the asking app with [`methods::PERSON_FILE_READ`], streamed
//!   as [`FileChunk`]s of [`FILE_CHUNK_BYTES`] and resumed after the last chunk it holds. A host
//!   declares that it takes files ([`AgentInfo::files`]); one that does not is offered none.
//! - **The person** is their email ([`email_key`]). A call made for a person carries a
//!   [`PersonProof`] in `person_proof`: a pass signed with the person's own key for exactly this
//!   pair of computers, and that key. The serving mesh checks it (`cortex_mesh::person`) and stamps
//!   the result into `caller.person` and `caller.person_key`; the serving app decides whether it
//!   believes that key for that email (it pins the first it sees and follows a [`KeyChain`]; a
//!   key that changed without one waits for the serving app's person to accept it).
//! - **An agent's words in a room** are sealed by the node that answered ([`reply_bytes`]), so any
//!   member can check that a message is the agent's and not a member's.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The service an app that hosts an agent shares.
pub const AGENT_SERVICE: &str = "chat.agent";
/// The service an app that shows a person's chats shares.
pub const PERSON_SERVICE: &str = "chat.person";
pub const VERSION: u32 = 1;

pub mod methods {
    /// `{}` -> [`super::AgentList`]: the agents this computer hosts.
    pub const AGENT_LIST: &str = "chat.agent.list";
    /// [`super::Ask`] -> streamed [`super::TurnItem`]s, then the last one as the result.
    pub const MESSAGE_SEND: &str = "chat.agent.message.send";
    /// [`super::TurnReadParams`] -> [`super::TurnRead`]: a turn's items after an offset.
    pub const TURN_READ: &str = "chat.agent.turn.read";
    /// [`super::ConversationReadParams`] -> [`super::ConversationRead`]: a person's turns after a
    /// point, to fill in the thread an app shows.
    pub const CONVERSATION_READ: &str = "chat.agent.conversation.read";
    /// [`super::DraftSendParams`] -> [`super::DraftSent`]: file a draft the agent made, as the
    /// person who confirmed it.
    pub const DRAFT_SEND: &str = "chat.agent.draft.send";
    /// `{agent}` -> `{}`: someone is about to talk to the agent (typing to it, a call with it
    /// starting). Nothing is answered and no turn starts: the host gets ready, so the message
    /// that follows is answered without waiting on a connection to its model. Cheap and safe to
    /// send often; an agent that does not know it ignores the refusal.
    pub const READY: &str = "chat.agent.ready";
    /// [`super::PersonMessage`] -> [`super::PersonMessageSent`].
    pub const PERSON_MESSAGE_SEND: &str = "chat.person.message.send";
    /// [`super::FileReadParams`] -> streamed [`super::FileChunk`]s, then [`super::FileRead`]: a
    /// file an [`super::Ask`] offered, read by the agent's app from the app that asked.
    pub const PERSON_FILE_READ: &str = "chat.person.file.read";
}

/// The purpose a person signs a pass for.
pub const PASS_PURPOSE: &str = "person.pass";
/// How long a pass is good for.
pub const PASS_LIFETIME_MS: u64 = 10 * 60 * 1000;
/// How far two computers' clocks may differ when a pass is checked.
pub const PASS_CLOCK_TOLERANCE_MS: u64 = 2 * 60 * 1000;

/// A person as every app names them: the email ([`email_key`]) and a name for people.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct PersonRef {
    pub email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

impl PersonRef {
    /// The person, with the email as every app compares it.
    pub fn new(email: &str, name: &str) -> PersonRef {
        PersonRef { email: email_key(email), name: name.trim().to_owned() }
    }
}

/// An email as every app compares it: trimmed and lower-cased.
pub fn email_key(email: &str) -> String {
    email.trim().to_lowercase()
}

/// One person's pass from one computer to another: every field but the signature is signed
/// ([`pass_bytes`], under [`PASS_PURPOSE`], [`statement_bytes`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonPass {
    /// The person, by [`email_key`].
    pub email: String,
    /// The computer that asks, by its mesh node id.
    pub from: String,
    /// The computer asked, by its mesh node id.
    pub to: String,
    /// When it ends, Unix milliseconds.
    pub expires_ms: u64,
    /// The person's Ed25519 signature, hexadecimal.
    pub signature: String,
}

/// A pass with the public half of the key that signed it, and, when that key replaced an earlier
/// one, the succession from a key the asked computer may already know.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonProof {
    pub pass: PersonPass,
    /// The person's public key, hexadecimal (a mesh node id's form).
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<KeyChain>,
    /// The person's name, for people.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// A person's key succession: each link signed by the key before it ([`link_bytes`]), starting at
/// `first`, the last naming the key in use.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyChain {
    pub first: String,
    #[serde(default)]
    pub links: Vec<KeyLink>,
}

/// One step of a [`KeyChain`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyLink {
    /// The key that follows.
    pub person_key: String,
    pub stamp: String,
    /// The previous key's signature, hexadecimal.
    pub signature: String,
}

/// One length-prefixed field (eight bytes big-endian, then the bytes), so no two lists of fields
/// make the same bytes.
fn push_field(out: &mut Vec<u8>, field: &[u8]) {
    out.extend_from_slice(&(field.len() as u64).to_be_bytes());
    out.extend_from_slice(field);
}

/// What a person signs for a statement of one `purpose`.
pub fn statement_bytes(purpose: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, b"person statement v1");
    push_field(&mut out, purpose.as_bytes());
    push_field(&mut out, bytes);
    out
}

/// The bytes of a pass, before [`statement_bytes`].
pub fn pass_bytes(pass: &PersonPass) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, b"person pass v1");
    push_field(&mut out, pass.email.as_bytes());
    push_field(&mut out, pass.from.as_bytes());
    push_field(&mut out, pass.to.as_bytes());
    push_field(&mut out, &pass.expires_ms.to_be_bytes());
    out
}

/// What the key before signs for one step of a [`KeyChain`].
pub fn link_bytes(email: &str, previous_key: &str, next_key: &str, stamp: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, b"person key succession v1");
    push_field(&mut out, email_key(email).as_bytes());
    push_field(&mut out, previous_key.as_bytes());
    push_field(&mut out, next_key.as_bytes());
    push_field(&mut out, stamp.as_bytes());
    out
}

/// What the answering node signs for an agent's words in a room: the room, the message the words
/// answer or replace, and the text.
pub fn reply_bytes(room: &str, message: &str, text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, b"agent room reply v1");
    push_field(&mut out, room.as_bytes());
    push_field(&mut out, message.as_bytes());
    push_field(&mut out, text.as_bytes());
    out
}

/// The agents a computer hosts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentList {
    pub agents: Vec<AgentInfo>,
}

/// One agent a computer hosts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentInfo {
    /// Its id, the same on every computer that hosts it.
    pub agent: String,
    /// Its name for people.
    pub name: String,
    /// One line about it.
    #[serde(default)]
    pub description: String,
    /// The projects it knows here, and whether this computer holds each one's code.
    #[serde(default)]
    pub projects: Vec<AgentProject>,
    /// This computer is set up to stay on for others (a server).
    #[serde(default)]
    pub server: bool,
    /// The agent takes files with an ask ([`Ask::files`]). A host on an earlier version says
    /// nothing, which reads as false: it is offered no files.
    #[serde(default)]
    pub files: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentProject {
    /// `owner/name`.
    pub repo: String,
    #[serde(default)]
    pub checkout: bool,
}

/// What a person, or a room, asks an agent.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Ask {
    pub agent: String,
    /// `person:<email>` for a person's own chat, `room:<id>` for a room.
    pub conversation: String,
    /// The asking app's id for this message; with `conversation`, the turn's key.
    pub message: String,
    pub text: String,
    /// The person asking; checked against `caller.person`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PersonRef>,
    /// In a room: the room's id and name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomRef>,
    /// The lines before this one that the agent should read (a room's recent messages); empty for
    /// a person's own chat, whose history the agent keeps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<ContextLine>,
    /// The project the person is talking about, `owner/name`, when the asking app knows it;
    /// empty lets the agent choose from the conversation (`AgentInfo::projects`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo: String,
    /// `text` or `voice`: how the answer is shown; empty is `text`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// The node that held this turn before, when the asker moved it here because that node went
    /// away.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resume_of: String,
    /// What happened, when the turn answers a moment instead of words: [`MOMENT_CALL_STARTED`].
    /// Empty is a message, whose words are `text`; with a moment `text` is empty and the agent
    /// answers the moment itself (a greeting), never as something the person said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub moment: String,
    /// What the asking app knows about the person, as plain text written for a model: how they
    /// like to be answered and what they told it to remember. Empty when it knows nothing; never
    /// read for a room's other members.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The person's time zone, an IANA name (`Area/City`), so the agent knows their local date
    /// and time. Empty when the asking app does not know it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub time_zone: String,
    /// The files given with this message, by reference: the agent's app reads each from the
    /// asking app ([`methods::PERSON_FILE_READ`]). With files, `text` may be empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileOffer>,
}

/// A file given with a message, by reference: what it is called, what it is and how large.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileOffer {
    /// The asking app's id for the file, unique within the message.
    pub id: String,
    /// Its name for people, as the person sees it.
    pub name: String,
    /// Its media type; empty when not known.
    #[serde(default)]
    pub mime: String,
    /// Its size in bytes.
    #[serde(default)]
    pub size: u64,
}

/// How many bytes one [`FileChunk`] holds before encoding, the last of a file excepted: well
/// under a frame's size once in base64.
pub const FILE_CHUNK_BYTES: usize = 256 * 1024;

/// Reads a file an ask offered: the turn's key, the file's id, and the chunks already held.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileReadParams {
    pub conversation: String,
    pub message: String,
    /// [`FileOffer::id`].
    pub file: String,
    /// Chunks with a larger `seq` are sent: 0 reads from the start, the last `seq` held resumes a
    /// broken read.
    #[serde(default)]
    pub after_seq: u64,
}

/// One part of a file, in order; `seq` counts from 1 within the file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileChunk {
    pub seq: u64,
    /// The bytes, base64 (standard alphabet, padded).
    pub data: String,
}

/// The end of a file read: every chunk after `after_seq` was sent.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileRead {
    /// The last chunk's `seq`; 0 for an empty file.
    pub last_seq: u64,
    /// The whole file's size in bytes.
    pub size: u64,
}

/// [`Ask::moment`]: the person just joined a voice call with the agent (`mode` is `voice`).
pub const MOMENT_CALL_STARTED: &str = "call_started";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RoomRef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The people in the room: in a room the agent uses only what every one of them may see.
    #[serde(default)]
    pub members: Vec<PersonRef>,
}

/// One earlier line a room shows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextLine {
    pub id: String,
    /// Who wrote it; None for an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PersonRef>,
    /// The agent's id when an agent wrote it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    pub text: String,
    /// Unix milliseconds.
    pub at: u64,
    /// The files the line came with, by name; the agent reads only an ask's own
    /// ([`Ask::files`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileOffer>,
}

/// One item of a turn, in order; `seq` counts from 1 within the turn.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TurnItem {
    pub seq: u64,
    #[serde(flatten)]
    pub body: TurnBody,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnBody {
    /// The turn is held by `node` (this one, or the one that already held it: follow that one).
    Accepted { turn: String, node: String },
    /// What the agent is doing now, one line.
    Status { text: String },
    /// Words of the reply as they come.
    Delta { text: String },
    /// The quick reply, whole.
    Reply {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seal: Option<Seal>,
    },
    /// Something the agent proposes to file for the person.
    Draft { draft: Draft },
    /// The full answer after a look-up, whole.
    Answer {
        text: String,
        #[serde(default)]
        sources: Vec<Source>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seal: Option<Seal>,
    },
    /// The turn ended.
    Done {},
    /// The turn could not be answered: what went wrong, for people.
    Failed { error: String },
}

/// The answering node's signature over [`reply_bytes`] (rooms only).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Seal {
    pub node: String,
    /// Hexadecimal.
    pub signature: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub title: String,
    #[serde(default)]
    pub reference: String,
}

/// Something the agent proposes to file: a bug, an idea, a request or a question.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Draft {
    pub id: String,
    /// bug | idea | request | question
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// The project's repository, `owner/name`, when the agent knows it.
    #[serde(default)]
    pub repo: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TurnReadParams {
    pub conversation: String,
    pub message: String,
    /// Items with a larger `seq`.
    #[serde(default)]
    pub after: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TurnRead {
    pub items: Vec<TurnItem>,
    /// The turn ended: no item follows.
    pub ended: bool,
    /// The node that holds it while it runs.
    #[serde(default)]
    pub node: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ConversationReadParams {
    pub agent: String,
    pub conversation: String,
    /// Turns that started after this moment, Unix milliseconds.
    #[serde(default)]
    pub after: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ConversationRead {
    pub turns: Vec<TurnRecord>,
}

/// One turn as kept: what was asked and what the agent said.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TurnRecord {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PersonRef>,
    pub text: String,
    #[serde(default)]
    pub reply: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub drafts: Vec<Draft>,
    /// Unix milliseconds.
    pub at: u64,
    #[serde(default)]
    pub answered_at: u64,
    /// The node that answered.
    #[serde(default)]
    pub node: String,
    /// running | done | failed
    pub state: String,
    /// The files the person gave with the message, as they named them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileOffer>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DraftSendParams {
    pub agent: String,
    pub conversation: String,
    pub draft: String,
    /// The person's changes before filing, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<Draft>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DraftSent {
    /// The filed item's id.
    pub item: String,
    #[serde(default)]
    pub title: String,
}

/// An agent writes to a person.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersonMessage {
    pub agent: String,
    /// The person, by [`email_key`].
    pub to: String,
    /// `person:<email>` or `room:<id>`.
    pub conversation: String,
    pub text: String,
    /// What it is about (the items it names), as the agent's app keeps them.
    #[serde(default)]
    pub refs: Vec<Value>,
    /// The same key is delivered once.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersonMessageSent {
    /// Kept here and shown to the person (or already, for a repeated key).
    pub delivered: bool,
    /// Why not: this computer is not a home of that person, or they are unknown here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}
