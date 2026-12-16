use std::sync::Mutex;

use iroh::PublicKey;
use serde_json::Value;

use cortex_call::ForwardLine;

use crate::write_lines::encode;
use crate::{Room, lock};

/// One line of the session of two computers that cannot connect to each other: handed to the
/// computer `to`, when it is in the room, as a line of `from`, the computer whose connection it
/// came on. It is sealed between the two and not read here. A line that finds the way to `to` full
/// is dropped: the two notice by its number and open another session.
pub(crate) fn carry(room: &Mutex<Room>, from: PublicKey, epoch: u64, to: &str, line: Value) {
    let Ok(to) = to.parse::<PublicKey>() else { return };
    let held = lock(room);
    if held.members.get(&from).is_none_or(|member| member.epoch != epoch) {
        return;
    }
    let Some(listener) = held.members.get(&to) else { return };
    let lines = listener.sending.lines.clone();
    drop(held);
    let _ = lines.try_send(encode(&ForwardLine::Carry { node: from.to_string(), line }));
}
