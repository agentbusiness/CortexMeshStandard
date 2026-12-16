use std::collections::{BTreeSet, HashMap};

use cortex_mesh::Mesh;
use cortex_mesh::live::{Connection, RecvStream, SendStream};
use tokio::sync::mpsc;

use super::{Forward, ForwardLine, HubState, new_link, read_forward_lines, read_forward_videos, read_forward_voice, write_forward_lines};

/// What waits on its way to the forwarder's control stream.
const LINES_QUEUE: usize = 256;

/// The connection to the forwarder is up: it replaces any earlier one, and its streams are read.
/// Nothing goes through it until `route_peers` finds a computer that should be reached that way.
pub(super) fn forward_up(state: &mut HubState, connection: Connection, control: SendStream, control_in: RecvStream) {
    if let Some(old) = state.forward.take() {
        old.connection.close(0u32.into(), b"replaced");
        state.carries.clear();
    }
    state.next_generation += 1;
    let generation = state.next_generation;
    let (lines, receiver) = mpsc::channel::<ForwardLine>(LINES_QUEUE);
    tokio::spawn(write_forward_lines(control, receiver));
    tokio::spawn(read_forward_lines(control_in, generation, state.commands.clone()));
    tokio::spawn(read_forward_voice(connection.clone(), generation, state.commands.clone()));
    tokio::spawn(read_forward_videos(connection.clone(), generation, state.commands.clone()));
    let link = new_link(Some(&connection));
    let (path, rtt_ms) = Mesh::path_of(&connection);
    tracing::info!(room = %state.room, call = %state.call, %path, rtt_ms, "the call forwarder is connected");
    state.forward = Some(Forward { generation, connection, lines, slots: HashMap::new(), members: BTreeSet::new(), to: BTreeSet::new(), videos: HashMap::new(), link, members_asked: None });
}
