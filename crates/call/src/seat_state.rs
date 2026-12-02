use super::{Event, HubState, Share, drop_asked, end_grant};

/// A client turned its microphone or camera on or off, or started, changed or stopped sharing:
/// the app hears it, and everyone in the call sees it ([`Event::State`]). A share that changes or
/// stops ends any control of it, and any request to control it.
pub(super) fn seat_state(state: &mut HubState, who: &str, muted: bool, camera: bool, screen: Option<Share>) {
    if !state.seats.contains_key(who) {
        return;
    }
    let source = screen.as_ref().map(|share| share.source.clone());
    if state.shares.get(who) != source.as_ref() {
        match source {
            Some(source) => state.shares.insert(who.to_string(), source),
            None => state.shares.remove(who),
        };
        end_grant(state, who);
        drop_asked(state, who);
    }
    state.happened(Event::State { who, muted, camera, share: screen.as_ref() });
}
