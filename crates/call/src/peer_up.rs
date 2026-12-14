use std::collections::HashMap;

use cortex_mesh::live::{Connection, RecvStream, SendStream};
use tokio::sync::mpsc;

use super::{
    ControlLine, Event, HubState, PeerState, SenderKey, connect_forwarder, new_link, read_control, read_datagrams, read_videos, request_keyframes, send_key, send_senders, sender_index, tell_large,
    write_control,
};

/// What waits on its way to one peer's control stream.
const CONTROL_QUEUE: usize = 64;

/// A checked live connection to `node` is up: it replaces any earlier one to that computer, its
/// streams are read, its participants show as in the call again (also when this computer had not heard
/// they were in it, [`Event::Named`]), it is told this computer's keys for forwarded media,
/// and everyone is asked for a keyframe so pictures start at once both ways.
///
/// Both computers may dial (`connect_peers`). Of two connections between the same two hubs the
/// one the lower key dialled stays on both sides: a later one the higher key dialled is closed,
/// and replaces nothing. A connection from another hub of that computer (`hub` differs: the call
/// was left there and joined again) always replaces the old one, which belongs to a hub that is
/// gone. Until 2026-11-24 the old one, dead but not yet timed out, was kept as the preferred one
/// and every new connection was closed as "already connected" for half a minute or more: a
/// computer that joined again waited that long to hear or see anyone.
#[allow(clippy::too_many_arguments)]
pub(super) fn peer_up(
    state: &mut HubState,
    node: String,
    hub: String,
    connection: Connection,
    participants: Vec<String>,
    decodes: Vec<String>,
    control: SendStream,
    control_in: RecvStream,
    pending: Vec<u8>,
    dialed: bool,
) {
    let preferred = if dialed { state.me.as_str() < node.as_str() } else { node.as_str() < state.me.as_str() };
    if !preferred && state.peers.get(&node).is_some_and(|old| old.preferred && (old.hub == hub || hub.is_empty())) {
        connection.close(0u32.into(), b"already connected");
        return;
    }
    let before = state.peers.remove(&node).map(|old| {
        old.connection.close(0u32.into(), b"replaced");
        old.participants
    });
    state.next_generation += 1;
    let generation = state.next_generation;
    let (lines, receiver) = mpsc::channel::<ControlLine>(CONTROL_QUEUE);
    tokio::spawn(write_control(state.calls.clone(), control, receiver));
    tokio::spawn(read_control(state.calls.clone(), state.room.clone(), connection.clone(), control_in, pending, node.clone(), generation, state.commands.clone()));
    tokio::spawn(read_datagrams(connection.clone(), node.clone(), generation, state.commands.clone()));
    tokio::spawn(read_videos(connection.clone(), node.clone(), generation, state.commands.clone()));
    for who in participants.iter().filter(|who| !who.is_empty()) {
        sender_index(state, SenderKey::There { node: node.clone(), who: who.clone() });
    }
    let link = new_link(&connection);
    let (path, rtt_ms) = cortex_mesh::Mesh::path_of(&connection);
    tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], %path, rtt_ms, participants = participants.iter().filter(|who| !who.is_empty()).count(), "a computer joined a call's media");
    state.peers.insert(
        node.clone(),
        PeerState {
            generation,
            connection,
            preferred,
            hub,
            participants: participants.clone(),
            decodes,
            control: lines,
            input_backlog: std::collections::VecDeque::new(),
            voices: HashMap::new(),
            heard: HashMap::new(),
            videos: HashMap::new(),
            link,
            key: None,
            key_asked: None,
            forwarded: false,
            route_wanted: false,
            route_since: std::time::Instant::now(),
            large_wanted: None,
            large_told: None,
        },
    );
    state.happened(Event::Reachable { node: &node, up: true });
    state.happened(Event::Named { node: &node, before: &before.unwrap_or_default(), participants: &participants });
    send_key(state, &node);
    tell_large(state);
    connect_forwarder(state);
    send_senders(state);
    request_keyframes(state);
}
