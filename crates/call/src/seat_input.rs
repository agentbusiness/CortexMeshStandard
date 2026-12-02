use super::control::InputEvent;
use super::{ControlLine, HubState, flush_inputs, post_grant};

/// One input of the client of `who`, who controls a screen: posted here when the screen is shared
/// on this computer and control was given to them here, sent to the sharer's computer otherwise.
/// Input of someone who controls nothing is dropped. When the way to the sharer's computer is full,
/// a pointer move is dropped (the next one carries the position); every other input waits its turn
/// in order, so a press is never lost without its release.
pub(super) fn seat_input(state: &mut HubState, who: &str, event: &[u8]) {
    let Ok(event) = serde_json::from_slice::<InputEvent>(event) else { return };
    let here = state.grants.iter().find(|(_, grant)| grant.controller == who && grant.node.is_none()).map(|(sharer, _)| sharer.clone());
    if let Some(sharer) = here {
        post_grant(state, &sharer, &event);
        return;
    }
    let Some(sharer) = state.controlling.get(who).cloned() else { return };
    flush_inputs(state);
    let Some(peer) = state.peers.values_mut().find(|peer| peer.participants.contains(&sharer)) else { return };
    let moves = matches!(event, InputEvent::Move { .. });
    let line = ControlLine::Input { from: who.to_string(), to: sharer, event };
    if !peer.input_backlog.is_empty() {
        if !moves {
            peer.input_backlog.push_back(line);
        }
        return;
    }
    if let Err(tokio::sync::mpsc::error::TrySendError::Full(line)) = peer.control.try_send(line)
        && !moves
    {
        peer.input_backlog.push_back(line);
    }
}
