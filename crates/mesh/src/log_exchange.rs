//! How the members' copies of the membership log become one ([`crate::members`]).
//!
//! - **A change travels on its own.** Whoever adds an entry gives it to the members it is
//!   connected to (`mesh.log.put`), and each one passes on what was new to it: an entry is with
//!   everyone that is there in a few steps.
//! - **Two copies are compared** whenever two members become neighbours ([`Mesh::compare_log`]): each says its
//!   heads (`mesh.log.heads`), and only when they differ the entries one of the two lacks travel
//!   (`mesh.log.pull`, `mesh.log.put`), in parts, however many they are.
//! - **Another network's log** is read whole, and only when one of the two linked the other in
//!   ([`crate::members::Log::link`]); a member that moved onto another log tells the others to
//!   compare (`mesh.log.changed`).
//!
//! **Removals come first.** A computer that was off does not know who was taken out meanwhile. Until
//! it compared its log with one other member after it started or woke, it answers no member's
//! request but these ([`Mesh::log_compared`]); the first request waits for that no longer than
//! [`FIRST_LOOK`], so a computer that meets nobody else still serves.

use crate::members::{Entry, Log};
use crate::service::{Mesh, lock};
use cortex_protocol::RpcError;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Entries in one message.
pub(crate) const PART: usize = 500;
/// How long a member has to take a message. A member that took the stream and never answered held
/// everything after it.
const ANSWER: Duration = Duration::from_secs(10);
/// The longest a request waits for the first comparison after a start.
const FIRST_LOOK: Duration = Duration::from_secs(3);

impl Mesh {
    /// What changed here since the members were last told, to every connected one but `except` (the
    /// one it came from).
    pub async fn spread_log(&self, except: Option<&str>) {
        let (network, told) = {
            let mut log = lock(&self.log);
            (log.id().unwrap_or_default().to_owned(), log.untold())
        };
        let Some((moved, entries)) = told else { return };
        let nodes: Vec<String> = self.connections().into_keys().filter(|node| !self.local_only(node) && except != Some(node.as_str())).collect();
        futures_util::future::join_all(nodes.iter().map(|node| async {
            if moved {
                let _ = self.ask_soon(node, "mesh.log.changed", json!({})).await;
            } else if self.put_entries(node, &network, &entries).await {
                self.compare_log(node).await;
            }
        }))
        .await;
    }

    async fn ask_soon(&self, node: &str, method: &str, params: Value) -> Option<Value> {
        tokio::time::timeout(ANSWER, self.call_connected(node, method, params, None, CancellationToken::new())).await.ok()?.ok()
    }

    /// Give a member entries; true when it lacks some that come before them.
    async fn put_entries(&self, node: &str, network: &str, entries: &[Entry]) -> bool {
        for part in entries.chunks(PART) {
            match self.ask_soon(node, "mesh.log.put", json!({ "network": network, "entries": part })).await {
                Some(answer) if answer["lacking"] == json!(true) => return true,
                Some(_) => {}
                None => return false,
            }
        }
        false
    }

    /// Compare this log with a connected member's, and give each other what is lacking.
    pub(crate) async fn compare_log(&self, node: &str) {
        if !self.loaded() || self.local_only(node) {
            return;
        }
        let Some(theirs) = self.ask_soon(node, "mesh.log.heads", json!({ "network": lock(&self.log).id() })).await else { return };
        let network = theirs["network"].as_str().unwrap_or_default().to_owned();
        let (same, equal, i_took_theirs, have) = {
            let log = lock(&self.log);
            let heads: Vec<String> = serde_json::from_value(theirs["heads"].clone()).unwrap_or_default();
            (log.id() == Some(network.as_str()), log.heads() == heads, log.linked(&network), log.have())
        };
        if network.is_empty() {
            return;
        }
        if same && equal {
            self.compared.send_replace(true);
            return;
        }
        if same {
            let Some((entries, have)) = self.pull_log(node, &have).await else { return };
            self.log_received(node, &network, entries);
            let lacking = lock(&self.log).missing(&have);
            self.put_entries(node, &network, &lacking).await;
        } else if theirs["linked"] == json!(true) {
            let Some((entries, _)) = self.pull_log(node, &[]).await else { return };
            let moved = lock(&self.log).move_onto(&self.me, entries);
            match moved {
                Some(true) => {
                    tracing::info!("this network was linked into another; every member of both is on it now");
                    self.log_changed();
                }
                Some(false) => drop(self.ask_soon(node, "mesh.log.changed", json!({})).await),
                None => return,
            }
        } else if i_took_theirs {
            let _ = self.ask_soon(node, "mesh.log.changed", json!({})).await;
        }
        self.compared.send_replace(true);
        Box::pin(self.spread_log(Some(node))).await;
    }

