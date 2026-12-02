use bytes::{BufMut, BytesMut};

use super::{AUDIO, SeatOut};

/// 20 ms of one sender's voice, for a client: `[0x01][index]` and the samples as they came.
pub(super) fn client_audio(index: u8, pcm: &[u8]) -> SeatOut {
    let mut message = BytesMut::with_capacity(2 + pcm.len());
    message.put_u8(AUDIO);
    message.put_u8(index);
    message.put_slice(pcm);
    SeatOut::Binary(message.freeze())
}
