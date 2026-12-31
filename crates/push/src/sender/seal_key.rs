//! The sender's seal key: the X25519 private key whose public half phones seal their tokens to. It is
//! a secret the place the sender runs keeps for it (a Swarm secret, mounted as a file); the sender
//! only reads it and never writes it anywhere.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// The key in `file`: base64 of the 32 bytes on one line.
pub(crate) fn read(file: &Path) -> Result<[u8; 32], String> {
    let text = std::fs::read_to_string(file).map_err(|error| format!("PUSH_SEAL_KEY_FILE {} cannot be read: {error}", file.display()))?;
    let bytes = STANDARD.decode(text.trim()).map_err(|_| format!("PUSH_SEAL_KEY_FILE {} is not base64", file.display()))?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| format!("PUSH_SEAL_KEY_FILE {} is not 32 bytes in base64 (make one with `head -c 32 /dev/urandom | base64`)", file.display()))
}
