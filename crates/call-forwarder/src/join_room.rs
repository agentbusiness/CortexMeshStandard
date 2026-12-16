use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use iroh::PublicKey;
use iroh::endpoint::Connection;
use tokio::sync::mpsc;

use crate::downlink::Downlink;
use crate::route::route;
use crate::tell_members::tell_members;
use crate::{Forwarder, Member, Paths, Room, Sending, lock};

/// The computer `node` is in `room` from now on, over `connection`, and everyone hears it; an
/// earlier connection of the same computer is closed and replaced, and keeps its number. Gives
/// the room, which connection of the computer this is, and its media's way out.
pub(crate) fn join_room(forwarder: &Forwarder, room: &str, node: PublicKey, connection: &Connection, down: Arc<Downlink>, lines: mpsc::Sender<Bytes>) -> (Arc<Mutex<Room>>, u64, Arc<Sending>) {
    let shared = lock(&forwarder.rooms).entry(room.to_string()).or_default().clone();
    let mut held = lock(&shared);
    held.next_epoch += 1;
    let epoch = held.next_epoch;
    let slot = match held.members.remove(&node) {
        Some(old) => {
            old.connection.close(0u32.into(), b"replaced");
            old.sending.slot
        }
        None => {
            let slot = held.next_slot;
            held.next_slot = held.next_slot.wrapping_add(1);
            slot
        }
    };
    let sending = Arc::new(Sending { slot, lines, paths: Mutex::new(Paths { listeners: Arc::new([]), outs: HashMap::new() }) });
    let member = Member { epoch, connection: connection.clone(), datagram_room: connection.datagram_send_buffer_space(), down, to: BTreeSet::new(), sending: sending.clone() };
    held.members.insert(node, member);
    route(&held, node);
    tell_members(&held);
    drop(held);
    (shared, epoch, sending)
}
