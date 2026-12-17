//! Who this computer is connected to.
//!
//! A computer is not connected to every member: it keeps a few **neighbours** ([`NEAR`]) that pass
//! news on ([`crate::news`]), the changes of the membership log and packets for each other
//! ([`crate::passing`]), and it dials any other member when it needs it and lets that connection go
//! once nothing used it for [`IDLE`]. What a computer spends to be in the network does not depend on
//! how many members there are.
//!
//! **Choosing neighbours** ([`Mesh::look_for_neighbours`]), among the members that are there: two
//! computers that are always on ([`Mesh::set_server`]), one on the same network, one that anyone can
//! dial, the rest by lot, of two the steadier. The lot is what holds the network together: every
//! member is a few steps from every other, and no set of computers that close at the same time
//! leaves a part on its own. Both ends agree (`mesh.near`); one that has as many as it can take
//! answers with the contacts of others instead.
//!
//! **What is remembered** ([`Remembered`]) of up to [`MOST_REMEMBERED`] members, the ones anyone can
//! dial first: how they were reached, at which hours of the day they were there, how often a
//! connection to them broke and how far they are. It comes from this computer's own connections,
//! fades, stays here and is told to nobody. It says whom to dial first when this computer starts
//! and knows of nobody yet, and whom to prefer.
//!
//! **Members that are away.** The list of members only ever grows, and nobody can know that a
//! computer will never come back. A dial nobody answers is not free (about 12 KB through the relay
//! and as much for each address), so what is spent on them does not depend on how many they are:
//! while this computer knows of nobody that is there, [`FRESH`] dials may go unanswered at once and
//! then one every [`MISS_EVERY`]; once it has a neighbour, one every [`HEAL_EVERY`], so two parts of
//! the network that lost each other find each other again. A member that comes back dials by itself,
//! and its contact says so to everyone.

use crate::host::Ctx;
use crate::news::{CONTACT, CONTACT_AGAIN, CONTACT_TTL, Carried};
use crate::service::{Mesh, lock};
use crate::store::{KNOWN_SETTING, Write};
use futures_util::future::BoxFuture;
use cortex_protocol::contracts::mesh::{Card, Contact, offers};
use cortex_protocol::contracts::now_ms;
use cortex_protocol::{RpcError, codes};
use iroh::endpoint::{Connection, ConnectionError};
use iroh::{EndpointAddr, EndpointId, TransportAddr};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Neighbours a computer looks for, how many of them always on, and how many a computer that is
/// always on looks for among its like.
const NEAR: usize = 6;
const NEAR_SERVERS: usize = 2;
const NEAR_AS_SERVER: usize = 8;
/// Neighbours a computer takes: one on its battery, any other, one that is always on.
const MOST_ON_BATTERY: usize = 8;
const MOST: usize = 64;
const MOST_AS_SERVER: usize = 400;
/// The contacts a computer that takes no more gives instead.
const OTHERS: usize = 8;
/// How long a connection made for one use is kept after it.
const IDLE: Duration = Duration::from_secs(120);

/// Unanswered dials that may go out at once when this computer starts, wakes or changes network.
const FRESH: u32 = 16;
/// How long after such a start the next one may spend as much again: a network that comes and goes
/// every minute does not start from the beginning each time.
const FRESH_AGAIN: Duration = Duration::from_secs(120);
/// After that, one unanswered dial is allowed this often while this computer has no neighbour, and
/// this often while it has.
const MISS_EVERY: Duration = Duration::from_secs(30);
const HEAL_EVERY: Duration = Duration::from_secs(300);
/// How long a member that did not answer is left alone, to begin with, and at most.
const FIRST_PAUSE: Duration = Duration::from_secs(15);
const LONGEST_PAUSE: Duration = Duration::from_secs(600);
/// How long a member has to answer whether it becomes a neighbour.
const ANSWER: Duration = Duration::from_secs(10);

/// Members remembered, how often that is stored at most, and how long a computer counts as one
/// anyone can dial after the last time somebody did.
const MOST_REMEMBERED: usize = 400;
const STORE_EVERY: Duration = Duration::from_secs(600);
const OPEN_FOR: Duration = Duration::from_secs(7 * 24 * 3600);
/// Neighbours a contact names that pass packets on.
const MOST_VIA: usize = 3;
/// The longest a neighbour waits before it says a member is lost, so that the first one to say it
/// spares the others.
const LOST_WITHIN_MS: u64 = 3000;

/// How much a connection is used: the streams open on it, and when the last one ended.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    open: AtomicU32,
    last_ms: AtomicU64,
}

/// A use of a connection: it is not let go while this is held.
#[derive(Debug)]
pub struct InUse(Arc<Uses>);

