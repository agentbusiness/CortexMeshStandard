//! The mesh plugin's state and its `mesh@1` methods.

use crate::borrow::Borrow;
use crate::config::Config;
use crate::host::Ctx;
use crate::identity::Identity;
use crate::members::Log;
use crate::neighbours::{Link, Neighbours, offers_in};
use crate::news::News;
use crate::passing::Passing;
use crate::pairing::JoinerRecord;
use crate::store::{self, Write};
use cortex_local::apps::LocalApp;
use cortex_protocol::contracts::mesh::{
    AllowParams, CallParams, Card, Changed, ClaimParams, FileSendParams, GuestKeyParams, GuestsResult, ImagePushParams, LendParams, Member, MemberParams, MembersResult, MeshStatus, NameParams,
    NodeParams, PairCode, PairJoinParams, Peer, PeersParams, PeersResult, PlaceEndParams, ShareListParams, SharesResult, methods, topics,
};
use cortex_protocol::contracts::now_ms;
use cortex_protocol::{RpcError, codes, parse_params, to_value};
use iroh::Endpoint;
use iroh::protocol::Router;
use iroh_mdns_address_lookup::MdnsAddressLookup;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;

pub const PROVIDES: &[&str] = &[
    methods::STATUS,
    methods::PAIR_START,
    methods::PAIR_JOIN,
    methods::PAIR_CANCEL,
    methods::MEMBERS,
    methods::REVOKE,
    methods::LEAVE,
    methods::CARD,
    methods::PEERS,
    methods::CALL,
    methods::NAME,
    methods::LEND,
    methods::PLACE_END,
    methods::PROJECTS,
    methods::LINK,
    methods::CLAIM,
    methods::RELEASE,
    methods::RESERVE,
    methods::SERVICES,
    methods::SERVICE_CALL,
    methods::SHARE_SET,
    methods::SHARE_REVOKE,
    methods::SHARE_LIST,
    methods::PREVIEW_LIST,
    methods::PREVIEW_OPEN,
    methods::PREVIEW_CLOSE,
    methods::FOLLOW,
    methods::UNFOLLOW,
    methods::PRESENCE_SEND,
    methods::GUEST_INVITE,
    methods::GUEST_REVOKE,
    methods::GUEST_LIST,
    methods::SITE_PUBLISH,
    methods::SITE_UNPUBLISH,
    methods::IMAGE_PUSH,
    methods::FILE_SEND,
];
/// What the mesh hears of its app: every model event (a lent model's events reach the members
/// that hold it), the plugins' and projects' changes, and the knowledge that describes a project.
pub const SUBSCRIBES: &[&str] = &[
    "model.",
    cortex_protocol::contracts::frame::topics::PLUGIN_STATE,
    cortex_protocol::contracts::frame::topics::PLUGIN_SWAPPED,
    cortex_protocol::contracts::frame::topics::SESSION_CHANGED,
    cortex_protocol::contracts::frame::topics::PROJECT_CHANGED,
    cortex_protocol::contracts::frame::topics::PROJECT_DELETED,
    cortex_protocol::contracts::graph::topics::KNOWLEDGE_CHANGED,
];

/// An invitation lives this long; it is used once.
const PAIRING_WINDOW: Duration = Duration::from_secs(3600);
/// Attempts on one invitation, failed or under way, before the window closes by itself.
const PAIRING_ATTEMPTS: u32 = 3;
/// How long a card is reused before it is built again (a change of plugins, models or projects
/// builds it at once, [`Mesh::forget_card`]; the models' load is read on every use). Its slow
/// parts (data hashes, repositories, containers, languages) are real work on each build, and a
/// build that changed anything reaches every member: two minutes (seen: every app built its card
/// every 30 s and sent it to every other).
const CARD_TTL_MS: u64 = 120_000;
/// How long the card of a member that does not give it by itself is used before it is read again.
const CARD_FRESH: Duration = Duration::from_secs(60);
/// How many members' cards one `mesh.peers` reads at a time.
const CARDS_AT_ONCE: usize = 6;
/// How long the neighbours have to hear that this app closes.
const GOODBYE: Duration = Duration::from_secs(1);
/// How long a method that changes the membership waits for the log to be read from the store.
const LOAD_WAIT: Duration = Duration::from_secs(10);
/// The person's mesh options for this app (the app's `options`), read once at start.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The relays to use (`relays`); none: the app's declared ones ([`Config::relays`]). n0's
    /// public relays are never used.
    pub relays: Vec<String>,
    /// The share gateway's key (`[config] gateway`, `crate::gateway`); empty: none set up.
    pub gateway: String,
    /// Its address as an invitation's ticket (`[config] gateway_addr`); empty: found by its key.
    pub gateway_addr: String,
    /// The forwarded apps' proxy port (`[config] preview_port`); none: `crate::forward::PROXY_PORT`.
    pub preview_port: Option<u16>,
    /// An invitation this computer joins with by itself (`[config] join`): a server node, where
    /// nobody types into a window, is given it once by the person who installs it.
    pub join: String,
    /// Method prefixes the members that may work here may call on this computer as its own
    /// window would (`serve_members`, empty by default): a server node lists the prefixes of what
    /// the person's other computers may run there (`"<category>."`).
    pub serve_members: Vec<String>,
}

impl Options {
    /// The options as the app gives them; a missing or unreadable field is empty.
    pub fn from_value(value: &Value) -> Options {
        Options {
            relays: value.get("relays").and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),
            gateway: value.get("gateway").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
            gateway_addr: value.get("gateway_addr").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
            preview_port: value.get("preview_port").and_then(Value::as_u64).and_then(|port| u16::try_from(port).ok()).filter(|port| *port > 0),
            join: value.get("join").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
            serve_members: value
                .get("serve_members")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).map(|prefix| prefix.trim().to_owned()).filter(|prefix| prefix.ends_with('.') && prefix.len() > 1).collect())
                .unwrap_or_default(),
        }
    }
}

struct Pending {
    code: String,
    expires_ms: u64,
    invitation: String,
    /// Attempts that ended without a joiner admitted.
    attempts: u32,
    /// Attempts claimed whose exchange has not ended yet.
    in_flight: u32,
}

/// Where one member's subscription sends the events it hears: topic and data.
type EventTx = mpsc::UnboundedSender<(String, Value)>;

struct EventSub {
    node: String,
    prefixes: Vec<String>,
    /// A follower on another computer: it gets the events of what is shared with it.
    follow: bool,
    tx: EventTx,
}

/// Members by node, shared without copying.
type Members = Arc<BTreeMap<String, Member>>;

impl std::fmt::Debug for Mesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mesh").field("node", &self.me.hex()).finish()
    }
}

