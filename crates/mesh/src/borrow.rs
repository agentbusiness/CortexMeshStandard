//! Borrowing: a member's model serves here. The app routes the category to the member while the
//! route stands ([`crate::Host::route`]; with a frame, [`crate::frame`]). Two shapes:
//!
//! - a whole category (`start_borrow`): this node has no model plugin installed, so a member's
//!   serves every session here (a node's own model is never set aside);
//! - one session (`place.rs`): the client says hello with scope `sessions`, and only the sessions
//!   the frame routes to it (`frame.route.set`) reach the member; this node's own model keeps
//!   serving everything else.
//!
//! A third shape is the handover ([`crate::handover`], `hand_over` below): the client says hello
//! with scope `handover`, the frame stops this node's model plugin while the client is connected,
//! and the app that serves its tags first serves the category.
//!
//! Closing the client ends it: the frame routes the category to its own plugin again.

use crate::host::{Client, Route};
use crate::service::{Mesh, lock};
use cortex_protocol::contracts::mesh::UsedModel;
use cortex_protocol::contracts::model::{self, SlotsResult};
use cortex_protocol::{RpcError, codes};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// A route's scope that serves only the sessions routed to it.
pub const SESSIONS: &str = "sessions";
/// A route's scope that stops this app's own plugin of the category while it stands.
pub const HANDOVER: &str = "handover";

pub struct Borrow {
    pub category: String,
    pub node: String,
    /// The member's model the calls name (handover only; empty otherwise).
    pub plugin: String,
    /// This app's own model is stopped for it ([`crate::handover`]).
    pub handover: bool,
    pub provides: Vec<String>,
    stop: CancellationToken,
}

impl Borrow {
    pub fn stop(&self) {
        self.stop.cancel();
    }
}

impl Mesh {
    /// Start serving `category` here from the member `node`'s model `plugin` (its card's name for
    /// it; empty for a category that is not a model), for every session.
    pub async fn start_borrow(self: &Arc<Self>, category: &str, node: &str, plugin: &str) -> Result<Vec<String>, RpcError> {
        let member = self.member(node).ok_or_else(|| RpcError::not_found("no such member"))?;
        if category != cortex_protocol::contracts::model::CATEGORY {
            return Err(RpcError::new(codes::CONTRACT_VIOLATION, format!("`{category}` is not something members lend")));
        }
        let provides = self.member_provides(node, category).await?;
        if provides.is_empty() {
            return Err(RpcError::new(codes::UNAVAILABLE, format!("{} has no plugin serving `{category}` now", member.name)));
        }
        self.stop_borrow(category);
        // Every machine runs its own model: a whole category is borrowed only where no plugin of
        // it is installed (the frame lets a client take a category over only then).
        if self.has_own(category).await {
            return Err(RpcError::new(codes::UNAVAILABLE, format!("this machine has its own `{category}` plugin; single sessions go to members instead")));
        }
        let category_owned = category.to_owned();
        let mesh = self.clone();
        let client = self.serve_from(node, plugin, provides.clone(), "", true, Box::new(move || mesh.borrow_ended(&category_owned))).await?;
        let borrow = Borrow { category: category.to_owned(), node: node.to_owned(), plugin: String::new(), handover: false, provides: provides.clone(), stop: client.stop };
        lock(&self.borrows).insert(category.to_owned(), borrow);
        self.notify("serving");
        Ok(provides)
    }

    /// The methods a member's plugin of `category` serves now.
    pub async fn member_provides(&self, node: &str, category: &str) -> Result<Vec<String>, RpcError> {
        let answer = self.call_member(node, "mesh.provides", json!({"category": category}), None, CancellationToken::new()).await?;
        Ok(serde_json::from_value(answer.get("provides").cloned().unwrap_or(Value::Null)).unwrap_or_default())
    }

    /// Serve the model here from the member `node`, whose calls name the member's model `plugin`
    /// (when not empty: a member may lend several), through the app ([`crate::Host::route`]).
    /// `scope`: empty takes the model over, [`SESSIONS`] serves only routed sessions,
    /// [`HANDOVER`] stops this app's own model meanwhile. `events`: the member's model events are
    /// published here too. `ended` runs when the route ends.
    pub(crate) async fn serve_from(self: &Arc<Self>, node: &str, plugin: &str, provides: Vec<String>, scope: &str, events: bool, ended: Box<dyn FnOnce() + Send>) -> Result<Client, RpcError> {
        let ctx = self.ctx()?;
        let route =
            Route { category: model::CATEGORY.to_owned(), contract: model::CONTRACT.to_owned(), node: node.to_owned(), plugin: plugin.to_owned(), provides, scope: scope.to_owned(), events, ended };
        match ctx.route(self, route) {
            Some(opening) => opening.await,
            None => Err(RpcError::new(codes::UNAVAILABLE, "this app does not serve a member's model in its own place")),
        }
    }

