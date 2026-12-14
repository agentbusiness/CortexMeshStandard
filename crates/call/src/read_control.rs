use std::sync::Arc;

use cortex_mesh::live::{Connection, RecvStream};
use tokio::sync::mpsc;

use super::{Calls, ControlLine, HubCommand, read_line, verify_peer};

/// Reads one peer's control stream until it ends, and hands each line to the hub.
///
/// A line that says who the computer is in the call for now is checked exactly as its hello was
/// (`verify_peer`): every participant it names is a member of the room now and the computer is
/// proven to speak for each, by the statements the line itself carries. A line that fails the
/// check closes the connection, as a failed hello does, so the participants a computer speaks for are
/// never more than it has proved. A line that names nobody claims nothing and passes.
#[allow(clippy::too_many_arguments)]
pub(super) async fn read_control(
    calls: Arc<Calls>,
    room: String,
    connection: Connection,
    mut recv: RecvStream,
    mut pending: Vec<u8>,
    node: String,
    generation: u64,
    commands: mpsc::Sender<HubCommand>,
) {
    while let Ok(Some(line)) = read_line(&mut recv, &mut pending).await {
        let command = match line {
            ControlLine::Participants { participants, proofs, decodes } => {
                let names_someone = participants.iter().any(|who| !who.is_empty());
                if names_someone && !verify_peer(&calls, &node, &room, &participants, &proofs).await {
                    connection.close(5u32.into(), b"refused");
                    return;
                }
                HubCommand::PeerPeople { node: node.clone(), generation, participants, decodes }
            }
            ControlLine::Keyframe { who, screen } => HubCommand::PeerKeyframe { node: node.clone(), who, screen },
            ControlLine::Key { seal, sign } => HubCommand::PeerKey { node: node.clone(), generation, seal, sign },
            ControlLine::KeyAgain => HubCommand::PeerKeyAgain { node: node.clone(), generation },
            ControlLine::Large { participants } => HubCommand::PeerLarge { node: node.clone(), generation, participants },
            ControlLine::Hello { .. } => continue,
            line @ (ControlLine::Control { .. } | ControlLine::ControlState { .. } | ControlLine::Input { .. } | ControlLine::Signal { .. }) => {
                HubCommand::PeerControl { node: node.clone(), generation, line }
            }
        };
        if commands.send(command).await.is_err() {
            return;
        }
    }
}
