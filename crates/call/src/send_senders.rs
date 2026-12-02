use cortex_mesh::service::lock;
use serde_json::json;

use super::{HubState, SeatOut, SenderKey};

/// Every client in the call here hears who each index stands for and which codecs every computer
/// in the call can decode. A sender no longer in the call gives up its place first.
pub(super) fn send_senders(state: &mut HubState) {
    let here: Vec<&String> = state.participants.iter().filter(|who| !who.is_empty()).collect();
    let wanted = |key: &SenderKey| match key {
        SenderKey::Here(who) => here.contains(&who),
        SenderKey::There { node, who } => state.peers.get(node).is_some_and(|peer| peer.participants.contains(who)),
    };
    let gone: Vec<usize> = state.senders.iter().enumerate().filter(|(_, sender)| sender.as_ref().is_some_and(|key| !wanted(key))).map(|(index, _)| index).collect();
    for index in gone {
        state.senders[index] = None;
    }
    let senders: Vec<_> = state
        .senders
        .iter()
        .enumerate()
        .filter_map(|(index, sender)| {
            let who = match sender.as_ref()? {
                SenderKey::Here(who) | SenderKey::There { who, .. } => who,
            };
            let known = state.names.get(who);
            Some(json!({
                "index": index,
                "email": known.map_or_else(|| who.clone(), |participant| participant.id.clone()),
                "name": known.map_or_else(|| who.clone(), |participant| participant.name.clone()),
            }))
        })
        .collect();
    let mut codecs: Vec<String> = lock(&state.shared.decodes).clone();
    for peer in state.peers.values().filter(|peer| !peer.decodes.is_empty()) {
        codecs.retain(|codec| peer.decodes.contains(codec));
    }
    let table = SeatOut::Text(json!({ "t": "senders", "senders": senders }).to_string());
    let decodable = SeatOut::Text(json!({ "t": "decodable", "codecs": codecs }).to_string());
    for seat in state.seats.values() {
        let _ = seat.out.try_send(table.clone());
        let _ = seat.out.try_send(decodable.clone());
    }
}