    /// The entries a member holds that a copy saying `have` lacks, however long they take, and what
    /// it has itself.
    pub(crate) async fn pull_log(&self, node: &str, have: &[String]) -> Option<(Vec<Entry>, Vec<String>)> {
        let (parts, mut came) = mpsc::unbounded_channel::<Value>();
        let answer = self.call_connected(node, "mesh.log.pull", json!({ "have": have }), Some(parts), CancellationToken::new()).await.ok()?;
        let mut entries: Vec<Entry> = Vec::new();
        while let Some(mut part) = came.recv().await {
            entries.extend(serde_json::from_value::<Vec<Entry>>(part["entries"].take()).ok()?);
        }
        Some((entries, serde_json::from_value(answer["have"].clone()).unwrap_or_default()))
    }

    /// What this copy is, for a member that compares (`mesh.log.heads`): `network` is the member's.
    pub(crate) fn log_heads(&self, params: &Value) -> Value {
        let log = lock(&self.log);
        json!({ "network": log.id(), "heads": log.heads(), "linked": params["network"].as_str().is_some_and(|theirs| log.linked(theirs)) })
    }

    /// A member's entries of `network` arrived: they are taken in and passed on. True when some
    /// follow entries this copy lacks.
    pub(crate) fn log_received(&self, node: &str, network: &str, entries: Vec<Entry>) -> bool {
        if !self.loaded() || lock(&self.log).id() != Some(network) {
            // Another network's, or this computer reads its own still: the two are compared.
            return true;
        }
        let taken = lock(&self.log).take(entries);
        match taken {
            Ok(taken) => {
                if !taken.new.is_empty() {
                    self.log_changed();
                }
                taken.lacking
            }
            Err(error) => {
                tracing::warn!(%error, node = %&node[..node.len().min(10)], "a member's entries were not taken");
                false
            }
        }
    }

    /// The log changed here by what another copy held: it is stored, a computer taken out of its
    /// network forgets it, and a removed member loses its connection.
    pub(crate) fn log_changed(&self) {
        if !self.in_log(&self.me.hex()) {
            tracing::info!("this computer was removed from its network");
            self.forget_network();
            return;
        }
        self.save_log();
        self.notify("members");
        self.close_removed();
    }

    /// The entries of a joiner's new network, read from the inviter it just paired with.
    pub(crate) async fn read_new_log(&self, inviter: &str, network: &str) -> Result<(), String> {
        let (entries, _) = self.pull_log(inviter, &[]).await.ok_or("the other computer let this one in, but its list of members could not be read; try again")?;
        self.adopt_log(network, entries)
    }

    /// Wait for the first comparison after a start or a wake (see the module).
    pub(crate) async fn log_compared(&self) {
        let mut compared = self.compared.subscribe();
        if tokio::time::timeout(FIRST_LOOK, compared.wait_for(|compared| *compared)).await.is_err() {
            self.compared.send_replace(true);
        }
    }

    /// A joiner takes the inviter's log as its own network's. One already in a network with other
    /// members links that network in: every member of both ends up on it.
    fn adopt_log(&self, network: &str, entries: Vec<Entry>) -> Result<(), String> {
        lock(&self.log).adopt(&self.me, network, entries)?;
        self.save_log();
        self.notify("members");
        Ok(())
    }

    /// Nothing is known of the members yet, or not since this computer slept.
    pub(crate) fn look_again(&self) {
        self.compared.send_replace(false);
    }

    /// Forget the log (this node left its network).
    pub(crate) fn drop_log(&self) {
        *lock(&self.log) = Log::forgotten();
    }
}

/// The method's own kind of request: it is answered before the logs were compared.
pub(crate) fn before_all(method: &str) -> bool {
    matches!(method, "mesh.log.heads" | "mesh.log.pull" | "mesh.log.put" | "mesh.log.changed" | "mesh.near" | "mesh.news" | "mesh.news.compare" | "mesh.news.get" | "mesh.card.push" | "mesh.card")
}

/// Why a member's message could not be read.
pub(crate) fn unreadable(error: &serde_json::Error) -> RpcError {
    RpcError::invalid_params(format!("the message could not be read: {error}"))
}
