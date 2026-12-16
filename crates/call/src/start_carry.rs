use std::time::Duration;

use tokio::sync::mpsc;

use super::carry::{CARRY_QUEUE, Carry, CarryLine};
use super::{HubHandle, HubState, carry_answer, carry_open};

/// Starts a carried session with the computer `node` over the forwarder's connection now, in
/// place of any earlier one with it: opened after `first`, or the answer to what that computer
/// opened (`opened`: its key and signature).
pub(super) fn start_carry(state: &mut HubState, node: &str, opened: Option<(String, String)>, first: Duration) {
    let Some(lines) = state.forward.as_ref().map(|forward| forward.lines.clone()) else { return };
    state.next_generation += 1;
    let id = state.next_generation;
    let (incoming, receiver) = mpsc::channel::<CarryLine>(CARRY_QUEUE);
    state.carries.insert(node.to_string(), Carry { id, incoming });
    let hub = HubHandle { commands: state.commands.clone(), shared: state.shared.clone() };
    let (calls, call, node) = (state.calls.clone(), state.call.clone(), node.to_string());
    match opened {
        Some((key, signature)) => tokio::spawn(carry_answer(calls, hub, call, node, id, lines, receiver, key, signature)),
        None => tokio::spawn(carry_open(calls, hub, call, node, id, lines, receiver, first)),
    };
}
