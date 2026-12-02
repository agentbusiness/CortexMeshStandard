use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use iroh::endpoint::Connection;
use tokio::sync::mpsc;

use cortex_call::ForwardLine;

use crate::{Forwarder, Member, Room};

/// The computer `node` is in `room` from now on, over `connection`; an earlier connection of the
/// same computer is closed and replaced, and keeps its number. Gives the room and which
/// connection of the computer this is.
pub(crate) fn join_room(forwarder: &Forwarder, room: &str, node: &str, connection: &Connection, lines: mpsc::Sender<ForwardLine>) -> (Arc<Mutex<Room>>, u64) {
    let shared = forwarder.rooms.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).entry(room.to_string()).or_default().clone();
    let epoch = {
        let mut held = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        held.next_epoch += 1;
        let epoch = held.next_epoch;
        let slot = match held.members.remove(node) {
            Some(old) => {
                old.connection.close(0u32.into(), b"replaced");
                held.outs.retain(|key, _| key.to != node && key.slot != old.slot);
                old.slot
            }
            None => {
                let slot = held.next_slot;
                held.next_slot = held.next_slot.wrapping_add(1);
                slot
            }
        };
        let member = Member { slot, epoch, connection: connection.clone(), lines, to: BTreeSet::new(), datagram_room: connection.datagram_send_buffer_space() };
        held.members.insert(node.to_string(), member);
        epoch
    };
    (shared, epoch)
}
