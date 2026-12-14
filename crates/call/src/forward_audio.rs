use bytes::{BufMut, BytesMut};

use super::{AUDIO, HubState, SIGNATURE_BYTES, Unopened, forward_unopened, open_media, peer_audio};

/// One voice datagram from the forwarder, `[0x01][sender u16 BE][place][counter u64
/// BE][sealed][signature]`: opened and checked with the keys of the computer behind that number,
/// then heard exactly as a datagram from that computer itself. Anything that does not open
/// under that computer's keys is passed by.
pub(super) fn forward_audio(state: &mut HubState, generation: u64, datagram: &[u8]) {
    if datagram.len() < 12 + SIGNATURE_BYTES || datagram[0] != AUDIO {
        return;
    }
    let Some(forward) = state.forward.as_ref().filter(|forward| forward.generation == generation) else { return };
    let slot = u16::from_be_bytes([datagram[1], datagram[2]]);
    let place = datagram[3];
    let counter = u64::from_be_bytes(datagram[4..12].try_into().unwrap_or_default());
    let (sealed, signature) = datagram[12..].split_at(datagram.len() - 12 - SIGNATURE_BYTES);
    let Some(node) = forward.slots.get(&slot).cloned() else {
        forward_unopened(state, slot, None, Unopened::UnknownSlot);
        return;
    };
    let Some(peer) = state.peers.get(&node) else {
        forward_unopened(state, slot, Some(&node), Unopened::NoPeer);
        return;
    };
    let Some(key) = peer.key.as_ref() else {
        forward_unopened(state, slot, Some(&node), Unopened::NoKey);
        return;
    };
    let Some(plain) = open_media(key, &state.signed, AUDIO, place, 0, false, counter, sealed, signature) else {
        forward_unopened(state, slot, Some(&node), Unopened::NotOpened);
        return;
    };
    let peer_generation = peer.generation;
    let mut direct = BytesMut::with_capacity(2 + plain.len());
    direct.put_u8(AUDIO);
    direct.put_u8(place);
    direct.put_slice(&plain);
    peer_audio(state, &node, peer_generation, &direct);
}
