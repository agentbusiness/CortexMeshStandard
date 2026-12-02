use sha2::{Digest, Sha256};

/// The name of a call on the forwarder: a digest of the app's software id, the room and the call,
/// which only the computers of the room's members can work out. The forwarder learns neither.
pub fn forward_room(software: &str, room: &str, call: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(software.as_bytes());
    digest.update(b" call forwarding 1\n");
    digest.update(room.as_bytes());
    digest.update(b"\n");
    digest.update(call.as_bytes());
    hex::encode(digest.finalize())
}
