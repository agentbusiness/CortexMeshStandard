use super::{ControlLine, HubState, control_asked, controller_heard, post_grant, tell_signal};

/// A line about control from the computer `node`. A request or a hand-back counts only for a
/// participant that computer is in the call for, which is exactly who its hello, or a later line
/// checked the same way, proved it speaks for; where a request stands, only from the sharer's
/// computer and for a participant in the call here; input only from the computer control was given to,
/// for the participant it was given to; a signal only for a participant that computer is in the call for,
/// and it is handed to every client in the call here.
pub(super) fn peer_control(state: &mut HubState, node: &str, generation: u64, line: ControlLine) {
    let Some(participants) = state.peers.get(node).filter(|peer| peer.generation == generation).map(|peer| peer.participants.clone()) else { return };
    let speaks_for = |who: &str| participants.iter().any(|participant| participant == who);
    match line {
        ControlLine::Control { from, to, action } => {
            if speaks_for(&from) {
                control_asked(state, &from, Some(node), &to, action);
            }
        }
        ControlLine::ControlState { from, to, state: kind } => {
            if speaks_for(&from) && state.seats.contains_key(&to) {
                controller_heard(state, &to, &from, kind);
            }
        }
        ControlLine::Input { from, to, event } => {
            if speaks_for(&from) && state.grants.get(&to).is_some_and(|grant| grant.controller == from && grant.node.as_deref() == Some(node)) {
                post_grant(state, &to, &event);
            }
        }
        ControlLine::Signal { from, data } => {
            if speaks_for(&from) {
                tell_signal(state, &from, &data);
            }
        }
        ControlLine::Hello { .. } | ControlLine::Join { .. } | ControlLine::Participants { .. } | ControlLine::Keyframe { .. } | ControlLine::Key { .. } | ControlLine::KeyAgain | ControlLine::Large { .. } => {}
    }
}
