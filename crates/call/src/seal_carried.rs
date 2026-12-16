use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::{Aead, Payload};
use data_encoding::BASE64;

use super::carry::{CarryLine, CarrySeal, LONGEST_CARRIED, carry_line};
use super::{ControlLine, ForwardLine, carry_nonce};

/// One control line for the computer `node`, sealed as the next of the session. A line too long
/// to be carried is not, and takes no number.
pub(super) fn seal_carried(seal: &mut CarrySeal, node: &str, line: &ControlLine) -> Result<ForwardLine, String> {
    let text = serde_json::to_vec(line).map_err(|error| error.to_string())?;
    if text.len() > LONGEST_CARRIED {
        return Err("a control line was too long to be carried".to_string());
    }
    let number = seal.number;
    let sealed =
        seal.cipher.encrypt(GenericArray::from_slice(&carry_nonce(number)), Payload { msg: &text, aad: seal.session.as_bytes() }).map_err(|_| "a control line could not be sealed".to_string())?;
    seal.number += 1;
    Ok(carry_line(node, &CarryLine::Sealed { session: seal.session.clone(), number, sealed: BASE64.encode(&sealed) }))
}
