use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::{Aead, Payload};
use cortex_mesh::identity::Signature;

use super::{PeerKey, SIGNATURE_BYTES, media_header, media_signed};

/// What another computer sealed (`seal_media`), when its signature stands under that computer's
/// key and the seal opens under it; `None` for anything the forwarder, or anyone else, changed or
/// made up.
#[allow(clippy::too_many_arguments)]
pub(super) fn open_media(from: &PeerKey, context: &[u8], kind: u8, place: u8, layer: u8, key: bool, counter: u64, sealed: &[u8], signature: &[u8]) -> Option<Vec<u8>> {
    let signature: [u8; SIGNATURE_BYTES] = signature.try_into().ok()?;
    let header = media_header(kind, place, layer, key, counter);
    from.sign.verify(&media_signed(context, &header, sealed), &Signature::from_bytes(&signature)).ok()?;
    from.cipher.decrypt(GenericArray::from_slice(&header), Payload { msg: sealed, aad: &header }).ok()
}
