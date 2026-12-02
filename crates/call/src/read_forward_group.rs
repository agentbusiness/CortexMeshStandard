use bytes::Bytes;
use cortex_mesh::live::RecvStream;
use tokio::sync::mpsc;

use super::{HubCommand, SIGNATURE_BYTES};

/// The largest sealed video frame taken.
const LARGEST_FRAME: usize = 8 * 1024 * 1024 + 1024;

/// One group of pictures the forwarder hands on: `[kind][sender u16 BE][place]`, then frames
/// `[length u32 BE][layer][key][counter u64 BE][sealed][signature]`, each handed to the hub
/// still sealed, until the stream ends or is reset for the next group.
pub(super) async fn read_forward_group(mut stream: RecvStream, generation: u64, commands: mpsc::Sender<HubCommand>) {
    let mut header = [0u8; 4];
    if stream.read_exact(&mut header).await.is_err() {
        return;
    }
    let kind = header[0];
    let slot = u16::from_be_bytes([header[1], header[2]]);
    let place = header[3];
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
        let counter = u64::from_be_bytes(head[6..14].try_into().unwrap_or_default());
        let mut sealed = vec![0u8; size];
        if stream.read_exact(&mut sealed).await.is_err() {
            return;
        }
        let mut signature = vec![0u8; SIGNATURE_BYTES];
        if stream.read_exact(&mut signature).await.is_err() {
            return;
        }
        let command = HubCommand::ForwardVideo { generation, slot, kind, place, layer, key, counter, sealed: Bytes::from(sealed), signature: Bytes::from(signature) };
        // A full hub drops the frame; the next group starts clean.
        if let Err(mpsc::error::TrySendError::Closed(_)) = commands.try_send(command) {
            return;
        }
    }
}
