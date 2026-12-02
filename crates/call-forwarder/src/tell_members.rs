use cortex_call::{ForwardLine, ForwardMember};

use crate::Room;
use crate::write_lines::encode;

/// Every computer in the room hears who is in it now and the number each one's media arrives
/// under: one line, encoded once.
pub(crate) fn tell_members(room: &Room) {
    let members = room.members.iter().map(|(node, member)| ForwardMember { node: node.to_string(), slot: member.sending.slot }).collect();
    let line = encode(&ForwardLine::Members { members });
    for member in room.members.values() {
        let _ = member.sending.lines.try_send(line.clone());
    }
}