impl InUse {
    pub(crate) fn of(uses: &Arc<Uses>) -> InUse {
        uses.open.fetch_add(1, Ordering::SeqCst);
        InUse(uses.clone())
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.last_ms.store(now_ms(), Ordering::SeqCst);
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A connection with a member.
pub(crate) struct Link {
    pub connection: Connection,
    /// This computer dialed it, and lets it go when it is over.
    dialed: bool,
    /// The two are neighbours.
    pub near: bool,
    pub uses: Arc<Uses>,
}

impl Link {
    fn over(&self, now: u64) -> bool {
        self.dialed && !self.near && self.uses.open.load(Ordering::SeqCst) == 0 && now.saturating_sub(self.uses.last_ms.load(Ordering::SeqCst)) > IDLE.as_millis() as u64
    }
}

/// A member that did not answer: when it may be dialed again, and how long it was left alone.
struct Pause {
    until: Instant,
    long: Duration,
}

/// What this computer knows of a member from its own connections.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Remembered {
    contact: Contact,
    /// When it was last heard of.
    heard_ms: u64,
    /// For each hour of the day, how often it was there, in percent.
    #[serde(default)]
    hours: Vec<u8>,
    /// Connections that broke, fading.
    #[serde(default)]
    losses: f32,
    #[serde(default)]
    rtt_ms: u32,
}

impl Remembered {
    fn of(contact: Contact) -> Remembered {
        let there = if contact.server.is_empty() { 50 } else { 95 };
        Remembered { contact, heard_ms: now_ms(), hours: vec![there; 24], losses: 0.0, rtt_ms: 0 }
    }

    /// How much it can be counted on at this hour.
    fn steady(&self, hour: usize) -> f32 {
        f32::from(self.hours.get(hour).copied().unwrap_or(50)) - 10.0 * self.losses.min(5.0) - (self.rtt_ms as f32 / 20.0).min(20.0)
    }

    /// Worth its place before others.
    fn rank(&self) -> (bool, u64) {
        (self.contact.open || !self.contact.server.is_empty(), self.heard_ms)
    }
}

fn hour_of(ms: u64) -> usize {
    (ms / 3_600_000 % 24) as usize
}

/// What choosing neighbours goes by (see the module).
pub(crate) struct Neighbours {
    memory: HashMap<String, Remembered>,
    paused: HashMap<String, Pause>,
    /// Dials under way; whoever needs the member too waits for the end.
    dialing: HashMap<String, watch::Receiver<()>>,
    /// The members being made neighbours.
    seeking: HashSet<String>,
    /// The members heard on the local network now.
    around: HashSet<String>,
    /// The members dialed since this computer started: what reaches it from them proves nothing.
    dialed: HashSet<String>,
    /// The members whose proof of being always on the app accepted, with the proof.
    servers: HashMap<String, String>,
    /// Unanswered dials allowed now, when the last one was added, and the last fresh start.
    left: u32,
    added: Instant,
    fresh: Option<Instant>,
    /// Whether the next member that is away is the one tried longest ago, not the best one.
    oldest: bool,
    /// When a computer this one never dialed last reached it directly.
    opened_ms: u64,
    said: Option<(Contact, Instant)>,
    /// The hour (since 1970) the memory was last brought up to date in.
    sampled: u64,
    changed: bool,
    stored: Instant,
}

impl Default for Neighbours {
    fn default() -> Neighbours {
        let now = Instant::now();
        Neighbours {
            memory: HashMap::new(),
            paused: HashMap::new(),
            dialing: HashMap::new(),
            seeking: HashSet::new(),
            around: HashSet::new(),
            dialed: HashSet::new(),
            servers: HashMap::new(),
            left: FRESH,
            added: now,
            fresh: None,
            oldest: false,
            opened_ms: 0,
            said: None,
            sampled: 0,
            changed: false,
            stored: now,
        }
    }
}

impl Neighbours {
    /// The unanswered dials the time since the last look allows.
    fn refill(&mut self, every: Duration) {
        let now = Instant::now();
        let more = (now.duration_since(self.added).as_secs() / every.as_secs()) as u32;
        if more > 0 {
            self.added = now;
            self.left = self.left.saturating_add(more).min(FRESH);
        }
    }

    fn may_dial(&self, node: &str) -> bool {
        self.paused.get(node).is_none_or(|pause| pause.until <= Instant::now())
    }

    fn pause(&mut self, node: &str) {
        let long = self.paused.get(node).map_or(FIRST_PAUSE, |pause| (pause.long * 2).min(LONGEST_PAUSE));
        self.paused.insert(node.to_owned(), Pause { until: Instant::now() + long, long });
    }

    /// Remember a member as its contact says, in the place of the least useful one when there is
    /// no room.
    fn remember(&mut self, node: &str, contact: Contact) {
        self.changed = true;
        if let Some(known) = self.memory.get_mut(node) {
            known.contact = contact;
            known.heard_ms = now_ms();
            return;
        }
        let new = Remembered::of(contact);
        if self.memory.len() >= MOST_REMEMBERED {
            let Some((least, rank)) = self.memory.iter().map(|(node, known)| (node.clone(), known.rank())).min_by_key(|(_, rank)| *rank) else { return };
            if !new.rank().0 && rank.0 {
                return;
            }
            self.memory.remove(&least);
        }
        self.memory.insert(node.to_owned(), new);
    }
}

/// Take one out by lot.
fn draw<T>(from: &mut Vec<T>) -> Option<T> {
    (!from.is_empty()).then(|| from.swap_remove(rand::random_range(0..from.len())))
}

fn ips(contact: &Contact) -> impl Iterator<Item = SocketAddr> + '_ {
    contact.ips.iter().filter_map(|addr| addr.parse().ok())
}

