use super::{HubState, end_grant};

/// The sharer `who` takes control back.
pub(super) fn seat_control_end(state: &mut HubState, who: &str) {
    end_grant(state, who);
}
