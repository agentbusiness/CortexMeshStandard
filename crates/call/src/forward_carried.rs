use std::time::Duration;

use serde_json::Value;

use super::carry::{CarryLine, carry_line};
use super::{HubState, start_carry};

/// A line the forwarder carried from the computer `node` (the forwarder names the computer its own
/// connection authenticated). Only a member of the mesh is answered, as only a member's live
/// connection is taken. A session is opened by the computer whose key sorts lower alone, and not
/// while a connection to it is up; a line of a session not known here is answered that it is
/// closed, so the other computer does not go on with it.
pub(super) fn forward_carried(state: &mut HubState, generation: u64, node: &str, line: Value) {
    if node == state.me || state.forward.as_ref().is_none_or(|forward| forward.generation != generation) {
        return;
    }
    let Ok(line) = serde_json::from_value::<CarryLine>(line) else { return };
    if !state.calls.rooms.mesh().is_some_and(|mesh| mesh.is_member(node)) {
        return;
    }
    let direct = state.peers.get(node).is_some_and(|peer| peer.way.direct().is_some());
    let lower = state.me.as_str() < node;
    match line {
        CarryLine::Ask => {
            // One already opening answers it; one that is up is not known there any more.
            let opening = state.carries.contains_key(node) && !state.peers.contains_key(node);
            if lower && !direct && !opening {
                start_carry(state, node, None, Duration::ZERO);
            }
        }
        CarryLine::Open { key, signature } => {
            if !lower && !direct {
                start_carry(state, node, Some((key, signature)), Duration::ZERO);
            }
        }
        line => match (state.carries.get(node), line) {
            // A line that finds the queue full is missed, and the session ends by its numbers.
            (Some(carry), line) => {
                let _ = carry.incoming.try_send(line);
            }
            (None, CarryLine::Sealed { session, .. }) => {
                if let Some(forward) = state.forward.as_ref() {
                    let _ = forward.lines.try_send(carry_line(node, &CarryLine::Close { session }));
                }
            }
            (None, _) => {}
        },
    }
}
