use super::{HubState, connect_peers, our_participants_changed, recheck};

/// The app said the hub's room moved ([`crate::Calls::changed`]). A change of its members checks
/// every seat and every computer of the call again; any change follows who is in the call here
/// and which computers it is on.
pub(super) async fn room_changed(state: &mut HubState, members: bool) {
    if members {
        recheck(state).await;
    }
    our_participants_changed(state);
    connect_peers(state);
}
