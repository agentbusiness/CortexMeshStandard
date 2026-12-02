use std::sync::{Arc, Mutex};

use bytes::{BufMut, BytesMut};
use iroh::endpoint::RecvStream;

use crate::forward_frame::forward_frame;
use cortex_call::{SCREEN, SIGNATURE_BYTES, VIDEO};

use crate::{Frame, LARGEST_FRAME, Room};

/// One group of pictures from the computer `node`: `[kind][place]`, then frames `[length
/// u32][layer][key][counter u64][sealed][signature]`, each handed on as it is, until the stream
/// ends or is reset for the next group.
pub(crate) async fn read_group(room: Arc<Mutex<Room>>, node: String, mut stream: RecvStream) {
    let mut header = [0u8; 2];
    if stream.read_exact(&mut header).await.is_err() {
        return;
    }
    let (kind, place) = (header[0], header[1]);
    if kind != VIDEO && kind != SCREEN {
        return;
    }
    loop {
        let mut head = [0u8; 14];
        if stream.read_exact(&mut head).await.is_err() {
            return;
        }
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if size > LARGEST_FRAME {
            return;
        }
        let mut record = BytesMut::with_capacity(14 + size + SIGNATURE_BYTES);
        record.put_slice(&head);
        record.resize(14 + size + SIGNATURE_BYTES, 0);
        if stream.read_exact(&mut record[14..]).await.is_err() {
            return;
        }
        let frame = Frame { key: head[5] != 0, layer: head[4], record: record.freeze() };
        forward_frame(&room, &node, kind, place, frame);
    }
}