/// One app's place on the mesh: its key, the membership, its connections and everything it lends,
/// borrows and shares.
pub struct Mesh {
    /// The app's home folder (its mesh files and its frame's `run/` folder).
    pub home: PathBuf,
    pub me: Identity,
    /// What the app declared at start.
    pub config: Config,
    /// The methods besides the model's that members may call here, each to its declaration in
    /// [`Config::lends`]: a map, because every forwarded call asks it.
    lent: HashMap<String, usize>,
    /// The person's options, from the app once it is attached.
    pub options: Mutex<Options>,
    name: Mutex<String>,
    pub(crate) log: Mutex<Log>,
    /// The members with the apps on this machine among them, and the members it was made of.
    everyone: Mutex<Option<(Members, Members)>>,
    pub(crate) cards: Mutex<HashMap<String, Card>>,
    /// When each member's card was last taken in.
    carded: Mutex<HashMap<String, Instant>>,
    my_card: Mutex<Option<Card>>,
    /// What each connected member was last sent of this computer's card
    /// ([`crate::card::fingerprint`]): a card goes to a member only when it differs.
    pub(crate) sent_cards: Mutex<HashMap<String, String>>,
    /// The connections that stand ([`crate::neighbours`]), and the second ones of a pair that go once
    /// nothing uses them.
    pub(crate) links: Mutex<HashMap<String, Link>>,
    pub(crate) parting: Mutex<Vec<(String, Link)>>,
    /// What was last heard on each member's connection ([`crate::net::Heard`]), for
    /// [`Mesh::wake`] to tell a connection that went silent while this computer slept.
    pub(crate) heard: Mutex<HashMap<String, crate::net::Heard>>,
    /// What is known of the log the apps on this computer share ([`crate::machine`]).
    pub(crate) shared: Mutex<crate::machine::Shared>,
    /// Whom to be neighbours with, and what is remembered of members ([`crate::neighbours`]).
    pub(crate) near: Mutex<Neighbours>,
    /// What the members say to everyone ([`crate::news`]), and that some of it waits to go on.
    pub(crate) news: Mutex<News>,
    pub(crate) news_waiting: Notify,
    /// Contacts changed since the app was last told.
    pub(crate) contacts_changed: AtomicBool,
    /// The packets passed on for members ([`crate::passing`]).
    pub(crate) passing: Arc<Passing>,
    /// The proof that this computer is always on ([`Mesh::set_server`]); empty: it is not.
    pub(crate) server: Mutex<String>,
    /// What this computer's contact says it offers.
    pub(crate) offers: Mutex<Vec<String>>,
    /// This log was compared with another member's since this computer started or woke
    /// ([`crate::log_exchange`]).
    pub(crate) compared: watch::Sender<bool>,
    /// This mesh, for the work it starts in the background.
    pub(crate) itself: OnceLock<Weak<Mesh>>,
    /// The calls this computer is in ([`Mesh::spare_line`]).
    pub(crate) spared: std::sync::atomic::AtomicU32,
    pub endpoint: OnceLock<Endpoint>,
    pub router: OnceLock<Router>,
    pub mdns: OnceLock<MdnsAddressLookup>,
    /// The relays the endpoint was bound with ([`Mesh::relays_in_use`] at start): the only relays
    /// a dial may name ([`crate::net::own_relays_only`]).
    pub own_relays: OnceLock<Vec<iroh::RelayUrl>>,
    pub ctx: OnceLock<Ctx>,
    pairing: Mutex<Option<Pending>>,
    pub borrows: Mutex<HashMap<String, Borrow>>,
    /// This app's models another app on this computer runs for it now, by their plugin
    /// ([`crate::handover`]).
    pub handed: Mutex<BTreeMap<String, cortex_protocol::contracts::mesh::UsedModel>>,
    event_subs: Mutex<Vec<EventSub>>,
    pub placements: crate::place::Placements,
    pub windows: crate::projects::Links,
    pub claims: crate::claims::Claims,
    /// Apps of this person on this machine, trusted while they run ([`cortex_local::apps`]).
    pub local: Mutex<HashMap<String, LocalApp>>,
    /// The services this computer's plugins share, the person's switches, members' declarations.
    pub services: crate::services::Services,
    /// What the person shares with members and guests ([`crate::shares`]).
    pub shares: crate::shares::Shares,
    /// Members' running apps open here ([`crate::forward`]).
    pub forwards: crate::forward::Forwards,
    /// The share gateway's connection and the sites on it ([`crate::gateway`]).
    pub gateway: crate::gateway::Gateway,
    /// Members may use this computer's model (`mesh.lend`).
    lend: AtomicBool,
    /// Tries of the configuration's invitation ([`Mesh::auto_join`]).
    join_tries: std::sync::atomic::AtomicU32,
    /// A model here said its load changed, or the 15 s round came: the next card reads the load.
    load_changed: AtomicBool,
    /// The members switched off (`mesh.allow`); every other member may work on this computer.
    refused: Mutex<Vec<String>>,
    /// The app's store (`crate::store`) and the queue of its ordered writer.
    pub store: OnceLock<(Ctx, mpsc::UnboundedSender<Write>)>,
    /// The membership log and the settings have been read from the store.
    loaded: watch::Sender<bool>,
}

/// A lock that a panic elsewhere does not poison for good.
pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The name of a member or a computer in the log.
fn name_in(log: &Log, node: &str) -> String {
    log.member(node).map(|member| member.name.clone()).or_else(|| log.machines().get(node).cloned()).unwrap_or_default()
}

fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(output) = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output()
        && output.status.success()
    {
        let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|name| name.trim().to_owned()))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "this computer".to_owned())
}

impl Mesh {
    /// The app's mesh, with its key read or made. An error: the key cannot be read, and the app
    /// cannot be this node.
    pub fn new(config: Config, home: &Path) -> Result<Mesh, String> {
        let me = Identity::load_or_create(home, &config.app)?;
        let lent = config.lends.iter().enumerate().flat_map(|(index, lent)| lent.methods.iter().map(move |method| (method.clone(), index))).collect();
        // The log and the person's choices come from the store once it answers ([`Mesh::attach`]).
        let name = computer_name();
        Ok(Mesh {
            home: home.to_path_buf(),
            me,
            config,
            lent,
            options: Mutex::new(Options::default()),
            name: Mutex::new(name),
            log: Mutex::new(Log::default()),
            everyone: Mutex::new(None),
            cards: Mutex::new(HashMap::new()),
            carded: Mutex::new(HashMap::new()),
            my_card: Mutex::new(None),
            sent_cards: Mutex::new(HashMap::new()),
            links: Mutex::new(HashMap::new()),
            parting: Mutex::new(Vec::new()),
            heard: Mutex::new(HashMap::new()),
            shared: Mutex::new(crate::machine::Shared::default()),
            near: Mutex::new(Neighbours::default()),
            news: Mutex::new(News::default()),
            news_waiting: Notify::new(),
            contacts_changed: AtomicBool::new(false),
            passing: Arc::new(Passing::default()),
            server: Mutex::new(String::new()),
            offers: Mutex::new(Vec::new()),
            compared: watch::channel(false).0,
            itself: OnceLock::new(),
            spared: std::sync::atomic::AtomicU32::new(0),
            endpoint: OnceLock::new(),
            router: OnceLock::new(),
            mdns: OnceLock::new(),
            own_relays: OnceLock::new(),
            ctx: OnceLock::new(),
            pairing: Mutex::new(None),
            borrows: Mutex::new(HashMap::new()),
            handed: Mutex::new(BTreeMap::new()),
            event_subs: Mutex::new(Vec::new()),
            placements: crate::place::Placements::default(),
            windows: crate::projects::Links::default(),
            claims: crate::claims::Claims::default(),
            local: Mutex::new(HashMap::new()),
            services: crate::services::Services::default(),
            shares: crate::shares::Shares::default(),
            forwards: crate::forward::Forwards::default(),
            gateway: crate::gateway::Gateway::default(),
            lend: AtomicBool::new(true),
            join_tries: std::sync::atomic::AtomicU32::new(0),
            load_changed: AtomicBool::new(false),
            refused: Mutex::new(Vec::new()),
            store: OnceLock::new(),
            loaded: watch::channel(false).0,
        })
    }

