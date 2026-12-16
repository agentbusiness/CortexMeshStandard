use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::{Aead, Payload};
use data_encoding::BASE64;
use tokio::sync::mpsc;

use super::carry::{CarryLine, CarryOpen};
use super::{ControlLine, carry_nonce};

/// The next control line of the session; `None` when the hub let the session go. An error when
/// the other computer closed it, or a line is missing, repeated or was changed on its way: the
/// session is then over. Lines of other sessions and a line of a kind not known here are skipped.
pub(super) async fn take_carried(open: &mut CarryOpen, incoming: &mut mpsc::Receiver<CarryLine>) -> Result<Option<ControlLine>, String> {
    while let Some(line) = incoming.recv().await {
        match line {
            CarryLine::Close { session } if session == open.session => return Err("the other computer closed it".to_string()),
            CarryLine::Sealed { session, number, sealed } if session == open.session => {
                if number != open.number {
                    return Err("a line of it was lost".to_string());
                }
                let text = BASE64
                    .decode(sealed.as_bytes())
                    .ok()
                    .and_then(|sealed| open.cipher.decrypt(GenericArray::from_slice(&carry_nonce(number)), Payload { msg: &sealed, aad: open.session.as_bytes() }).ok())
                    .ok_or_else(|| "a line of it does not open".to_string())?;
                open.number += 1;
                match serde_json::from_slice::<ControlLine>(&text) {
                    Ok(line) => return Ok(Some(line)),
                    Err(error) => tracing::debug!(%error, "a control line of a call could not be read"),
                }
            }
            _ => {}
        }
    }
    Ok(None)
}
