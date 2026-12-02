use aes_gcm::Aes256Gcm;
use aes_gcm::aead::KeyInit;
use aes_gcm::aead::generic_array::GenericArray;
use cortex_mesh::identity::SecretKey;
use rand::Rng;

use super::Sealer;

/// Fresh keys for the media this computer sends through the forwarder in one call.
pub(super) fn new_sealer() -> Sealer {
    let mut key = [0_u8; 32];
    rand::rng().fill_bytes(&mut key);
    Sealer { key, cipher: Aes256Gcm::new(GenericArray::from_slice(&key)), secret: SecretKey::generate(), count: 0 }
}