/// Whether two computers are behind the same public address: on one network.
fn same_network(a: &Contact, b: &Contact) -> bool {
    let public: HashSet<std::net::IpAddr> = ips(a).map(|addr| addr.ip()).filter(|ip| !crate::net::is_local_network(ip)).collect();
    ips(b).any(|addr| public.contains(&addr.ip()))
}

impl Mesh {
    // --- connections -----------------------------------------------------------------------------

    pub fn connection(&self, node: &str) -> Option<Connection> {
        lock(&self.links).get(node).map(|link| link.connection.clone())
    }

    /// The connections that stand now: the neighbours, and whoever was needed a moment ago. Whether
    /// a member is there is another question ([`Mesh::online`]).
    pub fn connections(&self) -> HashMap<String, Connection> {
        lock(&self.links).iter().map(|(node, link)| (node.clone(), link.connection.clone())).collect()
    }

    /// The neighbours, and the apps of this network on this computer.
    pub(crate) fn neighbours(&self) -> Vec<String> {
        lock(&self.links).iter().filter(|(_, link)| link.near).map(|(node, _)| node.clone()).collect()
    }

    /// A connection came up, dialed here or by the member. A second one with the same member (both
    /// dialed at once) takes the place of the first, which goes once nothing uses it.
    pub(crate) fn connected(&self, node: &str, connection: Connection, dialed: bool) -> Arc<Uses> {
        let uses = Arc::new(Uses { open: AtomicU32::new(0), last_ms: AtomicU64::new(now_ms()) });
        {
            let mut links = lock(&self.links);
            let near = links.get(node).is_some_and(|before| before.near);
            let before = links.insert(node.to_owned(), Link { connection, dialed, near, uses: uses.clone() });
            lock(&self.parting).extend(before.map(|before| (node.to_owned(), Link { near: false, ..before })));
        }
        {
            let mut state = lock(&self.near);
            state.paused.remove(node);
            if let Some(known) = state.memory.get_mut(node) {
                known.heard_ms = now_ms();
                state.changed = true;
            }
        }
        self.refresh_ways();
        self.models_changed();
        self.notify("peers");
        uses
    }