    /// The app: its options are read, then the store (waiting for it as long as it takes), then
    /// its writer starts on what changed meanwhile. Only the first host counts.
    pub fn attach(self: &Arc<Self>, ctx: Ctx) {
        if self.ctx.set(ctx.clone()).is_ok() {
            *lock(&self.options) = Options::from_value(&ctx.options());
            self.use_store(ctx);
        }
    }

    fn use_store(self: &Arc<Self>, call: Ctx) {
        let (tx, rx) = mpsc::unbounded_channel();
        if self.store.set((call.clone(), tx)).is_err() {
            return;
        }
        let mesh = self.clone();
        tokio::spawn(async move {
            let loaded = loop {
                match store::load(&call, &mesh.home).await {
                    Ok(loaded) => break loaded,
                    Err(error) => {
                        tracing::warn!(error = %error.message, "the mesh could not read its membership from the store; trying again in 30 s");
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                }
            };
            let machine = loaded.machine.clone();
            let persisted = mesh.apply_loaded(loaded);
            tokio::spawn(store::run_writer(call.clone(), machine, persisted, rx));
            // What the person shares (members, guests, sites) is read once the store answers.
            match store::load_sharing(&call).await {
                Ok(sharing) => mesh.sharing_loaded(sharing),
                Err(error) => tracing::warn!(error = %error.message, "the shares could not be read; nothing is shared until the mesh starts again"),
            }
            mesh.sync_machine().await;
            mesh.start_over();
        });
    }

    fn apply_loaded(&self, loaded: store::Loaded) -> store::Persisted {
        if let Some(name) = loaded.name {
            *lock(&self.name) = name;
        }
        self.lend.store(loaded.lend, Ordering::SeqCst);
        *lock(&self.refused) = loaded.refused;
        let log = Log::stored(loaded.entries);
        let members = log.members().len();
        let persisted = store::Persisted::of(&log);
        *lock(&self.log) = log;
        self.memory_loaded(loaded.known);
        tracing::info!(members, "the membership was read from the store");
        self.loaded.send_replace(true);
        self.save_log();
        *lock(&self.my_card) = None;
        self.notify("members");
        persisted
    }

    /// The log and the settings are read.
    pub fn loaded(&self) -> bool {
        *self.loaded.borrow()
    }

    /// Wait (bounded) for the membership: what changes it cannot be done before.
    pub async fn wait_loaded(&self) -> Result<(), RpcError> {
        let mut rx = self.loaded.subscribe();
        match tokio::time::timeout(LOAD_WAIT, rx.wait_for(|loaded| *loaded)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(RpcError::new(codes::UNAVAILABLE, "the mesh is still reading its membership from the memory plugin; try again in a moment")),
        }
    }

    /// This mesh as the background work holds it; `None` before its network part started.
    pub(crate) fn arc(&self) -> Option<Arc<Mesh>> {
        self.itself.get().and_then(Weak::upgrade)
    }

    /// Queue a write for the store (kept in order until the store takes it).
    pub fn write(&self, write: Write) {
        if let Some((_, tx)) = self.store.get() {
            let _ = tx.send(write);
        }
    }

    pub fn ctx(&self) -> Result<Ctx, RpcError> {
        self.ctx.get().cloned().ok_or_else(|| RpcError::new(codes::UNAVAILABLE, "not connected to the frame yet"))
    }

    pub fn notify(&self, what: &str) {
        if let Some(ctx) = self.ctx.get() {
            ctx.publish(topics::CHANGED, serde_json::to_value(Changed { what: what.to_owned() }).unwrap_or(Value::Null));
        }
    }

    pub fn name(&self) -> String {
        lock(&self.name).clone()
    }

    // --- membership ----------------------------------------------------------------------------

    /// The network's members and the apps on this machine (`local`).
    pub fn members(&self) -> Arc<BTreeMap<String, Member>> {
        let logged = lock(&self.log).members().clone();
        let mut everyone = lock(&self.everyone);
        if let Some((of, all)) = &*everyone
            && Arc::ptr_eq(of, &logged)
        {
            return all.clone();
        }
        let mut all = logged.clone();
        for app in lock(&self.local).values() {
            match logged.get(&app.node) {
                Some(member) => drop(Arc::make_mut(&mut all).insert(app.node.clone(), Member { local: true, ..member.clone() })),
                None => {
                    if let Some(member) = local_member(app) {
                        Arc::make_mut(&mut all).insert(app.node.clone(), member);
                    }
                }
            }
        }
        *everyone = Some((logged, all.clone()));
        all
    }

    pub fn member(&self, node: &str) -> Option<Member> {
        self.members().get(node).cloned()
    }

    /// The software a member runs: as its card says, else its contact.
    pub fn software_of(&self, node: &str) -> Option<String> {
        let carded = lock(&self.cards).get(node).map(|card| card.software.clone());
        carded.or_else(|| self.contact(node).map(|contact| contact.software)).filter(|software| !software.is_empty())
    }

    /// A member in the signed log (not only an app on this machine).
    pub fn in_log(&self, node: &str) -> bool {
        lock(&self.log).is_member(node)
    }

    pub fn is_local(&self, node: &str) -> bool {
        lock(&self.local).contains_key(node)
    }

    /// An app on this machine that is not in this network's log (its log is its own network's).
    pub fn local_only(&self, node: &str) -> bool {
        self.is_local(node) && !self.in_log(node)
    }

    /// Read the shared local folder again (and keep this node's file there); a local app that is
    /// gone loses its connection.
    pub fn refresh_local(&self) {
        if let Some(endpoint) = self.endpoint.get() {
            let addrs = cortex_local::apps::loopback(&endpoint.bound_sockets());
            let home = self.home.display().to_string();
            cortex_local::apps::announce(&LocalApp { node: self.me.hex(), software: self.config.software.clone(), name: self.name(), home, pid: std::process::id(), addrs });
        }
        let mut found = cortex_local::apps::running();
        found.remove(&self.me.hex());
        let gone: Vec<String> = {
            let mut local = lock(&self.local);
            if *local == found {
                return;
            }
            let gone = local.keys().filter(|node| !found.contains_key(*node)).cloned().collect();
            *local = found;
            gone
        };
        *lock(&self.everyone) = None;
        for node in gone {
            if !self.in_log(&node)
                && let Some(link) = lock(&self.links).remove(&node)
            {
                link.connection.close(5u32.into(), b"gone");
            }
        }
        self.notify("members");
    }

    /// A member's full id from the start of it a person typed (a window shows the first ten
    /// characters); the id itself when
    /// it is one. None when no member or more than one matches.
    pub fn resolve_node(&self, prefix: &str) -> Option<String> {
        let prefix = prefix.trim();
        if prefix.is_empty() {
            return None;
        }
        let members = self.members();
        if members.contains_key(prefix) {
            return Some(prefix.to_owned());
        }
        let mut found = members.keys().filter(|node| node.starts_with(prefix));
        let first = found.next()?.clone();
        found.next().is_none().then_some(first)
    }

    pub fn is_member(&self, node: &str) -> bool {
        self.in_log(node) || self.is_local(node)
    }

    /// Read the membership log without copying it. `read` runs under the log's lock: it must not
    /// wait on anything.
    pub fn read_log<R>(&self, read: impl FnOnce(&Log) -> R) -> R {
        read(&lock(&self.log))
    }

    /// What changed in the log goes to the store, and this node's software with it. The other apps
    /// on this computer get it from the shared folder with the next round ([`crate::machine`]), or at
    /// once when this app joined or left a network ([`Mesh::leave_for_apps`]).
    pub(crate) fn save_log(&self) {
        if !self.loaded() {
            return;
        }
        let unsaved = lock(&self.log).unsaved();
        if let Some((reset, entries)) = unsaved {
            self.write(Write::Log { reset, entries });
            self.write(Write::Software(self.me.hex(), self.config.software.clone()));
        }
    }

    /// This node founds its own cortex (the first member, with every grant) when it has none.
    fn ensure_founded(&self) {
        let mut log = lock(&self.log);
        if !log.founded() {
            log.append(&self.me, "add", &self.me.hex(), &self.name());
            drop(log);
            self.save_log();
        }
    }

    /// The inviter's admission of a joiner: an `add` entry signed here; the id of the network.
    pub fn admit(&self, record: &JoinerRecord) -> Result<String, String> {
        if !self.loaded() {
            return Err("this computer is still reading its membership".to_owned());
        }
        self.ensure_founded();
        let network = {
            let mut log = lock(&self.log);
            if !log.is_member(&self.me.hex()) {
                return Err("this node is not a member of its own cortex".to_owned());
            }
            if !log.is_member(&record.node) {
                log.append(&self.me, "add", &record.node, &record.name);
            }
            log.id().unwrap_or_default().to_owned()
        };
        self.save_log();
        self.notify("members");
        Ok(network)
    }

    /// The network this node is on, as the log stands: the founder's name and the first entry's
    /// hash as its id; none while alone.
    pub fn network(&self) -> Option<cortex_protocol::contracts::mesh::Network> {
        let log = lock(&self.log);
        let first = log.entries().first()?;
        let members = log.members().len();
        if members < 2 {
            return None;
        }
        Some(cortex_protocol::contracts::mesh::Network { id: log.id()?.get(..10)?.to_owned(), founder: first.name.clone(), founded_ms: first.ts_ms, members: members as u32 })
    }

    /// Forget the network: the log goes, every connection closes, nothing borrowed or placed
    /// stays. The node is alone again and can be invited into another network.
    pub(crate) fn forget_network(&self) {
        self.leave_for_apps();
        self.drop_log();
        self.save_log();
        let links: Vec<Link> = lock(&self.links).drain().map(|(_, link)| link).chain(lock(&self.parting).drain(..).map(|(_, link)| link)).collect();
        for link in links {
            link.connection.close(4u32.into(), b"left");
        }
        *lock(&self.news) = News::default();
        self.refresh_ways();
        lock(&self.event_subs).clear();
        lock(&self.cards).clear();
        lock(&self.carded).clear();
        let borrowed: Vec<String> = lock(&self.borrows).keys().cloned().collect();
        for category in borrowed {
            self.stop_borrow(&category);
        }
        let placed: Vec<String> = lock(&self.placements.placed).values().cloned().collect();
        for node in placed {
            self.member_gone(&node);
        }
        self.notify("members");
    }

    /// This computer leaves its network: every app of it and its machine key revoked by the
    /// machine key (so none is counted as removed, and an invitation brings them all back), told
    /// to the members and left in the shared folder, then nothing of the network kept here.
    /// Without a machine key only this app is revoked, by itself.
    pub async fn leave(&self) {
        let me = self.me.hex();
        if self.in_log(&me) && lock(&self.log).members().len() > 1 {
            let name = self.name();
            {
                let mut log = lock(&self.log);
                let computer = log.computer_of(&me);
                match crate::machine::identity().filter(|machine| computer.contains(&machine.hex())) {
                    Some(machine) => {
                        for node in &computer {
                            let named = name_in(&log, node);
                            log.append(machine, "revoke", node, &named);
                        }
                    }
                    None => {
                        log.append(&self.me, "revoke", &me, &name);
                    }
                }
            }
            self.save_log();
            self.spread_log(None).await;
        }
        self.forget_network();
    }

    /// Close the connections with the nodes that are no longer members.
    pub(crate) fn close_removed(&self) {
        let Some(mesh) = self.arc() else { return };
        let members = self.members();
        let gone: Vec<(String, iroh::endpoint::Connection)> = lock(&self.links).iter().filter(|(node, _)| !members.contains_key(*node)).map(|(node, link)| (node.clone(), link.connection.clone())).collect();
        for (node, connection) in gone {
            connection.close(3u32.into(), b"revoked");
            mesh.disconnected(&node, &connection);
        }
    }

    /// The last connection with a member ended: what lived on it is over.
    pub(crate) fn gone(self: &Arc<Self>, node: &str) {
        lock(&self.event_subs).retain(|sub| sub.node != node);
        lock(&self.sent_cards).remove(node);
        self.stop_listening(node);
        self.forwards_of_gone(node);
        self.member_gone(node);
        self.requester_gone(node);
        self.models_changed();
        self.notify("peers");
    }

    // --- cards and events ----------------------------------------------------------------------

    /// A member's card. One that says nothing new (sent again on a new connection, or built again
    /// the same) is dropped: it wakes no claim and no screen, and the member is not asked again
    /// what it shares (seen: every card woke every app's screens, which read the members again).
    pub fn card_received(&self, node: &str, card: Card) {
        lock(&self.carded).insert(node.to_owned(), Instant::now());
        let known = lock(&self.cards).get(node).map(|card| crate::card::fingerprint(card, true));
        if known.is_some_and(|known| known == crate::card::fingerprint(&card, true)) {
            return;
        }
        if !card.software.is_empty() {
            self.write(Write::Software(node.to_owned(), card.software.clone()));
        }
        lock(&self.cards).insert(node.to_owned(), card);
        self.models_changed();
        self.notify("cards");
    }

    /// Read the members' cards as they are now, by node, without copying them. `read` runs under
    /// the cards' lock: it must not wait on anything.
    pub fn read_cards<R>(&self, read: impl FnOnce(&HashMap<String, Card>) -> R) -> R {
        read(&lock(&self.cards))
    }

    /// A member's card: the one held here while the member gives it by itself (a neighbour, an app on
    /// this computer) or it was read less than [`CARD_FRESH`] ago, else read from the member now.
    /// `None` when it is not there.
    pub async fn card_of(&self, node: &str) -> Option<Card> {
        let given = self.is_local(node) || self.neighbours().iter().any(|near| near == node);
        let fresh = given || lock(&self.carded).get(node).is_some_and(|at| at.elapsed() < CARD_FRESH);
        let held = lock(&self.cards).get(node).cloned();
        if fresh && held.is_some() {
            return held;
        }
        self.card_of_member(node).await
    }

    /// Whether this computer runs on mains power, as its card was last built.
    pub(crate) fn on_mains(&self) -> bool {
        lock(&self.my_card).as_ref().is_none_or(|card| card.on_mains)
    }

    /// The card is built again on its next use.
    pub fn forget_card(&self) {
        *lock(&self.my_card) = None;
    }

    /// A model here reported a request queued, started or done (`model.progress`), or the 15 s
    /// round came: the next card reads its models' load again.
    pub fn load_changed(&self) {
        self.load_changed.store(true, Ordering::SeqCst);
    }

    /// Whether a member may work on this computer (`mesh.allow`).
    pub fn may_work(&self, node: &str) -> bool {
        !lock(&self.refused).iter().any(|refused| refused == node)
    }

    /// This computer's card as one member gets it: no projects for a member that may not work here.
    pub async fn card_for(&self, node: &str) -> Card {
        self.card_as_seen_by(self.my_card().await, node)
    }

    /// This computer's card cut for one member: no projects for a member that may not work here.
    pub fn card_as_seen_by(&self, mut card: Card, node: &str) -> Card {
        if !self.may_work(node) {
            card.projects.clear();
        }
        card
    }

    pub async fn my_card(&self) -> Card {
        let cached = lock(&self.my_card).clone();
        if let Some(mut card) = cached
            && now_ms().saturating_sub(card.updated_ms) < CARD_TTL_MS
        {
            // The slow parts are reused; the model's load is read again only after a model said it
            // changed or the 15 s round came (`load_changed`), never on every 3 s push.
            if self.load_changed.swap(false, Ordering::SeqCst)
                && let Some(ctx) = self.ctx.get()
            {
                for model in &mut card.models {
                    crate::card::refresh_load(ctx, model).await;
                }
            }
            self.apply_handover(&mut card);
            if !self.lends() {
                card.models.clear();
            }
            return card;
        }
        let card = match self.ctx.get() {
            Some(ctx) => crate::card::build(ctx, &self.config, &self.me.hex(), &self.name()).await,
            None => Card {
                node: self.me.hex(),
                name: self.name(),
                software: self.config.software.clone(),
                sharing_priority: Some(self.config.sharing_priority),
                version: self.config.version.clone(),
                standard: cortex_protocol::STANDARD_VERSION.to_owned(),
                updated_ms: now_ms(),
                ..Card::default()
            },
        };
        let mut card = card;
        card.services = Self::service_cards(&self.local_shares().await);
        self.apply_handover(&mut card);
        // A model this computer does not lend is not shown to the members.
        if !self.lends() {
            card.models.clear();
        }
        *lock(&self.my_card) = Some(card.clone());
        card
    }

    /// A member hears events of these prefixes; `follow`: a member on another computer that
    /// follows shared services and presence ([`crate::shares`]).
    pub fn subscribe_events(&self, node: &str, prefixes: Vec<String>, follow: bool, tx: EventTx) {
        lock(&self.event_subs).push(EventSub { node: node.to_owned(), prefixes, follow, tx });
    }

    /// An event of this frame: to every member subscribed to its prefix. A shared service's event
    /// (anything but the model's) goes only to the member its `node` or `owner.node` names: the
    /// app that asked for the run, or that owns the schedule; a follower on another computer gets
    /// the shared services' events that name no other app and whose scope it may see
    /// ([`Mesh::event_visible`]).
    pub fn event(&self, topic: &str, data: &Value) {
        // An event heard from a followed member ([`Mesh::follow`]) is not this computer's to send on.
        if data.get("via").is_some() {
            return;
        }
        let model = self.lendable(topic);
        // Presence names its sender in `node`, not an addressee ([`Mesh::event_visible`]).
        let to = if topic == topics::PRESENCE { None } else { data.get("node").or_else(|| data.get("owner").and_then(|owner| owner.get("node"))).and_then(Value::as_str) };
        let subs: Vec<(String, bool, EventTx)> = {
            let mut subs = lock(&self.event_subs);
            subs.retain(|sub| !sub.tx.is_closed());
            subs.iter().filter(|sub| crate::net::event_matches(&sub.prefixes, topic)).map(|sub| (sub.node.clone(), sub.follow, sub.tx.clone())).collect()
        };
        for (node, follow, tx) in subs {
            if model || to == Some(node.as_str()) || (follow && self.event_visible(&node, topic, data)) {
                let _ = tx.send((topic.to_owned(), data.clone()));
            }
        }
    }

    /// The methods a category's plugin serves here: what a borrower's hello says it provides. Only
    /// the model is lent as a category, and only while a model plugin here is active and lending is on.
    pub async fn provides(&self, category: &str) -> Vec<String> {
        use cortex_protocol::contracts::model;
        if category != model::CATEGORY || !self.lends() {
            return Vec::new();
        }
        let Some(ctx) = self.ctx.get() else { return Vec::new() };
        let listed: Value = ctx.call(cortex_protocol::contracts::frame::methods::PLUGINS_LIST, json!({})).await.unwrap_or(Value::Null);
        let active = listed
            .get("plugins")
            .and_then(Value::as_array)
            .is_some_and(|plugins| plugins.iter().any(|plugin| plugin.get("category").and_then(Value::as_str) == Some(category) && plugin.get("state").and_then(Value::as_str) == Some("active")));
        if !active {
            return Vec::new();
        }
        model::methods::LENT.iter().map(|method| (*method).to_owned()).collect()
    }

    /// Whether members may call `method` (or hear the event `method` names) here: the model's,
    /// and what the app declared it lends.
    pub fn lendable(&self, method: &str) -> bool {
        cortex_protocol::contracts::category_of(method) == cortex_protocol::contracts::model::CATEGORY || self.lent.contains_key(method)
    }

    /// What the app declared about a method it lends.
    pub fn lent_of(&self, method: &str) -> Option<&crate::config::Lent> {
        self.lent.get(method).and_then(|index| self.config.lends.get(*index))
    }

    /// An event of the app ([`SUBSCRIBES`]): what it changes here, then to the members that hear it.
    pub async fn heard(self: &Arc<Self>, topic: &str, data: &Value) {
        use cortex_protocol::contracts::{frame, graph, model};
        match topic {
            // A model plugin here may have started, stopped or swapped.
            frame::topics::PLUGIN_STATE | frame::topics::PLUGIN_SWAPPED => {
                self.forget_card();
                self.models_changed();
            }
            // The card changes, and the apps on this computer should know at once.
            model::topics::STATE => {
                self.forget_card();
                self.models_changed();
                self.event(topic, data);
                self.push_card().await;
            }
            frame::topics::PROJECT_CHANGED | frame::topics::PROJECT_DELETED => self.projects_changed().await,
            graph::topics::KNOWLEDGE_CHANGED if data.get("kind").and_then(Value::as_str) == Some(graph::knowledge::DESCRIPTION) => self.projects_changed().await,
            // A request was queued, started or ended: the card's load is read again.
            model::topics::PROGRESS => {
                if data.get("phase").and_then(Value::as_str) != Some(model::progress_phase::DECODE) {
                    self.load_changed();
                }
                self.event(topic, data);
            }
            _ => self.event(topic, data),
        }
    }

    // --- pairing -------------------------------------------------------------------------------

    /// A pairing connection claims one of the invitation's attempts before anything is
    /// exchanged: under the one lock, while the window is open and fewer than
    /// [`PAIRING_ATTEMPTS`] attempts have failed or are under way, the attempt counts as under
    /// way and gets the code. `None`: the connection is closed as not pairing. However many
    /// connections open at once, no more than [`PAIRING_ATTEMPTS`] guesses ever run against one
    /// code. Every claim ends in [`Mesh::pairing_admit`] or [`Mesh::pairing_attempt_failed`].
    pub fn claim_pairing(&self) -> Option<String> {
        let mut pairing = lock(&self.pairing);
        if pairing.as_ref().is_some_and(|pending| pending.expires_ms <= now_ms()) {
            *pairing = None;
        }
        let pending = pairing.as_mut()?;
        if pending.attempts + pending.in_flight >= PAIRING_ATTEMPTS {
            return None;
        }
        pending.in_flight += 1;
        Some(pending.code.clone())
    }

    /// The admission of a joiner whose attempt proved `code`: the window closes here, under the
    /// lock, before the log is touched, so one code admits one joiner. An exchange that ends
    /// after the window closed (another joiner was admitted on the code, the attempts ran out,
    /// the invitation expired or was replaced) is refused and nothing is added.
    pub fn pairing_admit(&self, code: &str, record: &JoinerRecord) -> Result<String, String> {
        {
            let mut pairing = lock(&self.pairing);
            if !pairing.as_ref().is_some_and(|pending| pending.code == code && pending.expires_ms > now_ms()) {
                return Err("this invitation is no longer open".to_owned());
            }
            *pairing = None;
        }
        self.notify("pairing");
        self.admit(record)
    }

    /// A claimed attempt on `code` ended without a joiner admitted: a wrong code, an error, a
    /// connection that went away, the exchange's deadline. It turns from under way to failed;
    /// the window closes at [`PAIRING_ATTEMPTS`] failures. Nothing changes when the window is no
    /// longer this code's.
    pub fn pairing_attempt_failed(&self, code: &str) {
        let mut pairing = lock(&self.pairing);
        let spent = pairing.as_mut().filter(|pending| pending.code == code).is_some_and(|pending| {
            pending.in_flight = pending.in_flight.saturating_sub(1);
            pending.attempts += 1;
            pending.attempts >= PAIRING_ATTEMPTS
        });
        if spent {
            *pairing = None;
        }
        drop(pairing);
        self.notify("pairing");
    }

    fn pair_start(&self) -> Result<PairCode, RpcError> {
        self.ensure_founded();
        let code = crate::words::code();
        let ticket = self.my_addr().map(|addr| crate::net::encode_ticket(&addr)).unwrap_or_default();
        let invitation = if ticket.is_empty() { code.clone() } else { format!("{code}@{ticket}") };
        let expires_ms = now_ms() + PAIRING_WINDOW.as_millis() as u64;
        *lock(&self.pairing) = Some(Pending { code: code.clone(), expires_ms, invitation: invitation.clone(), attempts: 0, in_flight: 0 });
        self.notify("pairing");
        Ok(PairCode { code, expires_ms, invitation })
    }

    // --- status --------------------------------------------------------------------------------

    fn status(&self) -> MeshStatus {
        let members = self.members();
        let pairing = lock(&self.pairing).as_ref().filter(|pending| pending.expires_ms > now_ms()).map(|pending| PairCode {
            code: pending.code.clone(),
            expires_ms: pending.expires_ms,
            invitation: pending.invitation.clone(),
        });
        let serving: Vec<(String, String)> = lock(&self.borrows).values().map(|borrow| (borrow.category.clone(), borrow.node.clone())).collect();
        let addrs: Vec<String> = self.my_addr().map(|addr| addr.addrs.iter().map(|a| format!("{a:?}")).collect()).unwrap_or_default();
        MeshStatus {
            node: self.me.hex(),
            name: self.name(),
            addrs,
            members: members.len() as u32,
            reachable: self.online_nodes().len() as u32,
            network: self.network(),
            pairing,
            serving,
            placed: self.placed(),
            lend: self.lends(),
            allowed: {
                let refused = lock(&self.refused);
                members.keys().filter(|node| !refused.contains(node)).cloned().collect()
            },
            gateway: !lock(&self.options).gateway.is_empty(),
            handed: self.handed_now(),
        }
    }

    /// This app's models that another app on this computer serves now ([`crate::handover`]).
    fn handed_now(&self) -> Vec<cortex_protocol::contracts::mesh::Handed> {
        let Some((node, served_by)) = lock(&self.borrows).get(cortex_protocol::contracts::model::CATEGORY).filter(|borrow| borrow.handover).map(|borrow| (borrow.node.clone(), borrow.plugin.clone()))
        else {
            return Vec::new();
        };
        let software = lock(&self.cards).get(&node).map(|card| card.software.clone()).unwrap_or_default();
        lock(&self.handed)
            .iter()
            .map(|(plugin, used)| cortex_protocol::contracts::mesh::Handed {
                plugin: plugin.clone(),
                tags: used.tags.clone(),
                node: node.clone(),
                software: software.clone(),
                served_by: served_by.clone(),
                model_id: used.model_id.clone(),
            })
            .collect()
    }

    /// The app is closing: the network hears it, this app leaves the apps folder and its
    /// connections close.
    pub async fn stop(&self) {
        let _ = tokio::time::timeout(GOODBYE, self.say_goodbye()).await;
        cortex_local::apps::withdraw(&self.config.software, &self.me.hex());
        if let Some(endpoint) = self.endpoint.get() {
            endpoint.close().await;
        }
    }

    /// Members may use this computer's model (setting `mesh.lend`).
    pub fn lends(&self) -> bool {
        self.lend.load(Ordering::SeqCst)
    }

    /// Whether a member may call `method` here as this computer's own window would: the method is
    /// under a prefix the configuration serves to members (`serve_members`) or one the app serves
    /// them ([`crate::Host::serves_members`]), the member is in the network's log and may work here.
    pub fn serves_member(&self, node: &str, method: &str) -> bool {
        let configured = lock(&self.options).serve_members.iter().any(|prefix| method.starts_with(prefix.as_str()));
        let served = configured || self.ctx().is_ok_and(|host| host.serves_members().iter().any(|served| served == method));
        served && self.in_log(node) && self.may_work(node)
    }

    /// Join the network named by the configuration's invitation, once, while this computer is
    /// on none (three tries; an invitation lasts an hour).
    pub async fn auto_join(self: &Arc<Self>) {
        let code = lock(&self.options).join.clone();
        if code.is_empty() || !self.loaded() || self.network().is_some() || self.join_tries.load(Ordering::SeqCst) >= 3 {
            return;
        }
        self.join_tries.fetch_add(1, Ordering::SeqCst);
        let name = self.name();
        match self.join(&code, &name).await {
            Ok(()) => tracing::info!("joined the network named in the configuration"),
            Err(error) => tracing::warn!(%error, "could not join the network named in the configuration; make a new invitation and set `join` again"),
        }
    }

    fn peers(&self) -> PeersResult {
        let me = self.me.hex();
        let online = self.online_nodes();
        let connections = self.connections();
        let members = self.members();
        // Which computer each member is on: the machine key the log ties it to.
        let computers: HashMap<String, String> = {
            let log = lock(&self.log);
            members.keys().filter_map(|node| Some((node.clone(), log.machine_of(node)?.to_owned()))).collect()
        };
        let software: HashMap<String, String> = members.keys().filter_map(|node| Some((node.clone(), self.software_of(node)?))).collect();
        let cards = lock(&self.cards);
        let borrows = lock(&self.borrows);
        let peers = members
            .values()
            .filter(|member| member.node != me)
            .map(|member| {
                let node = &member.node;
                let (path, rtt_ms) = connections.get(node).map(Self::path_of).unwrap_or_default();
                let card = cards.get(node).cloned();
                Peer {
                    software: software.get(node).cloned().unwrap_or_default(),
                    card,
                    reachable: online.contains(node),
                    path,
                    rtt_ms,
                    serving: borrows.values().filter(|borrow| borrow.node == *node).map(|borrow| borrow.category.clone()).collect(),
                    computer: computers.get(node).cloned().unwrap_or_default(),
                    member: member.clone(),
                }
            })
            .collect();
        PeersResult { peers }
    }

    /// The members `params` asks for, each with its card ([`methods::PEERS`]): the apps on this
    /// computer, then the nearest, [`CARDS_AT_ONCE`] read at a time. One that gives no card is left
    /// out.
    async fn peers_asked(&self, params: PeersParams) -> PeersResult {
        let mut result = self.peers();
        if params.offers.is_empty() && params.software.is_empty() {
            return result;
        }
        let offering: HashSet<String> = self.offering(&params.offers).into_iter().collect();
        let offers = |peer: &Peer| params.offers.is_empty() || offering.contains(&peer.member.node) || peer.card.as_ref().is_some_and(|card| offers_in(card).iter().any(|offer| params.offers.contains(offer)));
        result.peers.retain(|peer| peer.reachable && offers(peer) && (params.software.is_empty() || params.software.contains(&peer.software)));
        let mut asked: HashMap<String, Peer> = result.peers.into_iter().map(|peer| (peer.member.node.clone(), peer)).collect();
        let mut nodes: Vec<String> = asked.keys().cloned().collect();
        self.nearest_first(&mut nodes);
        nodes.sort_by_key(|node| !self.is_local(node));
        let enough = if params.nearest == 0 { usize::MAX } else { params.nearest as usize };
        let mut peers = Vec::new();
        for group in nodes.chunks(CARDS_AT_ONCE) {
            let read = futures_util::future::join_all(group.iter().map(|node| self.card_of(node))).await;
            for (node, card) in group.iter().zip(read) {
                if let (Some(card), Some(peer)) = (card, asked.remove(node)) {
                    let (path, rtt_ms) = self.connection(node).as_ref().map(Self::path_of).unwrap_or_default();
                    peers.push(Peer { card: Some(card), path, rtt_ms, ..peer });
                }
            }
            if peers.len() >= enough {
                peers.truncate(enough);
                break;
            }
        }
        PeersResult { peers }
    }

    // --- dispatch ------------------------------------------------------------------------------

    /// One `mesh@1` call of the app: `items` takes its stream items, `cancel` stops it.
    pub async fn handle(self: &Arc<Self>, method: &str, params: Value, items: mpsc::UnboundedSender<Value>, cancel: CancellationToken) -> Result<Value, RpcError> {
        // What changes the membership or the person's choices waits for them to be read.
        if matches!(method, methods::PAIR_START | methods::PAIR_JOIN | methods::LEAVE | methods::REVOKE | methods::NAME | methods::LEND | methods::ALLOW) {
            self.wait_loaded().await?;
        }
        match method {
            methods::STATUS => to_value(&self.status()),
            methods::CARD => to_value(&self.my_card().await),
            methods::MEMBERS => to_value(&MembersResult { members: self.members().values().cloned().collect() }),
            methods::PEERS => to_value(&self.peers_asked(parse_params(params)?).await),
            methods::PAIR_START => to_value(&self.pair_start()?),
            methods::PAIR_CANCEL => {
                *lock(&self.pairing) = None;
                self.notify("pairing");
                Ok(json!({}))
            }
            methods::PAIR_JOIN => {
                let params: PairJoinParams = parse_params(params)?;
                let name = params.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| self.name());
                // One network at a time: joining another means leaving this one.
                if lock(&self.log).members().len() > 1 {
                    self.leave().await;
                }
                self.join(&params.code, &name).await.map_err(RpcError::invalid_params)?;
                let member = self.member(&self.me.hex()).ok_or_else(|| RpcError::internal("joined, but this node is not in the log"))?;
                to_value(&member)
            }
            methods::LEAVE => {
                self.leave().await;
                Ok(json!({}))
            }
            methods::REVOKE => {
                let mut params: NodeParams = parse_params(params)?;
                params.node = self.resolve_node(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
                if params.node == self.me.hex() {
                    return Err(RpcError::invalid_params("this node cannot revoke itself; revoke it from another member"));
                }
                if !self.in_log(&params.node) {
                    return Err(RpcError::invalid_params("an app on this machine is a member while it runs; quit it there"));
                }
                self.member(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
                // The member's whole computer goes: its machine key would sign its apps back in.
                let gone = {
                    let mut log = lock(&self.log);
                    let computer = log.computer_of(&params.node);
                    if computer.contains(&self.me.hex()) {
                        return Err(RpcError::invalid_params("this app is on the same computer; take the computer out with Leave"));
                    }
                    for node in &computer {
                        let named = name_in(&log, node);
                        log.append(&self.me, "revoke", node, &named);
                    }
                    computer
                };
                self.save_log();
                for node in &gone {
                    let borrowed: Vec<String> = lock(&self.borrows).values().filter(|borrow| &borrow.node == node).map(|borrow| borrow.category.clone()).collect();
                    for category in borrowed {
                        self.stop_borrow(&category);
                    }
                    self.member_gone(node);
                }
                // Told before the connections close, so the revoked nodes learn it.
                self.spread_log(None).await;
                self.close_removed();
                self.notify("members");
                Ok(json!({}))
            }
            methods::NAME => {
                let params: NameParams = parse_params(params)?;
                let name = params.name.trim().to_owned();
                if name.is_empty() {
                    return Err(RpcError::invalid_params("a name is needed"));
                }
                *lock(&self.name) = name.clone();
                self.write(Write::Setting(store::NAME_SETTING, json!(name)));
                if self.in_log(&self.me.hex()) {
                    lock(&self.log).append(&self.me, "rename", &self.me.hex(), &name);
                    self.save_log();
                    self.spread_log(None).await;
                }
                *lock(&self.my_card) = None;
                self.notify("members");
                Ok(json!({}))
            }
            methods::LEND => {
                let params: LendParams = parse_params(params)?;
                self.lend.store(params.lend, Ordering::SeqCst);
                self.write(Write::Setting(store::LEND_SETTING, json!(params.lend)));
                *lock(&self.my_card) = None;
                // This computer's own waiting claims see its models again, or no longer.
                self.models_changed();
                self.notify("members");
                to_value(&self.status())
            }
            methods::ALLOW => {
                let params: AllowParams = parse_params(params)?;
                let node = self.resolve_node(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
                let list = {
                    let mut refused = lock(&self.refused);
                    refused.retain(|refused| *refused != node);
                    if !params.allowed {
                        refused.push(node.clone());
                    }
                    refused.clone()
                };
                self.write(Write::Setting(store::REFUSED_SETTING, json!(list)));
                // A member connected now sees this computer's projects, or loses them, at once.
                if self.connection(&node).is_some() {
                    self.push_card_to(&node).await;
                }
                self.notify("members");
                to_value(&self.status())
            }
            methods::CALL => {
                let mut params: CallParams = parse_params(params)?;
                params.node = self.resolve_node(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
                self.call_member(&params.node, &params.method, params.params, Some(items), cancel).await
            }
            methods::SERVICES => to_value(&self.services().await),
            methods::SERVICE_CALL => {
                let params: cortex_protocol::contracts::mesh::ServiceCallParams = parse_params(params)?;
                self.service_call(params, items, cancel).await
            }
            methods::PLACE_END => {
                let params: PlaceEndParams = parse_params(params)?;
                self.claims_end(&params.session_id).await;
                self.place_end(&params.session_id).await;
                Ok(json!({}))
            }
            methods::PROJECTS => to_value(&self.projects().await),
            methods::CLAIM => {
                let params: ClaimParams = parse_params(params)?;
                to_value(&self.claim(params, cancel).await?)
            }
            methods::RELEASE => {
                let params: ClaimParams = parse_params(params)?;
                self.release(&params.session_id).await;
                Ok(json!({}))
            }
            methods::RESERVE => {
                let params: cortex_protocol::contracts::mesh::ReserveParams = parse_params(params)?;
                // This computer's own models of the tag (a model another app lends here is not
                // this app's to keep).
                let plugins: Vec<String> = match (params.reserve, self.ctx.get()) {
                    (true, Some(ctx)) => crate::card::local_models(ctx).await.into_iter().filter(|(_, info)| info.tags.iter().any(|tag| tag == &params.tag)).map(|(plugin, _)| plugin).collect(),
                    _ => Vec::new(),
                };
                self.reserve(&params.session_id, &plugins, params.tokens);
                Ok(json!({"reserved": plugins}))
            }
            methods::LINK => {
                let mut params: NodeParams = parse_params(params)?;
                params.node = self.resolve_node(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
                to_value(&self.link(&params.node).await?)
            }
            methods::SHARE_SET => {
                self.wait_loaded().await?;
                to_value(&self.share_set(parse_params(params)?)?)
            }
            methods::SHARE_REVOKE => {
                self.wait_loaded().await?;
                self.share_revoke(parse_params(params)?)?;
                Ok(json!({}))
            }
            methods::SHARE_LIST => {
                let params: ShareListParams = parse_params(if params.is_null() { json!({}) } else { params })?;
                to_value(&SharesResult { shares: self.share_list(params.scope.trim()) })
            }
            methods::PREVIEW_LIST => {
                let params: MemberParams = parse_params(if params.is_null() { json!({}) } else { params })?;
                to_value(&self.preview_list(&params.member).await?)
            }
            methods::PREVIEW_OPEN => to_value(&self.preview_open(parse_params(params)?).await?),
            methods::PREVIEW_CLOSE => {
                self.preview_close(parse_params(params)?).await?;
                Ok(json!({}))
            }
            methods::FOLLOW => {
                self.follow(parse_params(params)?).await?;
                Ok(json!({}))
            }
            methods::UNFOLLOW => {
                self.unfollow(parse_params(params)?);
                Ok(json!({}))
            }
            methods::PRESENCE_SEND => {
                self.presence_send(parse_params(params)?).await?;
                Ok(json!({}))
            }
            methods::GUEST_INVITE => {
                self.wait_loaded().await?;
                to_value(&self.guest_invite(parse_params(params)?).await?)
            }
            methods::GUEST_REVOKE => {
                let params: GuestKeyParams = parse_params(params)?;
                self.guest_revoke(params.key.trim()).await?;
                Ok(json!({}))
            }
            methods::GUEST_LIST => {
                let params: ShareListParams = parse_params(if params.is_null() { json!({}) } else { params })?;
                to_value(&GuestsResult { guests: self.guest_list(params.scope.trim()) })
            }
            methods::SITE_PUBLISH => {
                self.wait_loaded().await?;
                to_value(&self.site_publish(parse_params(params)?).await?)
            }
            methods::SITE_UNPUBLISH => {
                self.site_unpublish(parse_params(params)?).await?;
                Ok(json!({}))
            }
            methods::IMAGE_PUSH => {
                let params: ImagePushParams = parse_params(params)?;
                let node = self.resolve_node(&params.member).ok_or_else(|| RpcError::not_found("no such member"))?;
                to_value(&self.image_push(&node, &params.image_ref).await?)
            }
            methods::FILE_SEND => {
                let params: FileSendParams = parse_params(params)?;
                let node = self.resolve_node(&params.member).ok_or_else(|| RpcError::not_found("no such member"))?;
                to_value(&self.file_send(&node, &params.path, params.to_person).await?)
            }
            other => Err(RpcError::unknown_method(other)),
        }
    }

}

/// A running app of this person on this computer as a member: dialled at its loopback addresses.
fn local_member(app: &LocalApp) -> Option<Member> {
    use iroh::{EndpointAddr, EndpointId, TransportAddr};
    let id = app.node.parse::<EndpointId>().ok()?;
    let addr = EndpointAddr::from_parts(id, app.addrs.iter().filter_map(|addr| addr.parse().ok()).map(TransportAddr::Ip));
    Some(Member { node: app.node.clone(), name: format!("{} ({})", app.name, app.software), added_ms: 0, by: String::new(), addrs: vec![serde_json::to_string(&addr).ok()?], local: true })
}
