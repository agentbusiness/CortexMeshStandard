use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::{Aead, Payload};

use super::{SIGNATURE_BYTES, Sealer, media_header, media_signed};

/// One packet of voice or frame of video, sealed under this computer's key for the call and
/// signed: the counter it was numbered with, the sealed bytes and the signature. Only the
/// computers that were told the key open it; nobody without the signing key can make one.
pub(super) fn seal_media(sealer: &mut Sealer, context: &[u8], kind: u8, place: u8, layer: u8, key: bool, plain: &[u8]) -> Option<(u64, Vec<u8>, [u8; SIGNATURE_BYTES])> {
    let counter = sealer.count;
    sealer.count = sealer.count.checked_add(1)?;
    let header = media_header(kind, place, layer, key, counter);
    let sealed = sealer.cipher.encrypt(GenericArray::from_slice(&header), Payload { msg: plain, aad: &header }).ok()?;
    let signature = sealer.secret.sign(&media_signed(context, &header, &sealed)).to_bytes();
    Some((counter, sealed, signature))
}
