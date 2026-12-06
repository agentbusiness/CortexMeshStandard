//! Where a claimed session's model calls go. A claim (`claims.rs`) asks the computers that serve
//! the call's tag for one slot, and the computer that grants it decides; this module only carries
//! the outcome out: the frame routes that session's model calls (their `cache_key` is the session
//! id) to the granting member until the session's next claim lands elsewhere or its run ends
//! (`mesh.place.end`). Nothing here chooses a computer.

use crate::host::Client;
use crate::service::{Mesh, lock};
use cortex_protocol::{RpcError, codes};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Placements {
    /// session id -> the member serving its model calls.
    pub placed: Mutex<HashMap<String, String>>,
    /// (node, model) -> the client connection the frame routes those sessions to.
    clients: Mutex<HashMap<(String, String), Arc<Client>>>,
}

impl Mesh {
    /// The model of this computer's own (not a borrowed one) a claim for `tag` takes: the one named
    /// `plugin`, or with no name the first tagged for it; None when it does not serve `tag`.
    pub async fn local_serves(&self, plugin: &str, tag: &str) -> Option<String> {
        let ctx = self.ctx.get()?;
        if lock(&self.borrows).contains_key(cortex_protocol::contracts::model::CATEGORY) {
            return None;
        }
        crate::card::local_models(ctx)
            .await
            .into_iter()
            .find(|(own, info)| (plugin.is_empty() || own == plugin) && info.tags.iter().any(|own_tag| own_tag == tag) && !self.is_handed(&info.tags))
            .map(|(own, _)| own)
    }

    /// Route one session's model calls to a member's model `plugin`: the client serving `model` for
    /// sessions (one per member's model, opened on first use; its calls name the model), then the
    /// frame's session route.
    pub(crate) async fn bind(self: &Arc<Self>, session_id: &str, node: &str, plugin: &str) -> Result<(), RpcError> {
        let key = (node.to_owned(), plugin.to_owned());
        let client = lock(&self.placements.clients).get(&key).cloned();
        let client = match client {
            Some(client) if !client.stop.is_cancelled() => client,
            _ => {
                let provides = self.member_provides(node, cortex_protocol::contracts::model::CATEGORY).await?;
                if provides.is_empty() {
                    return Err(RpcError::new(codes::UNAVAILABLE, "the member's model is not serving"));
                }
                let mesh = self.clone();
                let gone = key.clone();
                let client = Arc::new(self.serve_from(node, plugin, provides, crate::borrow::SESSIONS, false, Box::new(move || mesh.client_closed(&gone))).await?);
                lock(&self.placements.clients).insert(key, client.clone());
                client
            }
        };
        let ctx = self.ctx()?;
        ctx.call(cortex_protocol::contracts::frame::methods::ROUTE_SET, json!({"category": cortex_protocol::contracts::model::CATEGORY, "key": session_id, "instance": client.instance})).await?;
        lock(&self.placements.placed).insert(session_id.to_owned(), node.to_owned());
        Ok(())
    }

    /// The session's model calls stay here again.
    pub async fn place_end(&self, session_id: &str) {
        let node = lock(&self.placements.placed).remove(session_id);
        let Some(node) = node else { return };
        if let Some(ctx) = self.ctx.get() {
            let _ = ctx.call(cortex_protocol::contracts::frame::methods::ROUTE_CLEAR, json!({"category": cortex_protocol::contracts::model::CATEGORY, "key": session_id})).await;
        }
        let others = lock(&self.placements.placed).values().any(|placed| *placed == node);
        if !others {
            lock(&self.placements.clients).retain(|(member, _), client| {
                let keep = *member != node;
                if !keep {
                    client.stop.cancel();
                }
                keep
            });
        }
        self.notify("placed");
    }

    /// A member went away: the sessions placed on it run here from their next call (the frame
    /// drops the routes when the client closes).
    pub fn member_gone(&self, node: &str) {
        let sessions: Vec<String> = lock(&self.placements.placed).iter().filter(|(_, placed)| *placed == node).map(|(session, _)| session.clone()).collect();
        if sessions.is_empty() {
            return;
        }
        lock(&self.placements.placed).retain(|_, placed| placed != node);
        lock(&self.placements.clients).retain(|(member, _), client| {
            let keep = member != node;
            if !keep {
                client.stop.cancel();
            }
            keep
        });
        tracing::info!(member = %&node[..node.len().min(10)], sessions = sessions.len(), "a lender went away; its sessions' model calls run here");
        self.notify("placed");
    }

    fn client_closed(&self, key: &(String, String)) {
        let node = key.0.as_str();
        let removed = lock(&self.placements.clients).remove(key).is_some();
        let had = {
            let mut placed = lock(&self.placements.placed);
            let before = placed.len();
            placed.retain(|_, placed| placed != node);
            before != placed.len()
        };
        if removed || had {
            self.notify("placed");
        }
    }

    pub fn placed(&self) -> Vec<cortex_protocol::contracts::mesh::Placed> {
        let members = self.members();
        lock(&self.placements.placed)
            .iter()
            .map(|(session_id, node)| cortex_protocol::contracts::mesh::Placed {
                session_id: session_id.clone(),
                node: node.clone(),
                name: members.get(node).map(|member| member.name.clone()).unwrap_or_default(),
            })
            .collect()
    }
}
