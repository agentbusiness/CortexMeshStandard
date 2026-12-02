use std::sync::{Arc, Mutex};

use iroh::endpoint::Connection;

use crate::Room;
use crate::read_group::read_group;

/// Takes every video stream one computer opens, each one group of pictures, until its connection
/// ends.
pub(crate) async fn read_videos(room: Arc<Mutex<Room>>, node: String, connection: Connection) {
    while let Ok(stream) = connection.accept_uni().await {
        tokio::spawn(read_group(room.clone(), node.clone(), stream));
    }
}
