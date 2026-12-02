use super::{ForwardMember, HubState, route_peers};

/// The forwarder said who is connected to it for this call and the number each one's media
/// arrives under.
pub(super) fn forward_members(state: &mut HubState, generation: u64, members: Vec<ForwardMember>) {
    let Some(forward) = state.forward.as_mut().filter(|forward| forward.generation == generation) else { return };
    forward.slots = members.iter().map(|member| (member.slot, member.node.clone())).collect();
    forward.members = members.into_iter().map(|member| member.node).collect();
    route_peers(state);
}