    pub(crate) fn disconnected(self: &Arc<Self>, node: &str, connection: &Connection) {
        let gone = {
            let mut links = lock(&self.links);
            let mut parting = lock(&self.parting);
            parting.retain(|(_, link)| link.connection.stable_id() != connection.stable_id());
            if links.get(node).is_none_or(|current| current.connection.stable_id() != connection.stable_id()) {
                return;
            }
            let Some(gone) = links.remove(node) else { return };
            // The other of two connections made at once still stands: it goes on.
            if let Some(at) = parting.iter().position(|(other, link)| other == node && link.connection.close_reason().is_none()) {
                let (_, other) = parting.swap_remove(at);
                links.insert(node.to_owned(), Link { near: gone.near, ..other });
                return;
            }
            gone
        };
        let broke = matches!(connection.close_reason(), Some(ConnectionError::TimedOut | ConnectionError::Reset));
        let refused = matches!(connection.close_reason(), Some(ConnectionError::ApplicationClosed(_)));
        {
            let mut state = lock(&self.near);
            if let Some(known) = state.memory.get_mut(node) {
                known.heard_ms = now_ms();
                known.losses += if broke { 1.0 } else { 0.0 };
                state.changed = true;
            }
            if refused && gone.dialed {
                state.pause(node);
            }
        }
        self.gone(node);
        self.refresh_ways();
        if gone.near {
            if broke {
                let (mesh, node) = (self.clone(), node.to_owned());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(rand::random_range(0..LOST_WITHIN_MS))).await;
                    if mesh.connection(&node).is_none() {
                        mesh.say_lost(&node);
                    }
                });
            }
            self.announce(false);
            self.look_for_neighbours();
        }
    }

    /// Let the connections go that were made for a use that is over.
    pub(crate) fn let_go(self: &Arc<Self>) {
        let now = now_ms();
        let over: Vec<(String, Connection)> = {
            let links = lock(&self.links);
            let parting = lock(&self.parting);
            links
                .iter()
                .filter(|(node, link)| link.over(now) && !self.is_local(node))
                .chain(parting.iter().filter(|(_, link)| link.over(now)).map(|(node, link)| (node, link)))
                .map(|(node, link)| (node.clone(), link.connection.clone()))
                .collect()
        };
        for (node, connection) in over {
            let (_, rtt) = Self::path_of(&connection);
            if let Some(known) = lock(&self.near).memory.get_mut(&node).filter(|_| rtt > 0) {
                known.rtt_ms = rtt;
            }
            connection.close(8u32.into(), b"not needed now");
            self.disconnected(&node, &connection);
        }
    }

    /// The direct connections, over which packets are passed on.
    pub(crate) fn refresh_ways(&self) {
        let direct: Vec<Connection> = lock(&self.links).values().filter(|link| matches!(Self::path_of(&link.connection).0.as_str(), "lan" | "direct")).map(|link| link.connection.clone()).collect();
        self.passing.set_ways(direct.into_iter());
    }

    // --- reaching one member -----------------------------------------------------------------------

    pub(crate) fn unreachable(&self, node: &str) -> RpcError {
        let name = self.member(node).map(|member| member.name).unwrap_or_else(|| "The computer".to_owned());
        RpcError::new(codes::UNAVAILABLE, format!("{name} is not reachable now")).retryable()
    }

    /// The connection with a member for one use, dialed when there is none: it stands at least as
    /// long as the use is held.
    pub(crate) async fn reach(&self, node: &str) -> Result<(Connection, InUse), RpcError> {
        if let Some(found) = self.in_use(node) {
            return Ok(found);
        }
        let Some(mesh) = self.arc() else { return Err(self.unreachable(node)) };
        if !self.online(node) {
            return Err(self.unreachable(node));
        }
        mesh.connect(node).await;
        self.in_use(node).ok_or_else(|| self.unreachable(node))
    }

    /// The connection with a member that stands now, for one use.
    pub(crate) fn in_use(&self, node: &str) -> Option<(Connection, InUse)> {
        lock(&self.links).get(node).filter(|link| link.connection.close_reason().is_none()).map(|link| (link.connection.clone(), InUse::of(&link.uses)))
    }

    /// Dial a member unless somebody is at it already, then wait for that; a member that just did
    /// not answer is left alone for a while. The dial goes on when nobody waits for it any more.
    pub(crate) fn connect<'a>(self: &'a Arc<Self>, node: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            if self.in_use(node).is_some() {
                return true;
            }
            let mut under_way = {
                let mut state = lock(&self.near);
                if let Some(under_way) = state.dialing.get(node) {
                    under_way.clone()
                } else if !state.may_dial(node) {
                    return false;
                } else {
                    let (turn, under_way) = watch::channel(());
                    state.dialing.insert(node.to_owned(), under_way.clone());
                    state.dialed.insert(node.to_owned());
                    let (mesh, node) = (self.clone(), node.to_owned());
                    tokio::spawn(async move {
                        // A member that dialed this computer meanwhile is connected too.
                        let reached = mesh.dial(&node).await || mesh.connection(&node).is_some();
                        let mut state = lock(&mesh.near);
                        state.dialing.remove(&node);
                        if !reached {
                            state.pause(&node);
                        }
                        drop(turn);
                    });
                    under_way
                }
            };
            // The end of the dial closes the channel.
            let _ = under_way.changed().await;
            self.connection(node).is_some()
        })
    }

    /// Where a member is dialed: an app on this computer at its own addresses; else as its contact
    /// says (the last one heard, the one remembered, or the address in the log), through the relays
    /// of this computer and through the neighbours that pass packets on to it.
    pub(crate) async fn address_of(self: &Arc<Self>, node: &str) -> Option<EndpointAddr> {
        let id = node.parse::<EndpointId>().ok()?;
        if let Some(app) = lock(&self.local).get(node) {
            return Some(EndpointAddr::from_parts(id, app.addrs.iter().filter_map(|addr| addr.parse().ok()).map(TransportAddr::Ip)));
        }
        let Some(contact) = self.last_contact(node) else {
            let logged = self.member(node).and_then(|member| serde_json::from_str::<EndpointAddr>(member.addrs.first()?).ok()).filter(|addr| addr.id == id);
            return Some(self.reachable(logged.unwrap_or_else(|| EndpointAddr::new(id))));
        };
        let relays = contact.relays.iter().filter_map(|url| url.parse().ok()).map(TransportAddr::Relay);
        let mut addrs: Vec<TransportAddr> = ips(&contact).map(TransportAddr::Ip).chain(relays).collect();
        if !contact.open && !same_network(&contact, &self.my_contact()) {
            for passer in self.ways_to(&contact).await {
                addrs.push(crate::passing::way(&passer, &id));
            }
        }
        Some(self.reachable(EndpointAddr::from_parts(id, addrs)))
    }

    /// The last contact heard of a member, or the one remembered.
    fn last_contact(&self, node: &str) -> Option<Contact> {
        self.contact(node).or_else(|| lock(&self.near).memory.get(node).map(|known| known.contact.clone()))
    }

    /// Connect to a member by contacts the app kept itself, before this mesh has read its
    /// membership: what the app keeps may be locked until a member helps to open it. `contacts` are
    /// the member's own and those of the members that pass packets on to it. The connection proves
    /// the member's key; whether this computer may ask it anything is the member's to judge. False
    /// when it is not reachable now.
    pub async fn reach_by(self: &Arc<Self>, node: &str, contacts: &HashMap<String, Contact>) -> bool {
        {
            let mut state = lock(&self.near);
            for (known, contact) in contacts {
                state.memory.entry(known.clone()).or_insert_with(|| Remembered::of(contact.clone()));
            }
        }
        self.connect(node).await
    }

    /// The members this computer has a direct connection with that pass packets on to the one of
    /// `contact`; one of them is dialed when there is none.
    async fn ways_to(self: &Arc<Self>, contact: &Contact) -> Vec<EndpointId> {
        let me = self.me.hex();
        let via: Vec<(&String, EndpointId)> = contact.via.iter().filter(|node| **node != me && (!self.loaded() || self.in_log(node))).filter_map(|node| Some((node, node.parse().ok()?))).collect();
        let known: Vec<EndpointId> = via.iter().map(|(_, id)| *id).filter(|id| self.passing.leads_to(id)).collect();
        if !known.is_empty() {
            return known;
        }
        for (node, id) in via {
            // Anyone can dial it, so dialing it asks for no way in turn.
            if self.last_contact(node).is_some_and(|contact| contact.open) && self.connect(node).await {
                self.refresh_ways();
                if self.passing.leads_to(&id) {
                    return vec![id];
                }
            }
        }
        Vec::new()
    }

    // --- neighbours --------------------------------------------------------------------------------

    /// Start again: this computer started, woke, changed network or joined one.
    pub fn start_over(self: &Arc<Self>) {
        {
            let now = Instant::now();
            let mut state = lock(&self.near);
            state.paused.clear();
            if state.fresh.is_none_or(|at| now.duration_since(at) >= FRESH_AGAIN) {
                state.fresh = Some(now);
                state.left = FRESH;
            }
            // Whoever just joined is dialed whatever was spent.
            state.left = state.left.max(1);
        }
        self.announce(true);
        self.look_for_neighbours();
    }

    /// Dial the apps on this computer, and the members to be neighbours with, while there are fewer
    /// than there should be (see the module). Every round, and whenever a connection or the
    /// contacts changed.
    pub(crate) fn look_for_neighbours(self: &Arc<Self>) {
        if self.endpoint.get().is_none() {
            return;
        }
        let linked: HashMap<String, (bool, bool)> = lock(&self.links).iter().map(|(node, link)| (node.clone(), (link.near, Self::path_of(&link.connection).0 == "lan"))).collect();
        let apps: Vec<String> = lock(&self.local).keys().filter(|node| !linked.contains_key(*node)).cloned().collect();
        let me = self.me.hex();
        let mut chosen = if self.loaded() && self.in_log(&me) && self.members().len() > 1 { self.choose(&me, &linked) } else { Vec::new() };
        {
            let mut state = lock(&self.near);
            chosen.extend(apps.into_iter().filter(|node| state.may_dial(node)));
            chosen.retain(|node| state.seeking.insert(node.clone()));
        }
        for node in chosen {
            let mesh = self.clone();
            tokio::spawn(async move {
                let reached = mesh.connect(&node).await;
                if reached && mesh.in_log(&node) {
                    mesh.become_near(&node).await;
                } else if reached {
                    mesh.push_card_to(&node).await;
                }
                lock(&mesh.near).seeking.remove(&node);
                mesh.look_for_neighbours();
            });
        }
    }

    /// Whom to dial to be neighbours with; `linked`: the members connected now, each with whether it
    /// is a neighbour and on the local network.
    fn choose(&self, me: &str, linked: &HashMap<String, (bool, bool)>) -> Vec<String> {
        let mine = self.my_contact();
        let goal = if mine.server.is_empty() { NEAR } else { NEAR_AS_SERVER };
        let local: HashSet<String> = lock(&self.local).keys().cloned().collect();
        let mut state = lock(&self.near);
        // The neighbours, and the ones being asked.
        let mut near: HashSet<String> = linked.iter().filter(|(_, (near, _))| *near).map(|(node, _)| node.clone()).collect();
        let standing = near.iter().any(|node| !local.contains(node));
        near.extend(state.seeking.iter().cloned());
        near.retain(|node| !local.contains(node));
        let before = near.len();
        let servers = near.iter().filter(|node| state.servers.contains_key(*node)).count();
        if before >= goal && servers >= NEAR_SERVERS.min(state.servers.len()) {
            return Vec::new();
        }
        let free = |node: &str| node != me && !near.contains(node) && !local.contains(node) && state.may_dial(node);
        let (mut always_on, mut beside, mut open, mut others) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut has_beside, mut has_open) = (false, false);
        self.read_contacts(|contacts| {
            for (node, contact) in contacts {
                let is_beside = state.around.contains(node) || linked.get(node).is_some_and(|(_, lan)| *lan) || same_network(&mine, contact);
                if near.contains(node) {
                    has_beside |= is_beside;
                    has_open |= contact.open;
                } else if free(node) {
                    if state.servers.contains_key(node) {
                        always_on.push(node.clone());
                    } else if is_beside {
                        beside.push(node.clone());
                    } else if contact.open {
                        open.push(node.clone());
                    } else {
                        others.push(node.clone());
                    }
                }
            }
        });
        // A member connected already whose contact is not known yet (the one that let this computer
        // in), and computers side by side without an internet connection, which hear each other on
        // the local network before any contact reached them.
        let heard: HashSet<&String> = beside.iter().chain(&always_on).chain(&open).chain(&others).collect();
        let only_around: Vec<String> = linked.keys().chain(&state.around).filter(|node| free(node) && !heard.contains(node) && self.in_log(node)).cloned().collect::<HashSet<_>>().into_iter().collect();
        beside.extend(only_around);
        let mut chosen: Vec<String> = Vec::new();
        for _ in servers..if mine.server.is_empty() { NEAR_SERVERS } else { NEAR_AS_SERVER } {
            chosen.extend(draw(&mut always_on));
        }
        let room = |chosen: &Vec<String>| before + chosen.len() < goal;
        if !has_beside && room(&chosen) {
            chosen.extend(draw(&mut beside));
        }
        if !has_open && room(&chosen) {
            chosen.extend(draw(&mut open));
        }
        let mut rest = [beside, open, others, if mine.server.is_empty() { always_on } else { Vec::new() }].concat();
        let hour = hour_of(now_ms());
        while room(&chosen) {
            let Some(one) = draw(&mut rest) else { break };
            // Of two drawn the steadier; the other stays to be drawn again.
            let steady = |node: &String| state.memory.get(node).map_or(0.0, |known| known.steady(hour));
            match draw(&mut rest) {
                Some(other) if steady(&other) > steady(&one) => {
                    chosen.push(other);
                    rest.push(one);
                }
                Some(other) => {
                    chosen.push(one);
                    rest.push(other);
                }
                None => chosen.push(one),
            }
        }
        if room(&chosen) {
            let most = goal - before - chosen.len();
            state.refill(if standing { HEAL_EVERY } else { MISS_EVERY });
            if standing {
                // The others are known of: what is left is the chance that a part of the network is
                // on its own.
                state.left = state.left.min(1);
            }
            if !(standing && self.spared.load(Ordering::SeqCst) > 0) {
                let away = self.away(&mut state, me, &near, &local, &chosen, most);
                chosen.extend(away);
            }
        }
        chosen
    }

    /// Members nobody said are there, to be dialed all the same, each taken off what may go
    /// unanswered: the steadiest of the remembered ones that anyone can dial first, then the ones
    /// heard last; every other one is the one tried longest ago, so none is left out for good.
    fn away(&self, state: &mut Neighbours, me: &str, near: &HashSet<String>, local: &HashSet<String>, chosen: &[String], most: usize) -> Vec<String> {
        if state.left == 0 {
            return Vec::new();
        }
        let hour = hour_of(now_ms());
        let members = self.members();
        let mut away: Vec<(&String, u64)> = members
            .iter()
            .filter(|(node, _)| node.as_str() != me && !near.contains(*node) && !local.contains(*node) && !chosen.contains(node) && state.may_dial(node))
            .map(|(node, member)| (node, member.added_ms))
            .collect();
        away.sort_by_cached_key(|(node, added)| match state.memory.get(*node) {
            Some(known) => (known.rank().0, known.steady(hour) as i64, known.heard_ms),
            None => (false, i64::MIN, *added),
        });
        let mut taken = Vec::new();
        while state.left > 0 && taken.len() < most && !away.is_empty() {
            // At a fresh start the best ones only.
            state.oldest = !state.paused.is_empty() && !state.oldest;
            let at = if state.oldest {
                // Never dialed since the start comes before every pause that is over.
                (0..away.len()).min_by_key(|at| state.paused.get(away[*at].0).map(|pause| pause.until)).unwrap_or(0)
            } else {
                away.len() - 1
            };
            state.left -= 1;
            taken.push(away.remove(at).0.clone());
        }
        taken
    }

    /// Become neighbours with a connected member: first what each knows of who is a member, then,
    /// when it agrees, the news and the cards.
    async fn become_near(self: &Arc<Self>, node: &str) {
        self.compare_log(node).await;
        let Ok(Ok(answer)) = tokio::time::timeout(ANSWER, self.call_connected(node, "mesh.near", json!({}), None, CancellationToken::new())).await else {
            lock(&self.near).pause(node);
            return;
        };
        if answer["near"] != json!(true) {
            // It takes no more: it is left alone for a while, and others it knows are tried.
            lock(&self.near).pause(node);
            self.news_received(node, serde_json::from_value(answer["contacts"].clone()).unwrap_or_default());
            return;
        }
        self.now_near(node);
        self.compare_news(node).await;
        self.push_card_to(node).await;
    }

    fn now_near(self: &Arc<Self>, node: &str) {
        if let Some(link) = lock(&self.links).get_mut(node) {
            link.near = true;
        }
        self.refresh_ways();
        self.announce(false);
    }

    /// A connected member asks to be a neighbour (`mesh.near`).
    pub(crate) fn near_asked(self: &Arc<Self>, node: &str) -> Value {
        let mine = self.my_contact();
        let most = if !mine.server.is_empty() {
            MOST_AS_SERVER
        } else if self.on_mains() {
            MOST
        } else {
            MOST_ON_BATTERY
        };
        let held = self.neighbours().into_iter().filter(|other| other != node && !self.is_local(other)).count();
        if held >= most && !self.is_local(node) && !lock(&self.near).servers.contains_key(node) {
            let mut there: Vec<String> = self.online_nodes().into_iter().filter(|other| other != node).collect();
            let some: Vec<String> = std::iter::from_fn(|| draw(&mut there)).take(OTHERS).collect();
            return json!({ "near": false, "contacts": self.contacts_of(&some) });
        }
        self.now_near(node);
        // It compared the logs before it asked.
        self.compared.send_replace(true);
        let (mesh, node) = (self.clone(), node.to_owned());
        tokio::spawn(async move { mesh.push_card_to(&node).await });
        json!({ "near": true })
    }

    /// The neighbours of this computer were looked at on the local network: `node` is there, or no
    /// longer.
    pub(crate) fn around(self: &Arc<Self>, node: String, there: bool) {
        let changed = {
            let mut state = lock(&self.near);
            if there { state.around.insert(node) } else { state.around.remove(&node) }
        };
        if changed && there {
            self.look_for_neighbours();
        }
    }

    /// Sort members by how near they are: the ones on this network, then by the round trip last
    /// measured, the ones never reached in an order of their own for each call, so that a large
    /// network does not ask the same few.
    pub(crate) fn nearest_first(&self, nodes: &mut [String]) {
        let mine = self.my_contact();
        let beside: HashSet<String> = self.read_contacts(|contacts| contacts.filter(|(_, contact)| same_network(&mine, contact)).map(|(node, _)| node.clone()).collect());
        let state = lock(&self.near);
        nodes.sort_by_cached_key(|node| {
            let far = state.memory.get(node).map(|known| known.rtt_ms).filter(|rtt| *rtt > 0).unwrap_or(u32::MAX);
            (!(beside.contains(node) || state.around.contains(node)), far, rand::random::<u32>())
        });
    }

    // --- this computer's contact -------------------------------------------------------------------

    /// This computer is always on (the app's setting), as `proof` shows the other members
    /// ([`crate::Host::server_stands`]); `None`: it is an ordinary one.
    pub fn set_server(self: &Arc<Self>, proof: Option<String>) {
        let proof = proof.unwrap_or_default();
        if std::mem::replace(&mut *lock(&self.server), proof.clone()) != proof {
            self.announce(false);
            self.look_for_neighbours();
        }
    }

    /// Whether a member is always on, as it says and the app accepted.
    pub fn is_server(&self, node: &str) -> bool {
        if node == self.me.hex() { !lock(&self.server).is_empty() } else { lock(&self.near).servers.contains_key(node) }
    }

    /// The app looks again at the proofs it did not accept: it may know the person who gave one by
    /// now.
    pub(crate) fn look_at_servers(&self) {
        let Some(ctx) = self.ctx.get() else { return };
        let said: Vec<(String, String)> = self.read_contacts(|contacts| contacts.filter(|(_, contact)| !contact.server.is_empty()).map(|(node, contact)| (node.clone(), contact.server.clone())).collect());
        for (node, proof) in said {
            self.server_said(ctx, &node, proof);
        }
    }

    fn server_said(&self, ctx: &Ctx, node: &str, proof: String) {
        if lock(&self.near).servers.get(node) == Some(&proof) {
            return;
        }
        let stands = !proof.is_empty() && ctx.server_stands(node, &proof);
        let mut state = lock(&self.near);
        if stands {
            state.servers.insert(node.to_owned(), proof);
        } else {
            state.servers.remove(node);
        }
    }

    /// A member said its contact: it can be dialed again, and is remembered.
    pub(crate) fn contact_heard(&self, node: &str) {
        let Some(contact) = self.contact(node) else { return };
        if let Some(ctx) = self.ctx.get() {
            self.server_said(ctx, node, contact.server.clone());
        }
        let mut state = lock(&self.near);
        state.paused.remove(node);
        state.remember(node, contact);
    }

    /// A member reached this computer: directly, though it was never dialed from here, when anyone
    /// can dial this computer.
    pub(crate) fn reached_by(&self, node: &str, connection: &Connection) {
        let directly = connection.paths().iter().all(|path| matches!(path.remote_addr(), TransportAddr::Ip(addr) if !crate::net::is_local_network(&addr.ip())));
        let mut state = lock(&self.near);
        if directly && !state.dialed.contains(node) {
            state.opened_ms = now_ms();
        }
    }

    /// This computer's contact as it is now.
    pub(crate) fn my_contact(&self) -> Contact {
        let (mut ips, mut relays) = (Vec::new(), Vec::new());
        for addr in self.my_addr().into_iter().flat_map(|addr| addr.addrs) {
            match addr {
                TransportAddr::Ip(addr) => ips.push(addr.to_string()),
                TransportAddr::Relay(url) => relays.push(url.to_string()),
                _ => {}
            }
        }
        let opened_ms = lock(&self.near).opened_ms;
        let open = opened_ms > 0 && now_ms().saturating_sub(opened_ms) < OPEN_FOR.as_millis() as u64;
        let via = if open {
            Vec::new()
        } else {
            let near: Vec<(String, Connection)> = lock(&self.links).iter().filter(|(_, link)| link.near).map(|(node, link)| (node.clone(), link.connection.clone())).collect();
            near.into_iter()
                .filter(|(node, connection)| !self.is_local(node) && matches!(Self::path_of(connection).0.as_str(), "lan" | "direct") && self.contact(node).is_some_and(|contact| contact.open))
                .map(|(node, _)| node)
                .take(MOST_VIA)
                .collect()
        };
        Contact { ips, relays, open, server: lock(&self.server).clone(), via, software: self.config.software.clone(), offers: lock(&self.offers).clone() }
    }

    /// What this computer offers, as its card says, for its contact.
    pub(crate) fn offers_of(&self, card: &Card) -> Vec<String> {
        let mut said = offers_in(card);
        if self.lends() {
            let lent = self.config.lends.iter().flat_map(|lent| &lent.methods).filter_map(|method| method.split_once('.')).map(|(category, _)| category);
            said.extend(lent.filter(|category| card.plugins.iter().any(|plugin| plugin.active && plugin.category == *category)).map(|category| format!("{}{category}", offers::LENT)));
        }
        if self.shares_previews() {
            said.push(offers::PREVIEWS.to_owned());
        }
        said.sort();
        said.dedup();
        said
    }

    /// Say this computer's contact to the network: when it changed, when it would run out, or
    /// `again`.
    pub(crate) fn announce(&self, again: bool) {
        if !self.loaded() || self.endpoint.get().is_none() || !self.in_log(&self.me.hex()) || self.members().len() < 2 {
            return;
        }
        let contact = self.my_contact();
        {
            let mut state = lock(&self.near);
            let due = state.said.as_ref().is_none_or(|(said, at)| {
                // One neighbour that passes packets on is enough to be reached: a change of the
                // others is not worth telling everyone.
                let ways = said.via.iter().filter(|node| contact.via.contains(node)).count();
                let same = Contact { via: Vec::new(), ..said.clone() } == Contact { via: Vec::new(), ..contact.clone() };
                again || at.elapsed() >= CONTACT_AGAIN || !same || (ways < 2 && ways < contact.via.len() && said.via != contact.via)
            });
            if !due {
                return;
            }
            state.said = Some((contact.clone(), Instant::now()));
        }
        if let Err(error) = self.say(CONTACT, "", serde_json::to_string(&contact).unwrap_or_default(), CONTACT_TTL) {
            tracing::warn!(%error, "this computer's contact could not be said");
        }
    }

    /// This computer goes: the neighbours hear it, and pass it on.
    pub(crate) async fn say_goodbye(&self) {
        if lock(&self.near).said.take().is_none() || self.say(CONTACT, "", String::new(), CONTACT_TTL).is_err() {
            return;
        }
        let items: Vec<Carried> = self.contacts_of(&[self.me.hex()]);
        let nodes = self.neighbours();
        futures_util::future::join_all(nodes.iter().map(|node| self.send_news(node, items.clone()))).await;
    }

    // --- the memory --------------------------------------------------------------------------------

    /// Once an hour, while this computer is in touch with others: who of the remembered is there.
    pub(crate) fn sample_memory(&self) {
        let hour = now_ms() / 3_600_000;
        if lock(&self.near).sampled == hour || !self.neighbours().iter().any(|node| !self.is_local(node)) {
            return;
        }
        let there = self.online_nodes();
        let far: HashMap<String, u32> = self.connections().into_iter().map(|(node, connection)| (node, Self::path_of(&connection).1)).collect();
        let members = self.members();
        let mut state = lock(&self.near);
        state.sampled = hour;
        state.changed = true;
        state.memory.retain(|node, _| members.contains_key(node));
        for (node, known) in &mut state.memory {
            known.losses *= 0.9;
            if let Some(rtt) = far.get(node) {
                known.rtt_ms = *rtt;
            }
            if let Some(share) = known.hours.get_mut(hour as usize % 24) {
                *share = ((u16::from(*share) * 3 + if there.contains(node) { 100 } else { 0 }) / 4) as u8;
            }
        }
    }

    /// The memory of earlier runs, from the store.
    pub(crate) fn memory_loaded(&self, memory: HashMap<String, Remembered>) {
        lock(&self.near).memory.extend(memory);
    }

    /// Store the memory when it changed, not more often than every [`STORE_EVERY`].
    pub(crate) fn store_memory(&self) {
        if !self.loaded() {
            return;
        }
        let memory = {
            let mut state = lock(&self.near);
            if !state.changed || state.stored.elapsed() < STORE_EVERY {
                return;
            }
            state.changed = false;
            state.stored = Instant::now();
            json!(state.memory)
        };
        self.write(Write::Setting(KNOWN_SETTING, memory));
    }

    /// This computer is in a call from now on (`true`), or one of its calls ended (`false`): no
    /// member that is away is dialed meanwhile while it has a neighbour.
    pub fn spare_line(&self, spare: bool) {
        if spare {
            self.spared.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = self.spared.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |calls| calls.checked_sub(1));
        }
    }
}

/// What anyone can read on a card: the models it lends by tag, the services it shares, and that it
/// lists projects.
pub(crate) fn offers_in(card: &Card) -> Vec<String> {
    let mut said: Vec<String> = card.models.iter().flat_map(|model| &model.tags).map(|tag| format!("{}{tag}", offers::MODEL)).collect();
    said.extend(card.services.iter().map(|service| format!("{}{}", offers::SERVICE, service.service)));
    if !card.projects.is_empty() {
        said.push(offers::PROJECTS.to_owned());
    }
    said
}
