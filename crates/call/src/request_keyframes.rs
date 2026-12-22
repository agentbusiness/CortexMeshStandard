use super::{ControlLine, HubState, ask_every_key};

/// Every sender of the call is asked for a keyframe of their camera, of any screen they share and of their companion:
/// the clients here directly, the participants on other computers through their computer.
pub(super) fn request_keyframes(state: &HubState) {
    ask_every_key(&state.seats);
    for peer in state.peers.values() {
        for who in peer.participants.iter().filter(|who| !who.is_empty()) {
            for screen in [false, true] {
                let _ = peer.control.try_send(ControlLine::Keyframe { who: who.clone(), screen, companion: false });
            }
        }
        for companion in &peer.companions {
            let _ = peer.control.try_send(ControlLine::Keyframe { who: companion.of.clone(), screen: false, companion: true });
        }
    }
}
