use cortex_mesh::live::Connection;
use tokio::sync::mpsc;

use super::HubCommand;

/// Reads one peer's voice datagrams until the connection ends, then tells the hub it ended.
pub(super) async fn read_datagrams(connection: Connection, node: String, generation: u64, commands: mpsc::Sender<HubCommand>) {
    loop {
        match connection.read_datagram().await {
            Ok(datagram) => {
                // A full hub drops voice rather than holding the connection back.
                match commands.try_send(HubCommand::PeerAudio { node: node.clone(), generation, datagram }) {
                    Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                    Err(mpsc::error::TrySendError::Closed(_)) => return,
                }
            }
            Err(_) => {
                let _ = commands.send(HubCommand::PeerDown { node, generation }).await;
                return;
            }
        }
    }
}
