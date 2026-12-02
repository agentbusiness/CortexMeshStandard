use super::{HubState, Standing};

/// Someone is in the hub's call on this computer: the call is still the room's, and one of its
/// participants is in it here, with a seat or away.
pub(super) fn still_here(state: &HubState) -> bool {
    state.present().iter().any(|participant| participant.node == state.me && participant.standing != Standing::Out)
}
