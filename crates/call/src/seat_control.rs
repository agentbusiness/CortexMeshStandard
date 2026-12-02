use super::{ControlAction, ControlLine, ControlStateKind, HubState, control_asked, controller_heard, peer_of};

/// The client of `who` asks to control the screen `to` shares, or hands it back: answered here
/// when `to` is in the call on this computer, sent to `to`'s computer otherwise.
pub(super) fn seat_control(state: &mut HubState, who: &str, to: &str, action: ControlAction) {
    let to = state.calls.rooms.key(to);
    if !state.seats.contains_key(who) || to == who {
        return;
    }
    if state.seats.contains_key(&to) {
        control_asked(state, who, None, &to, action);
        return;
    }
    let sent = peer_of(state, &to).is_some_and(|(_, peer)| peer.control.try_send(ControlLine::Control { from: who.to_string(), to: to.clone(), action }).is_ok());
    if !sent {
        controller_heard(state, who, &to, ControlStateKind::Declined);
    } else if action == ControlAction::Release {
        controller_heard(state, who, &to, ControlStateKind::Ended);
    }
}
