use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{Notify, mpsc};

use super::carry::{Carried, CarryLine, PeerWire, Way, carry_line};
use super::{
    CompanionPlace, ControlLine, Event, HubState, PeerState, SenderKey, Source, checked_companions, connect_forwarder, new_link, read_carried, read_control, read_datagrams, read_videos,
    request_keyframes, send_key, send_senders, sender_index, tell_large, write_carried, write_control,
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
///
/// A computer the forwarder carries (`PeerWire::Carried`) never replaces a connection, and any
/// connection replaces it.
#[allow(clippy::too_many_arguments)]
pub(super) fn peer_up(state: &mut HubState, node: String, hub: String, participants: Vec<String>, companions: Vec<CompanionPlace>, decodes: Vec<String>, wire: PeerWire) {
    let preferred = match &wire {
        PeerWire::Direct { connection, dialed, .. } => {
            let preferred = if *dialed { state.me.as_str() < node.as_str() } else { node.as_str() < state.me.as_str() };
            if !preferred && state.peers.get(&node).is_some_and(|old| old.preferred && (old.hub == hub || hub.is_empty())) {
                connection.close(0u32.into(), b"already connected");
                return;
            }
            state.unreachable.remove(&node);
            preferred
        }
        PeerWire::Carried(carried) => {
            // A later session took its place, or the forwarder is gone.
            if state.carries.get(&node).is_none_or(|carry| carry.id != carried.id) {
                return;
            }
            if state.peers.get(&node).is_some_and(|old| old.way.direct().is_some()) {
                state.carries.remove(&node);
                let _ = carried.lines.try_send(carry_line(&node, &CarryLine::Close { session: carried.seal.session.clone() }));
                return;
            }
            state.unreachable.insert(node.clone());
            false
        }
    };
    let before = state.peers.remove(&node).map(|old| {
        old.way.close(0, b"replaced");
        old.participants
    });
    state.next_generation += 1;
    let generation = state.next_generation;
    let (lines, receiver) = mpsc::channel::<ControlLine>(CONTROL_QUEUE);
    let (way, link) = match wire {
        PeerWire::Direct { connection, control, control_in, pending, .. } => {
            tokio::spawn(write_control(state.calls.clone(), state.room.clone(), control, receiver));
            tokio::spawn(read_control(state.calls.clone(), state.room.clone(), connection.clone(), control_in, pending, node.clone(), generation, state.commands.clone()));
            tokio::spawn(read_datagrams(connection.clone(), node.clone(), generation, state.commands.clone()));
            tokio::spawn(read_videos(connection.clone(), node.clone(), generation, state.commands.clone()));
            let (path, rtt_ms) = cortex_mesh::Mesh::path_of(&connection);
            tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], %path, rtt_ms, participants = participants.iter().filter(|who| !who.is_empty()).count(), "a computer joined a call's media");
            let link = new_link(Some(&connection));
            (Way::Direct(connection), link)
        }
        PeerWire::Carried(carried) => {
            let Carried { id, seal, open, incoming, lines: forward } = *carried;
            let stop = Arc::new(Notify::new());
            let session = seal.session.clone();
            tokio::spawn(write_carried(state.calls.clone(), state.room.clone(), node.clone(), seal, forward.clone(), receiver));
            tokio::spawn(read_carried(state.calls.clone(), state.room.clone(), node.clone(), id, generation, open, incoming, forward.clone(), stop.clone(), state.commands.clone()));
            tracing::info!(room = %state.room, call = %state.call, node = %&node[..node.len().min(10)], participants = participants.iter().filter(|who| !who.is_empty()).count(), "a computer joined a call's media through the forwarder: the two cannot connect to each other");
            (Way::Carried { node: node.clone(), session, lines: forward, stop }, new_link(None))
        }
    };
    for who in participants.iter().filter(|who| !who.is_empty()) {
        sender_index(state, SenderKey::There { node: node.clone(), source: Source { who: who.clone(), companion: false } });
    }
    let companions = checked_companions(&participants, companions);
    for companion in &companions {
        sender_index(state, SenderKey::There { node: node.clone(), source: Source { who: companion.of.clone(), companion: true } });
    }
    state.peers.insert(
        node.clone(),
        PeerState {
            generation,
            way,
            preferred,
            hub,
            participants: participants.clone(),
            companions,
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
