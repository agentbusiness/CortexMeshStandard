//! What the mesh keeps, in the app's graph (`memory@1`). Nothing of it
//! is a file any more; the node's key is in the Keychain (`crate::identity`).
//!
//! - **The membership log**: stream `mesh.members`, every entry of the signed chain in order. A
//!   record `{"reset": true}` starts a new chain (the node left its network, or adopted another
//!   one); reading the stream from the start and replaying gives the log back. Kept 3650 days.
//! - **The membership as a graph**, built from the log: `(:Member {key: node id, name*, added_ms,
//!   added_by, software})-[:IN]->(:Mesh {key: hash of the first entry, founder, founded_ms})
//!   -[:ON]->(:Machine)`, in the WORKSPACE layer. A revoked member is retired (`revoked`); a mesh
//!   this node is no longer in is retired (`left`), with its members. The mesh writes only these
//!   properties: one an app keeps on a `Member` of its own stays when the graph is built again.
//! - **The person's choices**: `memory.settings` (global scope) `mesh.name` (string),
//!   `mesh.lend` (boolean) and `mesh.refused` (the node ids of the members switched off: every
//!   other member may work here).
//! - **What this computer remembers of members** (`crate::neighbours`): the setting `mesh.known`,
//!   written at most every ten minutes.
//!
//! **Start order.** The memory plugin may answer later than the mesh starts. Until it does, the
//! mesh runs on what it holds in memory: the network endpoint starts at once, so apps on this
//! machine (found through `crate::local`, which needs no log) link and lend as before; members of
//! the network are not let in, and nothing that changes the membership is done, until the log is
//! read (`Mesh::wait_loaded`, bounded; the methods then answer `unavailable`). The read is tried
//! again every second for as long as it takes. Writes go through one ordered writer that keeps
//! a write the store did not take and tries it again, so nothing written before the store answers
//! is lost while the process runs.
//!
//! - **Sharing on the mesh** (`crate::shares`,
//!   `crate::forward`, `crate::gateway`), in the WORKSPACE layer:
//!
//!   ```text
//!   (:Share {key: <scope>|<member or *>, scope, role, member, granted_ms, consent, revoked_ms})
//!       -[:TO]->(:Member)            a share to one member
//!       -[:TO]->(:Mesh)              a share to every member of the network
//!       -[:ON]->(:Machine)
//!   (:GuestLink {key: sha256 of the token, scope, role, until_ms, revoked, created_ms, page, name})
//!       -[:ON]->(:Machine)           the token itself is never kept: the link is copied once
//!   (:Forward {key, member, preview_id, side, path, opened_ms, closed_ms, bytes})
//!       -[:WITH]->(:Member)          one forward of a running app: `side` opened (this computer
//!                                    looked at a member's) or served (a member looked at ours)
//!   (:Site {key: site, gateway, mode, port, published_ms})-[:ON]->(:Machine)
//!                                    a site on the share gateway: `static` files, or `forward`
//!                                    to a port here
//!   stream `mesh.forwards`           {key, member, preview_id, side, event: opened|closed, path,
//!                                    bytes, at_ms}, kept 90 days
//!   ```
//!
//!   A share taken back, a link revoked, a forward closed and a site taken off are retired (the
//!   share's and link's `revoked_ms`/`revoked` are written first). Presence is never stored.
//!
//! **Files of earlier versions** (`<home>/mesh/members.jsonl`, `shares.json`, `name`, `no-lend`)
//! are read once when the store first answers, written to it, confirmed, and deleted;
//! `served.jsonl` (a record of served calls nothing read) is deleted.

use crate::host::Ctx;
use crate::members::{Entry, Log};
use crate::neighbours::Remembered;
use cortex_protocol::contracts::graph::methods;
use cortex_protocol::contracts::records::methods::{SETTINGS_GET, SETTINGS_SET};
use cortex_protocol::{RpcError, codes};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc;

