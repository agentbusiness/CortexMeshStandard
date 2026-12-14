use bytes::Bytes;
use cortex_call::{ForwardLine, ForwardMember};

use crate::Room;
use crate::write_lines::encode;

/// Every computer in the room hears who is in it now and the number each one's media arrives
/// under: one line, encoded once.
pub(crate) fn tell_members(room: &Room) {
    let line = members_line(room);
    for member in room.members.values() {
        let _ = member.sending.lines.try_send(line.clone());
    }
}

/// Who is in `room` now and the number each one's media arrives under, as a line: told to
/// everyone when the room changes (`tell_members`), and to one computer that asks again
/// (`ForwardLine::MembersAgain`, `read_control`).
pub(crate) fn members_line(room: &Room) -> Bytes {
    let members = room.members.iter().map(|(node, member)| ForwardMember { node: node.to_string(), slot: member.sending.slot }).collect();
    encode(&ForwardLine::Members { members })
}
