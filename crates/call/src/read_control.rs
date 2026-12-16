use std::sync::Arc;

use cortex_mesh::live::{Connection, RecvStream};
use tokio::sync::mpsc;

use super::{Calls, HubCommand, peer_line, read_line};

/// Reads one peer's control stream until it ends, and hands each line to the hub (`peer_line`). A
/// line that fails its check closes the connection.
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
        match peer_line(&calls, &room, &node, generation, line).await {
            Ok(Some(command)) => {
                if commands.send(command).await.is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(()) => {
                connection.close(5u32.into(), b"refused");
                return;
            }
        }
    }
}