/// The membership log's entries, in order.
pub const MEMBERS_TOPIC: &str = "mesh.members";
/// Settings paths (global scope).
pub const NAME_SETTING: &str = "mesh.name";
pub const LEND_SETTING: &str = "mesh.lend";
pub const REFUSED_SETTING: &str = "mesh.refused";
/// What this computer remembers of members, by node ([`crate::neighbours`]).
pub const KNOWN_SETTING: &str = "mesh.known";

/// The membership stream is kept as long as the store keeps anything.
const MEMBERS_DAYS: u32 = 3650;
/// Between two attempts while the store does not answer.
const RETRY: Duration = Duration::from_secs(1);
/// Records per stream read.
const PAGE: u32 = 5000;

/// The store has not answered (yet): try again.
pub fn transient(error: &RpcError) -> bool {
    matches!(error.code.as_str(), codes::UNAVAILABLE | codes::CONNECTION_CLOSED | codes::DRAINING | codes::TIMEOUT)
}

/// Call until the store answers (a transient error is waited out); other errors come back.
async fn call_patiently(call: &Ctx, method: &str, params: Value) -> Result<Value, RpcError> {
    let mut waited = 0u32;
    loop {
        match call.call(method, params.clone()).await {
            Err(error) if transient(&error) => {
                waited += 1;
                if waited == 10 {
                    tracing::info!(method, error = %error.message, "the memory plugin does not answer yet; the mesh keeps waiting for it");
                }
                tokio::time::sleep(RETRY).await;
            }
            other => return other,
        }
    }
}

/// What the store held when it first answered.
#[derive(Default)]
pub struct Loaded {
    pub machine: String,
    pub name: Option<String>,
    pub lend: bool,
    /// Members switched off; every other member may work here.
    pub refused: Vec<String>,
    /// What this computer remembers of members.
    pub(crate) known: HashMap<String, Remembered>,
    /// The log as the stream replays (before validation: what the stream holds).
    pub entries: Vec<Entry>,
}

/// The mesh's folder in the app's home: its key file, files of earlier versions, images received.
pub fn mesh_dir(home: &Path) -> PathBuf {
    home.join("mesh")
}

/// Read everything at start, moving the files of earlier versions in once. Waits for the store
/// for as long as it takes; an error is a store that refused (not one that is down).
pub async fn load(call: &Ctx, home: &Path) -> Result<Loaded, RpcError> {
    let machine = call_patiently(call, methods::GRAPH_MACHINE, json!({})).await?;
    let machine = machine.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
    let dir = mesh_dir(home);

    // Settings: the store's value, else the old file's (written, confirmed, then the file goes).
    let name = match get_setting(call, NAME_SETTING).await? {
        Some(value) => value.as_str().map(str::to_owned),
        None => {
            let file = dir.join("name");
            let old = std::fs::read_to_string(&file).ok().map(|text| text.trim().to_owned()).filter(|name| !name.is_empty());
            if let Some(name) = &old {
                set_confirmed(call, NAME_SETTING, json!(name)).await?;
            }
            remove(&file);
            old
        }
    };
    let lend = match get_setting(call, LEND_SETTING).await? {
        Some(value) => value.as_bool().unwrap_or(true),
        None => {
            let file = dir.join("no-lend");
            let lend = !file.exists();
            if !lend {
                set_confirmed(call, LEND_SETTING, json!(false)).await?;
            }
            remove(&file);
            lend
        }
    };
    let refused: Vec<String> = get_setting(call, REFUSED_SETTING).await?.and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default();
    let known = get_setting(call, KNOWN_SETTING).await?.and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default();
    // Sharing has no switches any more: an earlier version's file of them goes.
    remove(&dir.join("shares.json"));

    // The membership log: the stream, else the old file's chain (appended, read back, then the
    // file goes).
    let mut entries = read_log(call).await?;
    let file = crate::members::log_path(home);
    if file.exists() {
        if entries.is_empty() {
            let old = Log::load(&file);
            if !old.is_empty() {
                append(call, MEMBERS_TOPIC, old.iter().map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null)).collect(), MEMBERS_DAYS).await?;
                entries = read_log(call).await?;
                if entries != old {
                    return Err(RpcError::internal("the membership log read back from the store is not the one written; members.jsonl was kept"));
                }
                tracing::info!(entries = old.len(), "the membership log moved into the store");
            }
        }
        remove(&file);
    }

    // Served calls earlier versions kept: nothing read them.
    remove(&dir.join("served.jsonl"));
    // The folder of earlier versions goes once it is empty.
    let _ = std::fs::remove_dir(&dir);

    Ok(Loaded { machine, name, lend, refused, known, entries })
}

