use bytes::{BufMut, BytesMut};

use super::{AUDIO, HubState, LONGEST_GAP, SeatOut, SenderKey, Voice, sender_index};

/// One voice datagram from `node`, `[0x01][place][number u16 BE][packet]`: decoded, with any gap
/// before it rebuilt from its redundancy, and handed to every client here in order. A packet older
/// than the last one heard of that participant is passed by; a gap too long to rebuild starts afresh.
pub(super) fn peer_audio(state: &mut HubState, node: &str, generation: u64, datagram: &[u8]) {
    if datagram.len() < 5 || datagram[0] != AUDIO {
        return;
    }
    let place = datagram[1];
    let number = u16::from_be_bytes([datagram[2], datagram[3]]);
    let packet = &datagram[4..];
    let Some(peer) = state.peers.get_mut(node).filter(|peer| peer.generation == generation) else { return };
    let Some(who) = peer.participants.get(usize::from(place)).filter(|who| !who.is_empty()).cloned() else { return };
    let gap = peer.heard.get(&place).map(|last| number.wrapping_sub(*last));
    if gap.is_some_and(|gap| gap == 0 || gap > u16::MAX / 2) {
        return;
    }
    peer.heard.insert(place, number);
    let voice = match peer.voices.entry(who.clone()) {
        std::collections::hash_map::Entry::Occupied(voice) => voice.into_mut(),
        std::collections::hash_map::Entry::Vacant(slot) => match Voice::new() {
            Some(voice) => slot.insert(voice),
            None => return,
        },
    };
    let mut frames = match gap {
        Some(gap) if gap > 1 && gap <= LONGEST_GAP => voice.recover(usize::from(gap - 1), packet),
        _ => Vec::new(),
    };
    if let Some(frame) = voice.decode(packet) {
        frames.push(frame);
    }
    let Some(index) = sender_index(state, SenderKey::There { node: node.to_string(), who }) else { return };
    for frame in frames {
        let mut message = BytesMut::with_capacity(2 + frame.len() * 2);
        message.put_u8(AUDIO);
        message.put_u8(index);
        for sample in &frame {
            message.put_i16_le(*sample);
        }
        let message = SeatOut::Binary(message.freeze());
        for seat in state.seats.values() {
            let _ = seat.out.try_send(message.clone());
        }
    }
}
