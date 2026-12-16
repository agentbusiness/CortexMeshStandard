use std::sync::atomic::Ordering;

use bytes::{BufMut, BytesMut};

use cortex_call::{AUDIO, FORWARD_VOICE_WAITING_MOST, SIGNATURE_BYTES};

use crate::{Sending, lock};

/// One voice packet of a computer, `[0x01][place][counter u64][sealed][signature]`: to every
/// computer it named that is in the room, as `[0x01][sender u16][place][counter
/// u64][sealed][signature]`, one copy shared by all. A computer whose path already has voice
/// waiting is not sent it.
pub(crate) fn forward_voice(sending: &Sending, datagram: &[u8]) {
    if datagram.len() < 10 + SIGNATURE_BYTES || datagram[0] != AUDIO {
        return;
    }
    let listeners = lock(&sending.paths).listeners.clone();
    if listeners.is_empty() {
        return;
    }
    let mut out = BytesMut::with_capacity(datagram.len() + 2);
    out.put_u8(AUDIO);
    out.put_u16(sending.slot);
    out.put_slice(&datagram[1..]);
    let out = out.freeze();
    for listener in listeners.iter() {
        let waiting = listener.datagram_room.saturating_sub(listener.connection.datagram_send_buffer_space());
        if waiting <= FORWARD_VOICE_WAITING_MOST {
            let _ = listener.connection.send_datagram(out.clone());
        } else {
            listener.down.behind.store(true, Ordering::Relaxed);
        }
    }
}
