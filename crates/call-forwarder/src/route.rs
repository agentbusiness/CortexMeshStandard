use std::sync::Arc;

use crate::{Listener, Member, Room, lock};

/// After the room changed: every computer's media goes to the computers it named that are in it
/// now, over their connection now.
pub(crate) fn route(room: &Room) {
    for member in room.members.values() {
        route_member(room, member);
    }
}

/// `member`'s media goes to the computers it named that are in `room` now, over their connection
/// now; its video on its way to anyone else, or over a connection that was replaced, stops.
pub(crate) fn route_member(room: &Room, member: &Member) {
    let listeners: Arc<[Listener]> = member
        .to
        .iter()
        .filter_map(|node| room.members.get(node).map(|listener| Listener { node: *node, epoch: listener.epoch, connection: listener.connection.clone(), datagram_room: listener.datagram_room }))
        .collect();
    let mut paths = lock(&member.sending.paths);
    paths.outs.retain(|key, out| member.to.contains(&key.to) && room.members.get(&key.to).is_some_and(|listener| listener.epoch == out.epoch));
    paths.listeners = listeners;
}
