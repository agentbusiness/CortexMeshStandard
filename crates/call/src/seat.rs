use bytes::Bytes;
use serde::Deserialize;
use tokio::sync::mpsc;

use super::{AUDIO, ControlAction, HubCommand, INPUT, SCREEN, Share, VIDEO};

/// One client's place in a call on this computer ([`crate::Calls::seat`]), held for as long as
/// the client is connected. What the client sends goes to the call's hub; when the seat is
/// dropped the client is gone, and the participant is away until a seat of theirs opens again.
pub struct Seat {
    pub(super) id: u64,
    pub(super) who: String,
    pub(super) commands: mpsc::Sender<HubCommand>,
}

/// The text a client sends.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum ClientText {
    Hello {
        #[serde(default)]
        decodes: Vec<String>,
    },
    State {
        muted: bool,
        camera: bool,
        #[serde(default)]
        screen: Option<Share>,
    },
    Control {
        to: String,
        action: ControlAction,
    },
    ControlAnswer {
        to: String,
        allow: bool,
    },
    ControlEnd,
    /// Something the client tells every other client in the call (`seat_signal`).
    Signal {
        data: serde_json::Value,
    },
    /// The client could not decode a sender's picture and asks for a key frame of it
    /// (`seat_keyframe`).
    Keyframe {
        index: usize,
        #[serde(default)]
        screen: bool,
    },
    /// The senders whose camera the client shows large now (`seat_large`).
    Large {
        #[serde(default)]
        indexes: Vec<usize>,
    },
}

/// The longest text message a client may send; a longer one is passed by.
const TEXT_LIMIT: usize = 16 * 1024;

impl Seat {
    /// A binary message of the client: `0x01` and 20 ms of PCM, `0x02` and a camera frame, `0x03` and
    /// a frame of a shared screen, `0x04` and one input of a participant in control (JSON). Media that
    /// does not fit in the hub's queue is dropped rather than held.
    pub fn binary(&self, message: Bytes) {
        let Some(kind) = message.first().copied() else { return };
        let body = message.slice(1..);
        let command = match kind {
            AUDIO => HubCommand::SeatAudio { who: self.who.clone(), pcm: body },
            VIDEO => HubCommand::SeatVideo { who: self.who.clone(), frame: body, screen: false },
            SCREEN => HubCommand::SeatVideo { who: self.who.clone(), frame: body, screen: true },
            INPUT => HubCommand::SeatInput { who: self.who.clone(), event: body },
            _ => return,
        };
        let _ = self.commands.try_send(command);
    }

    /// A text message of the client: what it can decode; its microphone, camera and share; or a word
    /// about control (asking, answering, taking back); or a signal for the other clients in
    /// the call. Anything else is passed by.
    pub fn text(&self, text: &str) {
        if text.len() > TEXT_LIMIT {
            return;
        }
        let command = match serde_json::from_str::<ClientText>(text) {
            Ok(ClientText::Hello { decodes }) => HubCommand::SeatHello { who: self.who.clone(), decodes },
            Ok(ClientText::State { muted, camera, screen }) => HubCommand::SeatState { who: self.who.clone(), muted, camera, screen },
            Ok(ClientText::Control { to, action }) => HubCommand::SeatControl { who: self.who.clone(), to, action },
            Ok(ClientText::ControlAnswer { to, allow }) => HubCommand::SeatControlAnswer { who: self.who.clone(), to, allow },
            Ok(ClientText::ControlEnd) => HubCommand::SeatControlEnd { who: self.who.clone() },
            Ok(ClientText::Signal { data }) => HubCommand::SeatSignal { who: self.who.clone(), data },
            Ok(ClientText::Keyframe { index, screen }) => HubCommand::SeatKeyframe { who: self.who.clone(), index, screen },
            Ok(ClientText::Large { indexes }) => HubCommand::SeatLarge { who: self.who.clone(), indexes },
            Err(_) => return,
        };
        let _ = self.commands.try_send(command);
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let commands = self.commands.clone();
        let command = HubCommand::SeatGone { id: self.id, who: std::mem::take(&mut self.who) };
        if let Err(mpsc::error::TrySendError::Full(command)) = commands.try_send(command) {
            tokio::spawn(async move {
                let _ = commands.send(command).await;
            });
        }
    }
}
