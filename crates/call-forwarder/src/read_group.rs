use std::sync::Arc;

use bytes::{BufMut, BytesMut};
use iroh::endpoint::RecvStream;

use cortex_call::{SCREEN, SIGNATURE_BYTES, VIDEO};

use crate::forward_frame::forward_frame;
use crate::{Frame, LARGEST_FRAME, Sending};

/// One group of pictures from a computer: `[kind][place]`, then frames `[length
/// u32][layer][key][counter u64][sealed][signature]`, each handed on as it is, until the stream
/// ends or is reset for the next group.
pub(crate) async fn read_group(sending: Arc<Sending>, mut stream: RecvStream) {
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
        let whole = 14 + size + SIGNATURE_BYTES;
        let mut record = BytesMut::with_capacity(whole);
        record.put_slice(&head);
        while record.len() < whole {
            match stream.read_chunk(whole - record.len()).await {
                Ok(Some(chunk)) => record.put_slice(&chunk),
                _ => return,
            }
        }
        let frame = Frame { key: head[5] != 0, layer: head[4], record: record.freeze() };
        forward_frame(&sending, kind, place, frame);
    }
}
