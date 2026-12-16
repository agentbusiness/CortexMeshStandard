use std::sync::Arc;

use iroh::PublicKey;

use crate::{Listener, Member, Room, lock};

/// The computer `node` joined `room`, was replaced in it or left it: the computers that named it,
/// and it while it is in, are routed again. Nobody else's way changed, so in a large call a join
/// costs what it touches, not the whole room.
pub(crate) fn route(room: &Room, node: PublicKey) {
    for (other, member) in &room.members {
        if *other == node || member.to.contains(&node) {
            route_member(room, member);
        }
    }
}

/// `member`'s media goes to the computers it named that are in `room` now, over their connection
/// now; its video on its way to anyone else, or over a connection that was replaced, stops.
pub(crate) fn route_member(room: &Room, member: &Member) {
    let listeners: Arc<[Listener]> = member
        .to
        .iter()
        .filter_map(|node| room.members.get(node).map(|listener| Listener { node: *node, epoch: listener.epoch, connection: listener.connection.clone(), datagram_room: listener.datagram_room, down: listener.down.clone() }))
        .collect();
    let mut paths = lock(&member.sending.paths);
    paths.outs.retain(|key, out| member.to.contains(&key.to) && room.members.get(&key.to).is_some_and(|listener| listener.epoch == out.epoch));
    paths.listeners = listeners;
}
