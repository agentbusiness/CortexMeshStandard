use super::{ControlLine, ControlStateKind, HubState, controller_heard};

/// Tells `controller`, who asked about control of `sharer`'s screen shared here, where it stands:
/// their client when they are in the call on this computer (`node` is `None`), their computer
/// otherwise.
pub(super) fn reply_controller(state: &mut HubState, controller: &str, node: Option<&str>, sharer: &str, kind: ControlStateKind) {
    match node {
        None => controller_heard(state, controller, sharer, kind),
        Some(node) => {
            if let Some(peer) = state.peers.get(node) {
                let _ = peer.control.try_send(ControlLine::ControlState { from: sharer.to_string(), to: controller.to_string(), state: kind });
            }
        }
    }
}
