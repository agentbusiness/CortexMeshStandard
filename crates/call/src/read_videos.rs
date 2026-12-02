use cortex_mesh::live::Connection;
use tokio::sync::mpsc;

use super::{HubCommand, read_group};

/// Takes every video stream one peer opens, each one participant's group of pictures, until the
/// connection ends.
pub(super) async fn read_videos(connection: Connection, node: String, generation: u64, commands: mpsc::Sender<HubCommand>) {
    while let Ok(stream) = connection.accept_uni().await {
        tokio::spawn(read_group(stream, node.clone(), generation, commands.clone()));
    }
}
