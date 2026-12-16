use bytes::{BufMut, BytesMut};

use super::{AUDIO, FRAME_SAMPLES, HubState, PCM_BYTES, SenderKey, VOICE_WAITING_MOST, client_audio, sender_index, voice_to_forwarder};

/// 20 ms of a client's voice: to the other clients here as it is, and to every other computer in the
/// call as one Opus datagram `[0x01][place][number u16 BE][packet]`. A computer whose path
/// already has voice waiting is not sent this packet: voice is never queued behind itself. The
/// computers reached through the forwarder get it from there, sealed (`voice_to_forwarder`).
pub(super) fn seat_audio(state: &mut HubState, who: &str, pcm: &[u8]) {
    if pcm.len() != PCM_BYTES || !state.seats.contains_key(who) {
        return;
    }
    if let Some(index) = sender_index(state, SenderKey::Here(who.to_string())) {
        let message = client_audio(index, pcm);
        for (other, seat) in &state.seats {
            if other != who {
                let _ = seat.out.try_send(message.clone());
            }
        }
    }
    if state.peers.is_empty() {
        return;
    }
    let Some(place) = state.participants.iter().position(|participant| participant == who).and_then(|place| u8::try_from(place).ok()) else { return };
    let Some(seat) = state.seats.get_mut(who) else { return };
    let mut samples = [0u16; FRAME_SAMPLES];
    for (sample, pair) in samples.iter_mut().zip(pcm.chunks_exact(2)) {
        *sample = u16::from_le_bytes([pair[0], pair[1]]);
    }
    let mut packet = [0u8; 1500];
    let written = match seat.encoder.encode_to_slice(&samples[..], &mut packet) {
        Ok(written) => written,
        Err(error) => {
            tracing::debug!(?error, "a frame of voice could not be encoded");
            return;
        }
    };
    let number = match state.numbers.get_mut(who) {
        Some(next) => {
            let number = *next;
            *next = next.wrapping_add(1);
            number
        }
        None => {
            state.numbers.insert(who.to_string(), 1);
            0
        }
    };
    let mut datagram = BytesMut::with_capacity(4 + written);
    datagram.put_u8(AUDIO);
    datagram.put_u8(place);
    datagram.put_u16(number);
    datagram.put_slice(&packet[..written]);
    let datagram = datagram.freeze();
    for peer in state.peers.values_mut().filter(|peer| !peer.forwarded) {
        // One the forwarder carries has no path of its own: it is reached once its keys came.
        let Some(connection) = peer.way.direct() else { continue };
        // Voice already waiting for this path: this packet would only be late. It is left out,
        // and the next one that goes carries it again in its redundancy.
        let waiting = peer.link.datagram_room.saturating_sub(connection.datagram_send_buffer_space());
        if waiting > VOICE_WAITING_MOST {
            peer.link.voice_held = true;
            peer.link.voice_skipped += 1;
            continue;
        }
        match connection.send_datagram(datagram.clone()) {
            Ok(()) => peer.link.voice_sent += 1,
            Err(_) => peer.link.voice_refused += 1,
        }
    }
    voice_to_forwarder(state, place, number, &packet[..written]);
}
