use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use cortex_mesh::service::lock;
use tokio::sync::mpsc;

use super::media_signed::media_context;
use super::{Calls, Event, HUB_QUEUE, HubHandle, HubShared, HubState, PICTURES_START, new_sealer, run_hub};

/// The hub of `call` in `room` runs on this computer from now on, if it did not already; not
/// while this computer is on no mesh.
pub(super) fn open_hub(calls: &Arc<Calls>, room: &str, call: &str) {
    let Some(mesh) = calls.rooms.mesh() else { return };
    let mut hubs = lock(&calls.hubs);
    if hubs.contains_key(call) {
        return;
    }
    let (commands, receiver) = mpsc::channel(HUB_QUEUE);
    let shared = Arc::new(HubShared {
        id: uuid::Uuid::new_v4().to_string(),
        room: room.to_string(),
        participants: Mutex::new(Vec::new()),
        companions: Mutex::new(Vec::new()),
        decodes: Mutex::new(Vec::new()),
        listed: Mutex::new(BTreeSet::new()),
    });
    hubs.insert(call.to_string(), HubHandle { commands: commands.clone(), shared: shared.clone() });
    drop(hubs);
    let state = HubState {
        calls: calls.clone(),
        room: room.to_string(),
        call: call.to_string(),
        me: mesh.me.hex(),
        shared,
        commands,
        signed: media_context(&mesh.config.software),
        names: BTreeMap::new(),
        seats: BTreeMap::new(),
        numbers: HashMap::new(),
        participants: Vec::new(),
        companions: Vec::new(),
        peers: BTreeMap::new(),
        senders: Vec::new(),
        dialing: BTreeSet::new(),
        taken_up: BTreeSet::new(),
        unreachable: BTreeSet::new(),
        carries: BTreeMap::new(),
        next_generation: 0,
        pictures: PICTURES_START,
        links_told: 0,
        shares: HashMap::new(),
        grants: HashMap::new(),
        asked: HashMap::new(),
        controlling: HashMap::new(),
        sealer: new_sealer(),
        forward: None,
        forward_dialing: false,
        route_changed: false,
        large: BTreeMap::new(),
        unopened: HashSet::new(),
    };
    // What else the mesh sends is kept small while this computer is in a call.
    mesh.spare_line(true);
    state.happened(Event::Opened);
    tokio::spawn(run_hub(state, receiver));
}
