use bytes::Bytes;
use cortex_mesh::live::RecvStream;
use serde::Deserialize;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use super::HubCommand;

/// The largest video frame taken.
const LARGEST_FRAME: usize = 8 * 1024 * 1024;

#[derive(Deserialize)]
struct GroupHeader {
    index: u8,
    #[serde(default)]
    config: JsonValue,
    /// A shared screen, not the camera.
    #[serde(default)]
    screen: bool,
}

/// One group of pictures of one participant's camera or shared screen from a peer: `[header length u16
/// BE][json {index, config, screen}]`,
/// then frames `[length u32 BE][layer][key][timestamp u64 BE][frame]`, each handed to the hub,
/// until the stream ends or is reset for the next group.
pub(super) async fn read_group(mut stream: RecvStream, node: String, generation: u64, commands: mpsc::Sender<HubCommand>) {
    let mut length = [0u8; 2];
    if stream.read_exact(&mut length).await.is_err() {
        return;
    }
    let mut header = vec![0u8; usize::from(u16::from_be_bytes(length))];
    if stream.read_exact(&mut header).await.is_err() {
        return;
    }
    let Ok(header) = serde_json::from_slice::<GroupHeader>(&header) else { return };
    let config = (!header.config.is_null()).then(|| Bytes::from(header.config.to_string()));
    loop {
        let mut head = [0u8; 14];
        if stream.read_exact(&mut head).await.is_err() {
            return;
        }
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if size > LARGEST_FRAME {
            return;
        }
        let layer = head[4];
        let key = head[5] != 0;
        let timestamp = u64::from_be_bytes(head[6..14].try_into().unwrap_or_default());
        let mut chunk = vec![0u8; size];
        if stream.read_exact(&mut chunk).await.is_err() {
            return;
        }
        let command = HubCommand::PeerVideo {
            node: node.clone(),
            generation,
            index: header.index,
            key,
            layer,
            timestamp,
            config: if key { config.clone() } else { None },
            chunk: Bytes::from(chunk),
            screen: header.screen,
        };
        // A full hub drops the frame; the next group starts clean.
        if let Err(mpsc::error::TrySendError::Closed(_)) = commands.try_send(command) {
            return;
        }
    }
}
