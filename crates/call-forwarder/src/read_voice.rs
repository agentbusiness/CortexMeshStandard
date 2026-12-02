use std::sync::{Arc, Mutex};

use iroh::endpoint::Connection;

use crate::Room;
use crate::forward_voice::forward_voice;

/// Reads one computer's voice datagrams until its connection ends, and hands each on.
pub(crate) async fn read_voice(room: Arc<Mutex<Room>>, node: String, connection: Connection) {
    while let Ok(datagram) = connection.read_datagram().await {
        forward_voice(&room, &node, &datagram);
    }
}
