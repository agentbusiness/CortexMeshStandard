use cortex_mesh::live::Connection;
use tokio::sync::mpsc;

use super::{HubCommand, read_forward_group};

/// Takes every video stream the forwarder opens, each one sender's group of pictures, until the
/// connection ends.
pub(super) async fn read_forward_videos(connection: Connection, generation: u64, commands: mpsc::Sender<HubCommand>) {
    while let Ok(stream) = connection.accept_uni().await {
        tokio::spawn(read_forward_group(stream, generation, commands.clone()));
    }
}
