use cortex_mesh::live::RecvStream;
use tokio::sync::mpsc;

use super::{ForwardLine, HubCommand, SCREEN};

/// The longest line of the forwarder: who is in a large call.
const LONGEST_LINE: usize = 256 * 1024;

/// Reads the forwarder's control stream until it ends: each time it says who is in the room, or
/// that it could not hand on a group of the pictures of someone here, or hands on a line of another
/// computer (`ForwardLine::Carry`), the hub is told. A line that
/// is not one of the known kinds is skipped.
pub(super) async fn read_forward_lines(mut recv: RecvStream, generation: u64, commands: mpsc::Sender<HubCommand>) {
    let mut pending: Vec<u8> = Vec::new();
    loop {
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let command = match serde_json::from_slice::<ForwardLine>(&line[..end]) {
                Ok(ForwardLine::Members { members }) => HubCommand::ForwardMembers { generation, members },
                Ok(ForwardLine::Keyframe { place, kind }) => HubCommand::ForwardKeyframe { generation, place, screen: kind == SCREEN },
                Ok(ForwardLine::Carry { node, line }) => HubCommand::ForwardCarried { generation, node, line },
                _ => continue,
            };
            if commands.send(command).await.is_err() {
                return;
            }
        }
        if pending.len() > LONGEST_LINE {
            return;
        }
        match recv.read_chunk(64 * 1024).await {
            Ok(Some(chunk)) => pending.extend_from_slice(&chunk),
            _ => return,
        }
    }
}
