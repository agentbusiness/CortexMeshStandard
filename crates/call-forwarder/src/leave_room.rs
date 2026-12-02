use std::sync::Arc;

use iroh::PublicKey;

use crate::route::route;
use crate::tell_members::tell_members;
use crate::{Forwarder, lock};

/// The connection `epoch` of the computer `node` ended: it is out of `room`, with everything on
/// its way to it or from it, and a room nobody is in is forgotten. A later connection of the same
/// computer is left alone.
pub(crate) fn leave_room(forwarder: &Forwarder, room: &str, node: PublicKey, epoch: u64) {
    let mut rooms = lock(&forwarder.rooms);
    let Some(shared) = rooms.get(room).cloned() else { return };
    let mut held = lock(&shared);
    if held.members.get(&node).is_none_or(|member| member.epoch != epoch) {
        return;
    }
    held.members.remove(&node);
    if held.members.is_empty() {
        drop(held);
        if rooms.get(room).is_some_and(|kept| Arc::ptr_eq(kept, &shared)) {
            rooms.remove(room);
        }
        return;
    }
    drop(rooms);
    route(&held, node);
    tell_members(&held);
}
