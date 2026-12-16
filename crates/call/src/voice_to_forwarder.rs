use bytes::{BufMut, BytesMut};

use super::{AUDIO, FORWARD_VOICE_WAITING_MOST, HubState, seal_media};

/// One packet of a participant's voice for the computers reached through the forwarder: sealed and
/// signed, as one datagram `[0x01][place][counter u64 BE][sealed][signature]`, where what is
/// sealed is `[number u16 BE][packet]`. When voice is already waiting on the way to the
/// forwarder the packet is left out: the next one that goes carries it again in its redundancy.
pub(super) fn voice_to_forwarder(state: &mut HubState, place: u8, number: u16, packet: &[u8]) {
    let Some(forward) = state.forward.as_mut().filter(|forward| !forward.to.is_empty()) else { return };
    let waiting = forward.link.datagram_room.saturating_sub(forward.connection.datagram_send_buffer_space());
    if waiting > FORWARD_VOICE_WAITING_MOST {
        forward.link.voice_held = true;
        forward.link.voice_skipped += 1;
        return;
    }
    let mut plain = Vec::with_capacity(2 + packet.len());
    plain.extend_from_slice(&number.to_be_bytes());
    plain.extend_from_slice(packet);
    let Some((counter, sealed, signature)) = seal_media(&mut state.sealer, &state.signed, AUDIO, place, 0, false, &plain) else { return };
    let mut datagram = BytesMut::with_capacity(10 + sealed.len() + signature.len());
    datagram.put_u8(AUDIO);
    datagram.put_u8(place);
    datagram.put_u64(counter);
    datagram.put_slice(&sealed);
    datagram.put_slice(&signature);
    match forward.connection.send_datagram(datagram.freeze()) {
        Ok(()) => forward.link.voice_sent += 1,
        Err(_) => forward.link.voice_refused += 1,
    }
}
