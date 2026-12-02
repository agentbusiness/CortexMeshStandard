use aes_gcm::Aes256Gcm;
use aes_gcm::aead::KeyInit;
use aes_gcm::aead::generic_array::GenericArray;
use cortex_mesh::identity::PublicKey;

use super::{HubState, PeerKey};

/// The computer `node` told its keys for forwarded media, on its checked connection: what
/// arrives through the forwarder under its number is opened and checked with them from now on.
pub(super) fn peer_key(state: &mut HubState, node: &str, generation: u64, seal: &str, sign: &str) {
    let Some(peer) = state.peers.get_mut(node).filter(|peer| peer.generation == generation) else { return };
    let Some(seal) = hex::decode(seal.trim()).ok().filter(|seal| seal.len() == 32) else { return };
    let Ok(sign) = sign.parse::<PublicKey>() else { return };
    peer.key = Some(PeerKey { cipher: Aes256Gcm::new(GenericArray::from_slice(&seal)), sign });
}
