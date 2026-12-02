use std::sync::Arc;

use iroh::endpoint::Connection;

use crate::Sending;
use crate::forward_voice::forward_voice;

/// Reads one computer's voice datagrams until its connection ends, and hands each on.
pub(crate) async fn read_voice(sending: Arc<Sending>, connection: Connection) {
    while let Ok(datagram) = connection.read_datagram().await {
        forward_voice(&sending, &datagram);
    }
}
