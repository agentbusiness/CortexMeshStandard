use std::sync::Arc;

use iroh::endpoint::Connection;

use crate::Sending;
use crate::read_group::read_group;

/// Takes every video stream one computer opens, each one group of pictures, until its connection
/// ends.
pub(crate) async fn read_videos(sending: Arc<Sending>, connection: Connection) {
    while let Ok(stream) = connection.accept_uni().await {
        tokio::spawn(read_group(sending.clone(), stream));
    }
}
