use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use iroh::PublicKey;
use iroh::endpoint::RecvStream;

use cortex_call::ForwardLine;

use crate::carry::carry;
use crate::read_line::read_line;
use crate::route::route_member;
use crate::tell_members::members_line;
use crate::{MOST_LISTENERS, Room, lock};

/// Reads one computer's control stream until it ends: each time it says which computers its
/// media is for, that is who gets it from then on, and video on its way to anyone else stops;
/// when it asks who is in the call again, it alone is told; a line it has for another computer
/// in the call is handed on (`carry`).
pub(crate) async fn read_control(room: Arc<Mutex<Room>>, node: PublicKey, epoch: u64, mut recv: RecvStream, mut pending: Vec<u8>) {
    while let Ok(Some(line)) = read_line(&mut recv, &mut pending).await {
        let nodes = match line {
            ForwardLine::To { nodes } => nodes,
            ForwardLine::MembersAgain => {
                let held = lock(&room);
                let Some(member) = held.members.get(&node).filter(|member| member.epoch == epoch) else { return };
                let _ = member.sending.lines.try_send(members_line(&held));
                continue;
            }
            ForwardLine::Carry { node: to, line } => {
                carry(&room, node, epoch, &to, line);
                continue;
            }
            _ => continue,
        };
        let to: BTreeSet<PublicKey> = nodes.iter().filter_map(|other| other.parse().ok()).filter(|other| *other != node).take(MOST_LISTENERS).collect();
        let mut held = lock(&room);
        let Some(member) = held.members.get_mut(&node).filter(|member| member.epoch == epoch) else { return };
        member.to = to;
        if let Some(member) = held.members.get(&node) {
            route_member(&held, member);
        }
    }
}
