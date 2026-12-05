//! Where a session's model calls run. Decided here, by the host, never by the model: a person's
//! turn or an agent asks once (`mesh.place`), and from then on the frame routes that session's
//! model calls (its `cache_key` is the session id) to the chosen computer until `mesh.place.end`.
//!
//! The nearest free model wins: this computer first in every case, then the local network, then
//! remote members; among equally near ones the strongest (of one family, the larger weights: more
//! bits per weight or more parameters), then the faster one. A session goes to another computer
//! only when no model here is free. Only a model of the same family as this computer's, and
//! tagged for the session's work counts. A model is taken only when it is free: running nothing
//! (an agent must not slow another's tokens down) or, for a person's turn, nothing a person
//! waits for (the engine gives a person's request every step over agent work). A person's turn
//! waits for the first model to free up; an agent takes what is free now or stays queued here.

use crate::host::Client;
use crate::service::{Mesh, lock};
use cortex_protocol::contracts::mesh::{Capacity, CapacityParams, PlaceParams, Placement};
use cortex_protocol::contracts::model::{ModelInfo, Priority, SlotsResult};
use cortex_protocol::{RpcError, codes};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How often a waiting turn looks again.
const WAIT_STEP: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Placements {
    /// session id -> the member serving its model calls.
    pub placed: Mutex<HashMap<String, String>>,
    /// (node, model) -> the client connection the frame routes those sessions to.
    clients: Mutex<HashMap<(String, String), Arc<Client>>>,
}

pub(crate) struct Candidate {
    /// None: this computer.
    pub(crate) node: Option<String>,
    name: String,
    model_id: String,
    /// The model on that computer (its card's `plugin`); empty for this computer's.
    pub(crate) plugin: String,
    /// How near it is ([`Mesh::tier_of`]): 0 this app's own model, 1 another app on this computer,
    /// 2 local network, 3 remote.
    tier: u8,
    /// The model's files on disk: within one family, the larger the stronger.
    pub(crate) weights: u64,
    tok_s: f64,
}

/// Best first: the nearest computer, then the strongest model, then the faster one.
pub(crate) fn best_first(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    a.tier.cmp(&b.tier).then(b.weights.cmp(&a.weights)).then(b.tok_s.partial_cmp(&a.tok_s).unwrap_or(std::cmp::Ordering::Equal))
}

struct Local {
    family: String,
    tags: Vec<String>,
    weights: u64,
    tok_s: f64,
    busy: u32,
    busy_foreground: u32,
    queued: u32,
    queued_foreground: u32,
}

impl Mesh {
    /// This computer's own model as it stands now (None: no model serving here).
    async fn local_model(&self) -> Option<Local> {
        let ctx = self.ctx.get()?;
        // A borrowed category is a member's model already: it counts as not local.
        if lock(&self.borrows).contains_key(cortex_protocol::contracts::model::CATEGORY) {
            return None;
        }
        let info: ModelInfo = serde_json::from_value(ctx.call(cortex_protocol::contracts::model::methods::INFO, json!({})).await.ok()?).ok()?;
        // Another app's model on this machine, borrowed by this one's model plugin: not local.
        if info.borrowed() || self.is_handed(&info.tags) {
            return None;
        }
        let slots: SlotsResult = serde_json::from_value(ctx.call(cortex_protocol::contracts::model::methods::SLOTS, json!({})).await.ok()?).ok()?;
        // The slots carry the recent throughput (`model.metrics` is optional).
        let tok_s = slots.metrics.as_ref().map_or(0.0, |metrics| metrics.decode_tps_per_stream);
        Some(Local {
            family: info.family,
            tags: info.tags,
            weights: info.file_bytes,
            tok_s,
            busy: slots.busy,
            busy_foreground: slots.slots.iter().filter(|slot| slot.busy && slot.priority == Some(Priority::Foreground)).count() as u32,
            queued: slots.queued,
            queued_foreground: slots.queued_by_priority.foreground,
        })
    }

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

    /// Reachable members with a model of `family` (any family when None), tagged for `tag`, that
    /// no session of ours is placed on: each member's first such model. Whether the model is free now, and how strong it is, are asked live
    /// ([`Self::free_weights`]) of a member whose card shows it free: a card's load is seconds old.
    pub(crate) fn candidates(&self, family: Option<&str>, tag: &str) -> Vec<Candidate> {
        let me = self.me.hex();
        let cards = lock(&self.cards).clone();
        let conns = self.connections();
        let placed = lock(&self.placements.placed).clone();
        let found: Vec<Candidate> = self
            .members()
            .into_values()
            .filter(|member| member.node != me)
            .filter_map(|member| {
                let connection = conns.get(&member.node)?;
                let card = cards.get(&member.node)?;
                let model = card.models.iter().find(|model| family.is_none_or(|family| family.is_empty() || model.family == family) && model.tags.iter().any(|own| own == tag))?;
                if placed.values().any(|node| *node == member.node) {
                    return None;
                }
                let tier = self.tier_of(member.local, card, connection);
                Some(Candidate { node: Some(member.node.clone()), name: member.name.clone(), model_id: model.model_id.clone(), plugin: model.plugin.clone(), tier, weights: 0, tok_s: model.tok_s })
            })
            .collect();
        found
    }

