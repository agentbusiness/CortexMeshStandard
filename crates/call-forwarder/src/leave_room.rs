use std::sync::Arc;

use crate::Forwarder;
use crate::tell_members::tell_members;

/// The connection `epoch` of the computer `node` ended: it is out of `room`, with everything on
/// its way to it or from it, and a room nobody is in is forgotten. A later connection of the same
/// computer is left alone.
pub(crate) fn leave_room(forwarder: &Forwarder, room: &str, node: &str, epoch: u64) {
    let mut rooms = forwarder.rooms.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(shared) = rooms.get(room).cloned() else { return };
    let empty = {
        let mut held = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if held.members.get(node).is_none_or(|member| member.epoch != epoch) {
            return;
        }
        if let Some(gone) = held.members.remove(node) {
            held.outs.retain(|key, _| key.to != node && key.slot != gone.slot);
        }
        held.members.is_empty()
    };
    if empty {
        if rooms.get(room).is_some_and(|kept| Arc::ptr_eq(kept, &shared)) {
            rooms.remove(room);
        }
        return;
    }
    drop(rooms);
    tell_members(&shared);
}
