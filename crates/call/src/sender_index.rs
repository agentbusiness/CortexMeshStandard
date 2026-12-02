use super::{HubState, SenderKey};

/// The client index of a sender, given a place the first time it is asked for: the first empty
/// place, else a new one. A call has at most 255 senders on one client; past that, `None`.
pub(super) fn sender_index(state: &mut HubState, key: SenderKey) -> Option<u8> {
    if let Some(index) = state.senders.iter().position(|sender| sender.as_ref() == Some(&key)) {
        return u8::try_from(index).ok();
    }
    let index = match state.senders.iter().position(Option::is_none) {
        Some(index) => {
            state.senders[index] = Some(key);
            index
        }
        None => {
            state.senders.push(Some(key));
            state.senders.len() - 1
        }
    };
    u8::try_from(index).ok()
}