fn remove(file: &Path) {
    match std::fs::remove_file(file) {
        Ok(()) => tracing::info!(file = %file.display(), "a file of an earlier version was moved into the store and removed"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(file = %file.display(), %error, "cannot remove a file already moved into the store"),
    }
}

async fn get_setting(call: &Ctx, path: &str) -> Result<Option<Value>, RpcError> {
    match call_patiently(call, SETTINGS_GET, json!({ "path": path })).await {
        Ok(setting) => Ok(setting.get("value").cloned()),
        Err(error) if error.code == codes::NOT_FOUND => Ok(None),
        Err(error) => Err(error),
    }
}

async fn set_confirmed(call: &Ctx, path: &str, value: Value) -> Result<(), RpcError> {
    call_patiently(call, SETTINGS_SET, json!({ "path": path, "value": value, "by": "mesh" })).await?;
    let back = get_setting(call, path).await?;
    if back.as_ref() != Some(&value) {
        return Err(RpcError::internal(format!("{path} read back from the store is not what was written; the old file was kept")));
    }
    Ok(())
}

async fn append(call: &Ctx, topic: &str, records: Vec<Value>, days: u32) -> Result<(), RpcError> {
    if records.is_empty() {
        return Ok(());
    }
    call_patiently(call, methods::STREAM_APPEND, json!({ "topic": topic, "records": records, "retention_days": days })).await.map(|_| ())
}

/// Every record of a topic, oldest first, at most `cap`.
async fn read_all(call: &Ctx, topic: &str, since_ms: Option<u64>, cap: usize) -> Result<Vec<Value>, RpcError> {
    let mut out = Vec::new();
    let mut from: Option<u64> = None;
    loop {
        let mut params = json!({ "topic": topic, "limit": PAGE });
        if let Some(from) = from {
            params["from_offset"] = json!(from);
        }
        if let Some(since) = since_ms {
            params["since_ms"] = json!(since);
        }
        let page = match call_patiently(call, methods::STREAM_READ, params).await {
            Ok(page) => page,
            // A topic nobody wrote yet.
            Err(error) if error.code == codes::NOT_FOUND => return Ok(out),
            Err(error) => return Err(error),
        };
        let records = page.get("records").and_then(Value::as_array).cloned().unwrap_or_default();
        let empty = records.is_empty();
        out.extend(records.into_iter().filter_map(|record| record.get("value").cloned()));
        let end = page.get("end").and_then(Value::as_bool).unwrap_or(true);
        if end || empty || out.len() >= cap {
            return Ok(out);
        }
        from = page.get("next_offset").and_then(Value::as_u64);
    }
}

/// The membership log as the stream replays it.
pub async fn read_log(call: &Ctx) -> Result<Vec<Entry>, RpcError> {
    let mut entries = Vec::new();
    for value in read_all(call, MEMBERS_TOPIC, None, usize::MAX).await? {
        if value.get("reset").and_then(Value::as_bool) == Some(true) {
            entries.clear();
        } else if let Ok(entry) = serde_json::from_value::<Entry>(value) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

// --- the writer --------------------------------------------------------------------------------

pub enum Write {
    /// Entries the store lacks; `reset`: they take the place of the log it holds.
    Log { reset: bool, entries: Vec<Entry> },
    /// A member's software, from its card (written once per value).
    Software(String, String),
    /// A setting's new value.
    Setting(&'static str, Value),
    /// Nodes and edges (`memory.graph.put` shapes) of the sharing records ([`crate::shares`]).
    Put(Vec<Value>, Vec<Value>),
    /// Refs (`{label, key}`) retired, with the reason.
    Retire(Vec<Value>, &'static str),
    /// Records appended to a stream, kept this many days.
    Append(&'static str, Vec<Value>, u32),
}

/// The forwards' history.
pub const FORWARDS_TOPIC: &str = "mesh.forwards";
pub const FORWARDS_DAYS: u32 = 90;

/// The sharing records that hold now ([`crate::shares`]), read once the store answers.
#[derive(Default)]
pub struct Sharing {
    /// `(key, scope, role, member, granted_ms)`.
    pub shares: Vec<(String, String, String, String, u64)>,
    /// `(key, scope, role, until_ms, created_ms, page, name)`.
    pub guests: Vec<(String, String, String, u64, u64, String, String)>,
    /// `(site, gateway, mode, port)`.
    pub sites: Vec<(String, String, String, u16)>,
}

/// Read the shares, guest links and sites that are not retired.
pub async fn load_sharing(call: &Ctx) -> Result<Sharing, RpcError> {
    let rows = |value: Value| value.get("rows").and_then(Value::as_array).cloned().unwrap_or_default();
    let text = |row: &Value, at: usize| row.get(at).and_then(Value::as_str).unwrap_or_default().to_owned();
    let number = |row: &Value, at: usize| row.get(at).and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0);
    let query = |cypher: &str| json!({ "cypher": cypher, "params": {}, "limit": 5000 });
    let mut sharing = Sharing::default();
    let shares = call_patiently(call, methods::GRAPH_QUERY, query("MATCH (s:Share) WHERE s.ended_ms IS NULL RETURN s.key, s.scope, s.role, s.member, s.granted_ms")).await?;
    for row in rows(shares) {
        sharing.shares.push((text(&row, 0), text(&row, 1), text(&row, 2), text(&row, 3), number(&row, 4)));
    }
    let guests = call_patiently(call, methods::GRAPH_QUERY, query("MATCH (g:GuestLink) WHERE g.ended_ms IS NULL RETURN g.key, g.scope, g.role, g.until_ms, g.created_ms, g.page, g.name")).await?;
    for row in rows(guests) {
        sharing.guests.push((text(&row, 0), text(&row, 1), text(&row, 2), number(&row, 3), number(&row, 4), text(&row, 5), text(&row, 6)));
    }
    let sites = call_patiently(call, methods::GRAPH_QUERY, query("MATCH (s:Site) WHERE s.ended_ms IS NULL RETURN s.key, s.gateway, s.mode, s.port")).await?;
    for row in rows(sites) {
        sharing.sites.push((text(&row, 0), text(&row, 1), text(&row, 2), number(&row, 3) as u16));
    }
    Ok(sharing)
}

/// What the store holds of the membership when the writer starts.
pub struct Persisted {
    mesh: Option<Founded>,
    members: HashSet<String>,
    /// The whole log, for the graph when it has none of it yet.
    entries: Vec<Entry>,
}

impl Persisted {
    pub fn of(log: &Log) -> Persisted {
        Persisted { mesh: log.entries().first().map(Founded::of), members: log.members().keys().cloned().collect(), entries: log.entries().to_vec() }
    }
}

/// The network the log in the store is of.
struct Founded {
    key: String,
    founder: String,
    at_ms: u64,
}

impl Founded {
    fn of(first: &Entry) -> Founded {
        Founded { key: first.hash(), founder: first.name.clone(), at_ms: first.ts_ms }
    }
}

/// The ordered writer, once the store has been read: `persisted` is what it held then; `rx` has
/// queued what changed meanwhile. Each write is tried until the store takes it; a write the store
/// refuses is logged and dropped, entries of the log alone are kept and go with the next ones.
pub async fn run_writer(call: Ctx, machine: String, persisted: Persisted, mut rx: mpsc::UnboundedReceiver<Write>) {
    {
        let Persisted { mesh, members, entries } = persisted;
        let mut writer = Writer { call, machine, mesh, members, reset: false, pending: Vec::new(), software: HashSet::new() };
        writer.project_if_missing(&entries).await;
        drop(entries);
        while let Some(write) = rx.recv().await {
            match write {
                Write::Log { reset, entries } => writer.log(reset, entries).await,
                Write::Software(node, software) => {
                    if writer.software.contains(&(node.clone(), software.clone())) {
                        continue;
                    }
                    match writer.software(&node, &software).await {
                        Ok(true) => drop(writer.software.insert((node, software))),
                        Ok(false) => {}
                        Err(error) => tracing::debug!(error = %error.message, "a member's software not recorded"),
                    }
                }
                Write::Setting(path, value) => {
                    if let Err(error) = call_patiently(&writer.call, SETTINGS_SET, json!({ "path": path, "value": value, "by": "mesh" })).await {
                        tracing::warn!(path, error = %error.message, "a mesh setting was not stored");
                    }
                }
                Write::Put(mut nodes, mut edges) => {
                    // Every sharing record hangs off this machine as well.
                    for node in &nodes {
                        if let (Some(label), Some(key)) = (node.get("label").and_then(Value::as_str), node.get("key").and_then(Value::as_str)) {
                            edges.push(json!({ "from": crate::store::node(label, key), "rel": "ON", "to": crate::store::node("Machine", &writer.machine) }));
                        }
                    }
                    nodes.retain(|node| node.get("label").and_then(Value::as_str) != Some("Machine"));
                    if let Err(error) = writer.put(nodes, edges, cortex_protocol::contracts::now_ms()).await {
                        tracing::warn!(error = %error.message, "a sharing record was not stored");
                    }
                }
                Write::Retire(refs, reason) => writer.retire(refs, reason, None).await,
                Write::Append(topic, records, days) => {
                    if let Err(error) = append(&writer.call, topic, records, days).await {
                        tracing::warn!(topic, error = %error.message, "a mesh history record was not stored");
                    }
                }
            }
        }
    }
}

struct Writer {
    call: Ctx,
    machine: String,
    /// The network the stream holds the log of, and its members.
    mesh: Option<Founded>,
    members: HashSet<String>,
    /// Entries the store did not take yet, and whether they take the place of what it holds.
    reset: bool,
    pending: Vec<Entry>,
    /// Members' software already written for this mesh.
    software: HashSet<(String, String)>,
}

pub fn node(label: &str, key: &str) -> Value {
    json!({ "label": label, "key": key })
}

impl Writer {
    /// New entries: appended to the stream (the log of another network is a reset, then the whole of
    /// it), and the graph follows.
    async fn log(&mut self, reset: bool, entries: Vec<Entry>) {
        if reset {
            self.reset = true;
            self.pending.clear();
        }
        self.pending.extend(entries);
        let records: Vec<Value> = self.reset.then(|| json!({ "reset": true })).into_iter().chain(self.pending.iter().map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null))).collect();
        if let Err(error) = append(&self.call, MEMBERS_TOPIC, records, MEMBERS_DAYS).await {
            tracing::warn!(error = %error.message, "the membership log was not stored; it is written again with the next change");
            return;
        }
        let entries = std::mem::take(&mut self.pending);
        let before = std::mem::take(&mut self.reset).then(|| (self.mesh.take(), std::mem::take(&mut self.members)));
        if self.mesh.is_none() {
            self.mesh = entries.first().map(Founded::of);
        }
        for entry in &entries {
            match entry.kind.as_str() {
                "add" => drop(self.members.insert(entry.node.clone())),
                "revoke" => drop(self.members.remove(&entry.node)),
                _ => {}
            }
        }
        if let Some((Some(left), members)) = before
            && self.mesh.as_ref().is_none_or(|mesh| mesh.key != left.key)
        {
            self.software.clear();
            let mut refs = vec![node("Mesh", &left.key)];
            refs.extend(members.iter().filter(|member| !self.members.contains(*member)).map(|member| node("Member", member)));
            self.retire(refs, "left", None).await;
        }
        if let Err(error) = self.project(&entries).await {
            tracing::warn!(error = %error.message, "the membership graph was not brought up to date");
        }
    }

    /// The graph of the membership follows these entries, each change at its own time.
    async fn project(&self, entries: &[Entry]) -> Result<(), RpcError> {
        let Some(mesh) = &self.mesh else { return Ok(()) };
        let now = cortex_protocol::contracts::now_ms();
        let mesh_node = json!({ "label": "Mesh", "key": mesh.key, "props": { "founder": mesh.founder, "founded_ms": mesh.at_ms } });
        let on = json!({ "from": node("Mesh", &mesh.key), "rel": "ON", "to": node("Machine", &self.machine) });
        for entry in entries {
            let at = entry.ts_ms.min(now);
            let member = match entry.kind.as_str() {
                "add" => json!({ "label": "Member", "key": entry.node, "props": { "added_ms": entry.ts_ms, "added_by": entry.by }, "temporal": { "name": entry.name } }),
                "rename" => json!({ "label": "Member", "key": entry.node, "temporal": { "name": entry.name } }),
                "revoke" => {
                    self.retire(vec![node("Member", &entry.node)], "revoked", Some(at)).await;
                    continue;
                }
                _ => continue,
            };
            let edge = json!({ "from": node("Member", &entry.node), "rel": "IN", "to": node("Mesh", &mesh.key) });
            self.put(vec![mesh_node.clone(), member], vec![on.clone(), edge], at).await?;
        }
        Ok(())
    }

    /// At start: the graph is built from the whole log when it has no node for this mesh yet
    /// (the first start with the store, or a write that failed).
    async fn project_if_missing(&self, entries: &[Entry]) {
        let Some(mesh) = &self.mesh else { return };
        let found = call_patiently(
            &self.call,
            methods::GRAPH_QUERY,
            json!({ "cypher": "MATCH (x:Mesh {key: $mesh})-[:ON]->(:Machine {key: $machine}) RETURN count(x)", "params": { "mesh": mesh.key, "machine": self.machine } }),
        )
        .await;
        let present = found.as_ref().ok().and_then(|v| v["rows"][0][0].as_u64()).unwrap_or(0) > 0;
        if !present && let Err(error) = self.project(entries).await {
            tracing::warn!(error = %error.message, "the membership graph was not built");
        }
    }

    /// Whether it was written (a node that is not a member of the log is not).
    async fn software(&self, member: &str, software: &str) -> Result<bool, RpcError> {
        let Some(mesh) = self.mesh.as_ref().filter(|_| self.members.contains(member)) else {
            return Ok(false);
        };
        let nodes = vec![json!({ "label": "Member", "key": member, "props": { "software": software } })];
        let edges = vec![json!({ "from": node("Member", member), "rel": "IN", "to": node("Mesh", &mesh.key) })];
        self.put(nodes, edges, cortex_protocol::contracts::now_ms()).await.map(|()| true)
    }

    async fn put(&self, nodes: Vec<Value>, edges: Vec<Value>, at_ms: u64) -> Result<(), RpcError> {
        call_patiently(&self.call, methods::GRAPH_PUT, json!({ "nodes": nodes, "edges": edges, "layer": "workspace", "at_ms": at_ms })).await.map(|_| ())
    }

    async fn retire(&self, refs: Vec<Value>, reason: &str, at_ms: Option<u64>) {
        let mut params = json!({ "refs": refs, "reason": reason });
        if let Some(at) = at_ms {
            params["at_ms"] = json!(at);
        }
        if let Err(error) = call_patiently(&self.call, methods::GRAPH_RETIRE, params).await {
            tracing::warn!(error = %error.message, "members not marked as gone in the graph");
        }
    }
}
