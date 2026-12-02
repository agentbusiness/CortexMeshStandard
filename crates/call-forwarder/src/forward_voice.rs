use std::sync::Mutex;

use bytes::{BufMut, BytesMut};

use cortex_call::{AUDIO, FORWARD_VOICE_WAITING_MOST, SIGNATURE_BYTES};

use crate::Room;

/// One voice packet of the computer `node`, `[0x01][place][counter u64][sealed][signature]`: to
/// every computer it named that is in the room, as `[0x01][sender u16][place][counter
/// u64][sealed][signature]`. A computer whose path already has voice waiting is not sent it.
pub(crate) fn forward_voice(room: &Mutex<Room>, node: &str, datagram: &[u8]) {
    if datagram.len() < 10 + SIGNATURE_BYTES || datagram[0] != AUDIO {
        return;
    }
    let held = room.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(sender) = held.members.get(node) else { return };
    let mut out = BytesMut::with_capacity(datagram.len() + 2);
    out.put_u8(AUDIO);
    out.put_u16(sender.slot);
    out.put_slice(&datagram[1..]);
    let out = out.freeze();
    for other in &sender.to {
        let Some(listener) = held.members.get(other) else { continue };
        let waiting = listener.datagram_room.saturating_sub(listener.connection.datagram_send_buffer_space());
        if waiting > FORWARD_VOICE_WAITING_MOST {
            continue;
        }
        let _ = listener.connection.send_datagram(out.clone());
    }
}