    /// Whether a plugin of `category` is installed here itself (whatever its state).
    pub async fn has_own(&self, category: &str) -> bool {
        let Some(ctx) = self.ctx.get() else { return false };
        crate::card::plugins(ctx).await.iter().any(|plugin| plugin.category == category && crate::card::own(plugin))
    }

    /// Stop serving `category` from a member; the frame's own plugin serves it again.
    pub fn stop_borrow(&self, category: &str) -> bool {
        let removed = lock(&self.borrows).remove(category);
        match removed {
            Some(borrow) => {
                borrow.stop();
                self.notify("serving");
                true
            }
            None => false,
        }
    }

    /// The handover of this app's model ([`crate::handover`]), each round. When apps before this
    /// one serve its tags and it has finished what it runs, the frame stops its model plugin for as
    /// long as this connection lasts, and every call of the category goes to the serving app's
    /// model. Nothing is recorded: a closed connection (the other app gone, this mesh or frame
    /// restarted) starts the plugin again, and the next round looks again.
    pub async fn hand_over(self: &Arc<Self>) {
        let Some(ctx) = self.ctx.get().cloned() else { return };
        let current = lock(&self.borrows).get(model::CATEGORY).filter(|borrow| borrow.handover).map(|borrow| (borrow.node.clone(), borrow.plugin.clone()));
        if let Some(current) = current {
            let handed = lock(&self.handed).iter().next().map(|(plugin, used)| (plugin.clone(), used.clone()));
            let server = handed.as_ref().and_then(|(_, used)| self.server_for(used));
            match (handed, server) {
                (Some((plugin, used)), Some(server)) => {
                    if (server.node.clone(), server.model.plugin.clone()) != current
                        && let Err(error) = self.start_handover(&server.node, &server.model.plugin, &plugin, used).await
                    {
                        tracing::warn!(%error, "the model stays with the app that serves it now");
                    }
                }
                _ => {
                    self.stop_borrow(model::CATEGORY);
                    lock(&self.handed).clear();
                    self.forget_card();
                    tracing::info!("no app before this one serves this app's model any more: it serves it itself again");
                }
            }
            return;
        }
        for (plugin, info) in crate::card::local_models(&ctx).await {
            if !self.is_handed(&info.tags) || self.model_in_use(&plugin) {
                continue;
            }
            let Some(slots) = ctx.call(model::methods::SLOTS, crate::card::for_model(&plugin)).await.ok().and_then(|value| serde_json::from_value::<SlotsResult>(value).ok()) else { continue };
            if slots.busy > 0 || slots.queued > 0 {
                continue;
            }
            let used = UsedModel { model_id: info.model_id, family: info.family, tags: info.tags, loaded: false, ctx_needed: info.ctx_total };
            let Some(server) = self.server_for(&used) else { continue };
            match self.start_handover(&server.node, &server.model.plugin, &plugin, used).await {
                Ok(()) => tracing::info!(model = %plugin, to = %server.model.plugin, "this app's model is handed over to an app that serves its tags first"),
                Err(error) => tracing::warn!(%error, "the model could not be handed over; this app keeps serving it"),
            }
            return;
        }
    }

    /// Serve the `model` category from the model `lane` of the app `node` in place of this app's
    /// model `plugin`. A connection that served it until now closes after the new one stands, so
    /// the plugin does not start in between.
    async fn start_handover(self: &Arc<Self>, node: &str, lane: &str, plugin: &str, used: UsedModel) -> Result<(), RpcError> {
        let provides = self.member_provides(node, model::CATEGORY).await?;
        if provides.is_empty() {
            return Err(RpcError::new(codes::UNAVAILABLE, "the app that serves this model has no model plugin serving now"));
        }
        let mesh = self.clone();
        let (ended_node, ended_lane) = (node.to_owned(), lane.to_owned());
        let client = self.serve_from(node, lane, provides.clone(), HANDOVER, false, Box::new(move || mesh.handover_ended(&ended_node, &ended_lane))).await?;
        let borrow = Borrow { category: model::CATEGORY.to_owned(), node: node.to_owned(), plugin: lane.to_owned(), handover: true, provides, stop: client.stop };
        let previous = lock(&self.borrows).insert(model::CATEGORY.to_owned(), borrow);
        if let Some(previous) = previous {
            previous.stop();
        }
        lock(&self.handed).insert(plugin.to_owned(), used);
        self.forget_card();
        self.notify("serving");
        Ok(())
    }

    /// The connection to the app serving this app's model closed (not one replaced by a newer).
    fn handover_ended(&self, node: &str, lane: &str) {
        let mut borrows = lock(&self.borrows);
        if borrows.get(model::CATEGORY).is_some_and(|borrow| borrow.node == node && borrow.plugin == lane) {
            borrows.remove(model::CATEGORY);
            drop(borrows);
            self.forget_card();
            self.notify("serving");
        }
    }

    fn borrow_ended(&self, category: &str) {
        let mut borrows = lock(&self.borrows);
        if borrows.contains_key(category) {
            borrows.remove(category);
            drop(borrows);
            self.notify("serving");
        }
    }
}
