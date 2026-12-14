use bytes::Bytes;

use super::{HubState, SCREEN, Unopened, VIDEO, forward_unopened, open_media, peer_video};

/// One video frame from the forwarder, of the participant at `place` on the computer behind the
/// number `slot`: opened and checked with that computer's keys, then shown exactly as a frame
/// from that computer itself. What cannot be opened is passed by, and what is missing asked for again (`forward_unopened`).
#[allow(clippy::too_many_arguments)]
pub(super) fn forward_video(state: &mut HubState, generation: u64, slot: u16, kind: u8, place: u8, layer: u8, key: bool, counter: u64, sealed: &[u8], signature: &[u8]) {
    if kind != VIDEO && kind != SCREEN {
        return;
    }
    let Some(forward) = state.forward.as_ref().filter(|forward| forward.generation == generation) else { return };
    let Some(node) = forward.slots.get(&slot).cloned() else {
        forward_unopened(state, slot, None, Unopened::UnknownSlot);
        return;
    };
    let Some(peer) = state.peers.get(&node) else {
        forward_unopened(state, slot, Some(&node), Unopened::NoPeer);
        return;
    };
    let Some(from) = peer.key.as_ref() else {
        forward_unopened(state, slot, Some(&node), Unopened::NoKey);
        return;
    };
    let Some(plain) = open_media(from, &state.signed, kind, place, layer, key, counter, sealed, signature) else {
        forward_unopened(state, slot, Some(&node), Unopened::NotOpened);
        return;
    };
    if plain.len() < 10 {
        return;
    }
    let peer_generation = peer.generation;
    let timestamp = u64::from_be_bytes(plain[..8].try_into().unwrap_or_default());
    let config_len = usize::from(u16::from_be_bytes([plain[8], plain[9]]));
    if plain.len() < 10 + config_len {
        return;
    }
    let plain = Bytes::from(plain);
    let config = (config_len > 0).then(|| plain.slice(10..10 + config_len));
    let chunk = plain.slice(10 + config_len..);
    peer_video(state, &node, peer_generation, place, key, layer, timestamp, config, chunk, kind == SCREEN);
}
