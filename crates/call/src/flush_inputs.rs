use super::HubState;

/// Input held back for other computers because their control stream was full goes out now, in the
/// order it was given, as far as each stream has room.
pub(super) fn flush_inputs(state: &mut HubState) {
    for peer in state.peers.values_mut() {
        while let Some(line) = peer.input_backlog.pop_front() {
            if let Err(error) = peer.control.try_send(line) {
                if let tokio::sync::mpsc::error::TrySendError::Full(line) = error {
                    peer.input_backlog.push_front(line);
                }
                break;
            }
        }
    }
}
