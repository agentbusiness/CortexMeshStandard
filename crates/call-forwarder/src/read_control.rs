use std::sync::{Arc, Mutex};

use iroh::endpoint::RecvStream;

use crate::read_line::read_line;
use cortex_call::ForwardLine;

use crate::{MOST_LISTENERS, Room};

/// Reads one computer's control stream until it ends: each time it says which computers its
/// media is for, that is who gets it from then on, and video on its way to anyone else stops.
pub(crate) async fn read_control(room: Arc<Mutex<Room>>, node: String, epoch: u64, mut recv: RecvStream, mut pending: Vec<u8>) {
    while let Ok(Some(line)) = read_line(&mut recv, &mut pending).await {
        let ForwardLine::To { nodes } = line else { continue };
        let mut held = room.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let held = &mut *held;
        let Some(member) = held.members.get_mut(&node).filter(|member| member.epoch == epoch) else { return };
        member.to = nodes.into_iter().filter(|other| *other != node).take(MOST_LISTENERS).collect();
        let slot = member.slot;
        let to = &member.to;
        held.outs.retain(|key, _| key.slot != slot || to.contains(&key.to));
    }
}
