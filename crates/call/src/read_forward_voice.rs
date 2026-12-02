use cortex_mesh::live::Connection;
use tokio::sync::mpsc;

use super::HubCommand;

/// Reads the voice the forwarder hands on until the connection ends, then tells the hub it
/// ended.
pub(super) async fn read_forward_voice(connection: Connection, generation: u64, commands: mpsc::Sender<HubCommand>) {
    loop {
        match connection.read_datagram().await {
            Ok(datagram) => {
                // A full hub drops voice rather than holding the connection back.
                match commands.try_send(HubCommand::ForwardAudio { generation, datagram }) {
                    Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                    Err(mpsc::error::TrySendError::Closed(_)) => return,
                }
            }
            Err(_) => {
                let _ = commands.send(HubCommand::ForwardDown { generation }).await;
                return;
            }
        }
    }
}