    /// The size of a member's model when it runs nothing now (None: busy or not answering).
    pub(crate) async fn free_weights(&self, node: &str, plugin: &str) -> Option<u64> {
        let fresh = self.call_member(node, "mesh.card", json!({}), None, CancellationToken::new()).await.ok()?;
        let model = fresh.get("models")?.as_array()?.iter().find(|model| model.get("plugin").and_then(Value::as_str) == Some(plugin))?;
        if model.get("slots_busy").and_then(Value::as_u64) != Some(0) || model.get("queued").and_then(Value::as_u64) != Some(0) {
            return None;
        }
        let info: ModelInfo =
            serde_json::from_value(self.call_member(node, cortex_protocol::contracts::model::methods::INFO, crate::card::for_model(plugin), None, CancellationToken::new()).await.ok()?).ok()?;
        Some(info.file_bytes)
    }

    /// Free members' models of `family` tagged for `tag`, best first.
    async fn free_candidates(&self, family: Option<&str>, tag: &str) -> Vec<Candidate> {
        let mut free = Vec::new();
        for mut candidate in self.candidates(family, tag) {
            let Some(node) = candidate.node.clone() else { continue };
            // A member whose card shows its model busy is not asked (a waiting session asked
            // every member every second; a change of load reaches here within seconds,
            // `Mesh::push_card`).
            let shown_free =
                lock(&self.cards).get(&node).and_then(|card| card.models.iter().find(|model| model.plugin == candidate.plugin)).is_some_and(|model| model.slots_busy == 0 && model.queued == 0);
            if !shown_free {
                continue;
            }
            if let Some(weights) = self.free_weights(&node, &candidate.plugin).await {
                candidate.weights = weights;
                free.push(candidate);
            }
        }
        free.sort_by(best_first);
        free
    }

    /// How many members could take a session's model calls for `tag` now.
    pub async fn capacity(&self, params: CapacityParams) -> Capacity {
        let family = self.local_model().await.map(|local| local.family);
        let names: Vec<String> = self.free_candidates(family.as_deref(), &params.tag).await.into_iter().map(|candidate| candidate.name).collect();
        Capacity { free: names.len() as u32, names }
    }

    pub async fn place(self: &Arc<Self>, params: PlaceParams, cancel: CancellationToken) -> Result<Placement, RpcError> {
        if params.session_id.is_empty() {
            return Err(RpcError::invalid_params("session_id must not be empty"));
        }
        loop {
            // Placed already, on a member still here: keep it (a resumed run).
            let current = lock(&self.placements.placed).get(&params.session_id).cloned();
            if let Some(node) = current {
                if self.connection(&node).is_some() {
                    let member = self.member(&node);
                    let model = lock(&self.cards).get(&node).and_then(|card| card.models.iter().find(|model| model.tags.contains(&params.tag)).cloned()).unwrap_or_default();
                    let tier = self.connection(&node).map(|connection| if Self::path_of(&connection).0 == "lan" { "lan" } else { "remote" }).unwrap_or("remote");
                    return Ok(Placement {
                        node: Some(node.clone()),
                        name: member.map(|member| member.name).unwrap_or_default(),
                        model_id: model.model_id,
                        plugin: model.plugin,
                        tier: tier.to_owned(),
                    });
                }
                self.place_end(&params.session_id).await;
            }
            let local = self.local_model().await;
            let family = local.as_ref().map(|local| local.family.clone());
            let mut options = self.free_candidates(family.as_deref(), &params.tag).await;
            if !params.remote_only
                && let Some(local) = local.as_ref().filter(|local| local.tags.contains(&params.tag))
            {
                // A person's turn: free unless another person's request runs or waits here. An
                // agent: free only when nothing runs here at all.
                let free = if params.wait { local.busy_foreground == 0 && local.queued_foreground == 0 } else { local.busy == 0 && local.queued == 0 };
                if free {
                    options.push(Candidate { node: None, name: self.name(), model_id: String::new(), plugin: String::new(), tier: 0, weights: local.weights, tok_s: local.tok_s });
                    options.sort_by(best_first);
                }
            }
            for candidate in options {
                let Some(node) = candidate.node else {
                    return Ok(Placement { node: None, name: candidate.name, model_id: String::new(), plugin: String::new(), tier: "local".to_owned() });
                };
                match self.bind(&params.session_id, &node, &candidate.plugin).await {
                    Ok(()) => {
                        tracing::info!(session = %params.session_id, member = %candidate.name, "a session's model calls go to a member");
                        self.notify("placed");
                        return Ok(Placement {
                            node: Some(node),
                            name: candidate.name,
                            model_id: candidate.model_id,
                            plugin: candidate.plugin,
                            tier: match candidate.tier {
                                1 => "machine".to_owned(),
                                2 => "lan".to_owned(),
                                _ => "remote".to_owned(),
                            },
                        });
                    }
                    Err(error) => tracing::debug!(member = %candidate.name, %error, "could not route a session to a member"),
                }
            }
            // Nothing to wait for: no model here and no member with one (the call fails or
            // queues as it would without the mesh).
            let any_model = local.is_some() || lock(&self.cards).values().any(|card| card.models.iter().any(|model| model.tags.contains(&params.tag)));
            if !params.wait || !any_model {
                // Nothing free: the call runs here, queued behind what runs (or, for an agent whose
                // queue here is full, it stays queued).
                return Ok(Placement { node: None, name: self.name(), model_id: String::new(), plugin: String::new(), tier: if local.is_some() { "local".to_owned() } else { String::new() } });
            }
            tokio::select! {
                _ = tokio::time::sleep(WAIT_STEP) => {}
                _ = cancel.cancelled() => return Err(RpcError::new(codes::CANCELLED, "cancelled while waiting for a free model")),
            }
        }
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
