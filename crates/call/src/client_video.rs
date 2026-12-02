use bytes::{BufMut, BytesMut};

use super::SeatOut;

/// One encoded video frame of a sender, for a client: `[kind][index][key][timestamp u64 LE][config
/// length u16 LE][config json]` and the frame, `kind` being `0x02` for a camera and `0x03` for a
/// shared screen.
pub(super) fn client_video(kind: u8, index: u8, key: bool, timestamp: u64, config: Option<&[u8]>, chunk: &[u8]) -> SeatOut {
    let config = config.filter(|config| config.len() <= usize::from(u16::MAX)).unwrap_or_default();
    let mut message = BytesMut::with_capacity(13 + config.len() + chunk.len());
    message.put_u8(kind);
    message.put_u8(index);
    message.put_u8(u8::from(key));
    message.put_u64_le(timestamp);
    message.put_u16_le(config.len() as u16);
    message.put_slice(config);
    message.put_slice(chunk);
    SeatOut::Binary(message.freeze())
}
