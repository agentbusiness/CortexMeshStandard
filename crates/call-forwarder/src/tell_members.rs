use std::sync::Mutex;

use cortex_call::{ForwardLine, ForwardMember};

use crate::Room;

/// Every computer in the room hears who is in it now and the number each one's media arrives
/// under.
pub(crate) fn tell_members(room: &Mutex<Room>) {
    let held = room.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let members: Vec<ForwardMember> = held.members.iter().map(|(node, member)| ForwardMember { node: node.clone(), slot: member.slot }).collect();
    for member in held.members.values() {
        let _ = member.lines.try_send(ForwardLine::Members { members: members.clone() });
    }
}
