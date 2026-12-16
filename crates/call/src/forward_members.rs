use std::time::Duration;

use cortex_mesh::service::lock;

use super::{ForwardMember, HubState, carry_unreachable, connect_peers, route_peers};

/// The forwarder said who is connected to it for this call and the number each one's media
/// arrives under. One of them this computer has not heard is in the call is dialled
/// (`connect_peers`).
pub(super) fn forward_members(state: &mut HubState, generation: u64, members: Vec<ForwardMember>) {
    let Some(forward) = state.forward.as_mut().filter(|forward| forward.generation == generation) else { return };
    forward.slots = members.iter().map(|member| (member.slot, member.node.clone())).collect();
    forward.members = members.into_iter().map(|member| member.node).collect();
    let listed = forward.members.iter().filter(|node| **node != state.me).cloned().collect();
    state.taken_up.retain(|node| forward.members.contains(node));
    *lock(&state.shared.listed) = listed;
    // What it carried with a computer that left ends; one that cannot be reached is carried.
    if let Some(forward) = state.forward.as_ref() {
        state.carries.retain(|node, _| forward.members.contains(node));
    }
    route_peers(state);
    connect_peers(state);
    for node in state.unreachable.clone() {
        carry_unreachable(state, &node, Duration::ZERO);
    }
}
