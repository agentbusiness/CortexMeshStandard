//! Shared services (`cortex_protocol::contracts::service`): what this computer's plugins share, which
//! calls of a member are taken, and where a call of this computer goes. Sharing is always on;
//! there is nothing to set.
//!
//! - Each active plugin is asked `<category>.shares` once per build; what it declares is shown on
//!   the card and is all that members may call (besides the model, which has its own sharing).
//! - A member's call is taken when its method is declared and its verb's access is allowed for
//!   where the member is (`read` from anywhere; `edit` and `run` only from an app on this
//!   machine), or, for a call that names a scope the person shared explicitly, when the member's
//!   role on it allows the verb (`crate::shares`; the one way `edit` crosses computers). The mesh
//!   stamps who asked into the params as `caller`.
//! - A service for `peers` (`Share::audience`) is taken only from a member whose card shares the
//!   same service, and listed to this computer's apps only when this computer shares it too.
//! - Events: from each app on this machine that shares services, this mesh asks for those
//!   services' events (`mesh.events`) and publishes them on this frame as they come; that app's
//!   mesh sends only the events that name this app (`node`, `owner.node`).

use crate::host::Ctx;
use crate::service::{Mesh, lock};
use cortex_protocol::contracts::mesh::{Card, OfferedService, ServiceCallParams, ServiceCard, ServicesResult, offers};
use cortex_protocol::contracts::service::{self as svc, Access, Audience, Caller, Share, ShareList};
use cortex_protocol::{RpcError, codes};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How long a member has to say what it shares.
const SHARES_ASK: Duration = Duration::from_secs(3);
/// Members that are there but not connected, asked for each service they offer.
const SOME: usize = 3;
/// How long after an ask that went unanswered the member is asked again.
const SHARES_RETRY: Duration = Duration::from_secs(60);

/// A member's declarations: the card time they were read at, the shares, and when an unanswered
/// ask may be repeated.
type Theirs = (u64, Vec<Share>, Option<Instant>);

#[derive(Default)]
pub struct Services {
    /// `plugin_id@instance` -> what that plugin build shares.
    declared: Mutex<HashMap<String, Vec<Share>>>,
    /// A member's full declarations, by node, with the card time they were read at; when the
    /// last ask went unanswered, the moment it may be asked again.
    theirs: Mutex<HashMap<String, Theirs>>,
    /// The services' events heard from each app on this machine: the prefixes asked, and the
    /// stream's stop.
    listening: Mutex<HashMap<String, (Vec<String>, CancellationToken)>>,
}

impl Mesh {
    /// What this computer's active plugins share (asked once per plugin build).
    pub async fn local_shares(&self) -> Vec<Share> {
        let Some(ctx) = self.ctx.get().cloned() else { return Vec::new() };
        let plugins: Vec<(String, String)> = crate::card::plugins(&ctx)
            .await
            .into_iter()
            .filter(|plugin| plugin.state == cortex_protocol::contracts::frame::STATE_ACTIVE && crate::card::own(plugin))
            .map(|plugin| (format!("{}@{}", plugin.plugin_id, plugin.instance), plugin.category))
            .collect();
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (key, category) in plugins {
            seen.insert(key.clone());
            let known = lock(&self.services.declared).get(&key).cloned();
            // A plugin that did not answer in time is asked again on the next card, not kept as
            // sharing nothing for as long as it runs.
            let shares = match known {
                Some(shares) => shares,
                None => match ask_shares(&ctx, &category).await {
                    Some(shares) => {
                        lock(&self.services.declared).insert(key, shares.clone());
                        shares
                    }
                    None => Vec::new(),
                },
            };
            out.extend(shares);
        }
        lock(&self.services.declared).retain(|key, _| seen.contains(key));
        out.sort_by(|a, b| a.service.cmp(&b.service));
        out
    }

    pub fn service_cards(shares: &[Share]) -> Vec<ServiceCard> {
        shares
            .iter()
            .map(|share| ServiceCard { service: share.service.clone(), version: share.version, title: share.title.clone(), methods: share.methods.iter().map(|m| m.method.clone()).collect() })
            .collect()
    }

    /// Whether a member's call of `method` is taken; its params with `caller` stamped in.
    pub async fn accept_call(&self, node: &str, method: &str, mut params: Value) -> Result<Value, RpcError> {
        let refuse = |why: String| RpcError::new(codes::CONTRACT_VIOLATION, why);
        let access = svc::access_of(method).ok_or_else(|| refuse(format!("`{method}` is not shared with members")))?;
        let service = svc::service_of(method).unwrap_or("");
        let shares = self.local_shares().await;
        let Some(share) = shares.iter().find(|share| share.service == service && share.method(method).is_some()) else {
            return Err(refuse(format!("`{method}` is not shared with members")));
        };
        let local = self.is_local(node);
        // A scope the person shared explicitly is reached by its shares' roles (the one way
        // `edit` crosses computers); anything else by the rules from before.
        let by_share = !local && self.check_scoped(node, method, access, &params)?;
        if !access.from_anywhere() && !local && !by_share {
            return Err(refuse(format!("`{method}` {}s on this machine only for apps on this machine: work runs where its project is", access.as_str())));
        }
        let shares_it = |card: &Option<Card>| card.as_ref().is_some_and(|card| card.services.iter().any(|offered| offered.service == service));
        let mut card = lock(&self.cards).get(node).cloned();
        if share.audience == Audience::Peers && !shares_it(&card) {
            // The member calls a service for peers, so it says it shares it: the card held here
            // is older than the one it sends now, or never arrived. Its card is read from it
            // once before the call is refused (seen: two computers refused every call of a
            // computer whose card they lacked, every round).
            card = self.card_of_member(node).await.or(card);
            if !shares_it(&card) {
                return Err(refuse(format!("`{method}` answers only apps that share `{service}` themselves")));
            }
        }
        let theirs: Caller = params.get("caller").cloned().and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default();
        let mut caller = Caller {
            app: card.as_ref().map(|card| card.software.clone()).unwrap_or_default(),
            node: node.to_owned(),
            name: self.member(node).map(|member| member.name).unwrap_or_default(),
            local,
            session_id: theirs.session_id,
            by: theirs.by,
            person: None,
            person_key: String::new(),
        };
        // The person is stamped only from a pass that stands for this very connection; a
        // caller's own word about a person is dropped with the rest of its `caller`.
        if let Some(proof) = params.get("person_proof").cloned().and_then(|value| serde_json::from_value::<cortex_protocol::contracts::chat::PersonProof>(value).ok())
            && let Some(person) = crate::person::proof_stands(&proof, node, &self.me.hex(), cortex_protocol::contracts::now_ms())
        {
            caller.person = Some(person);
            caller.person_key = proof.key;
        }
        if !params.is_object() {
            params = json!({});
        }
        params["caller"] = serde_json::to_value(caller).unwrap_or(Value::Null);
        Ok(params)
    }

    /// Hear the events of the services an app on this machine shares (asked again when its card
    /// changes what it shares; stopped when it goes).
    pub fn listen_services(self: &std::sync::Arc<Self>, node: &str) {
        if !self.is_local(node) {
            return;
        }
        let mesh = self.clone();
        let node = node.to_owned();
        tokio::spawn(async move {
            let mut prefixes: Vec<String> = mesh.member_shares(&node).await.into_iter().map(|share| format!("{}.", share.service)).collect();
            prefixes.sort();
            prefixes.dedup();
            let stop = CancellationToken::new();
            {
                let mut listening = lock(&mesh.services.listening);
                if listening.get(&node).is_some_and(|(asked, token)| *asked == prefixes && !token.is_cancelled()) {
                    return;
                }
                if let Some((_, old)) = listening.remove(&node) {
                    old.cancel();
                }
                if prefixes.is_empty() {
                    return;
                }
                listening.insert(node.clone(), (prefixes.clone(), stop.clone()));
            }
            let (items_tx, mut items_rx) = mpsc::unbounded_channel::<Value>();
            let forward = {
                let ctx = mesh.ctx.get().cloned();
                tokio::spawn(async move {
                    while let Some(item) = items_rx.recv().await {
                        if let (Some(ctx), Some(topic), Some(data)) = (&ctx, item.get("topic").and_then(Value::as_str), item.get("data")) {
                            ctx.publish(topic, data.clone());
                        }
                    }
                })
            };
            let _ = mesh.call_member(&node, "mesh.events", json!({"prefixes": prefixes}), Some(items_tx), stop.clone()).await;
            forward.abort();
            // The stream ended: the next card asks again. (One asked anew has other prefixes.)
            let mut listening = lock(&mesh.services.listening);
            if listening.get(&node).is_some_and(|(asked, _)| *asked == prefixes) {
                listening.remove(&node);
            }
        });
    }

    /// An app that went: stop hearing its services' events.
    pub fn stop_listening(&self, node: &str) {
        if let Some((_, stop)) = lock(&self.services.listening).remove(node) {
            stop.cancel();
        }
    }

    /// A member's declarations, read again when its card changed. A member that does not answer
    /// within [`SHARES_ASK`] keeps the list read before (none the first time) and is asked again
    /// after [`SHARES_RETRY`]: one silent member must not hold every call of this computer (seen:
    /// each call handed to another app waited about 125 s, the time a dead connection takes to
    /// close), and one missed answer must not hide a member until its card changes (seen: two
    /// computers that asked each other just after one joined never listed each other).
    async fn member_shares(&self, node: &str) -> Vec<Share> {
        // A member that does not give its card by itself is asked for it first.
        self.card_of(node).await;
        let updated = lock(&self.cards).get(node).map(|card| card.updated_ms).unwrap_or(0);
        let known = lock(&self.services.theirs).get(node).cloned();
        if let Some((at, shares, retry)) = &known
            && *at == updated
            && retry.is_none_or(|retry| Instant::now() < retry)
        {
            return shares.clone();
        }
        let asked = tokio::time::timeout(SHARES_ASK, self.call_member(node, "mesh.shares", json!({}), None, CancellationToken::new())).await;
        let (shares, retry) = match asked {
            Ok(Ok(value)) => (serde_json::from_value::<ShareList>(value).map(|list| list.shares).unwrap_or_default(), None),
            _ => {
                tracing::info!(node = %&node[..node.len().min(10)], "a member did not say what it shares in time; its earlier list is kept and it is asked again later");
                (known.map(|(_, shares, _)| shares).unwrap_or_default(), Some(Instant::now() + SHARES_RETRY))
            }
        };
        lock(&self.services.theirs).insert(node.to_owned(), (updated, shares.clone(), retry));
        shares
    }

    /// A member's card read from it now (`mesh.card`), taken in as if it had pushed it; `None`
    /// when it does not answer within [`SHARES_ASK`] or its card cannot be read.
    pub(crate) async fn card_of_member(&self, node: &str) -> Option<Card> {
        let asked = tokio::time::timeout(SHARES_ASK, self.call_member(node, "mesh.card", json!({}), None, CancellationToken::new())).await;
        let card: Card = serde_json::from_value(asked.ok()?.ok()?).ok()?;
        self.card_received(node, card.clone());
        Some(card)
    }

    /// The services of this computer, of the apps on it and of the members it is connected to, and
    /// for each other service the network has, some of the members that offer it ([`SOME`]): a large
    /// network has the same services everywhere. Each with what a call from here may do there.
    pub async fn services(&self) -> ServicesResult {
        self.services_of(None, None).await
    }

    /// [`Mesh::services`], or one member's (`only`), or one service's (`service`): a call to a named
    /// member asks nothing of the others. The members are asked at once, not in turn.
    async fn services_of(&self, only: Option<&str>, service: Option<&str>) -> ServicesResult {
        let me = self.me.hex();
        let mut out: Vec<OfferedService> = self
            .local_shares()
            .await
            .into_iter()
            .map(|share| OfferedService { node: me.clone(), name: self.name(), here: true, local: true, reachable: true, share, access: vec![Access::Read, Access::Edit, Access::Run, Access::Send] })
            .collect();
        let mine: Vec<String> = out.iter().map(|offer| offer.share.service.clone()).collect();
        let members = self.members();
        let peers: Vec<(String, String, bool)> = self.offerers(only, service).into_iter().filter_map(|node| members.get(&node)).map(|member| (member.node.clone(), member.name.clone(), member.local)).collect();
        let asked = futures_util::future::join_all(peers.iter().map(|(node, ..)| async move { if self.online(node) { (true, self.member_shares(node).await) } else { (false, Vec::new()) } })).await;
        for ((node, name, local), (reachable, shares)) in peers.into_iter().zip(asked) {
            for share in shares {
                // A peers-only service is for the apps that share it too.
                if share.audience == Audience::Peers && !mine.contains(&share.service) {
                    continue;
                }
                let access = if local { vec![Access::Read, Access::Edit, Access::Run, Access::Send] } else { vec![Access::Read, Access::Send] };
                out.push(OfferedService { node: node.clone(), name: name.clone(), here: false, local, reachable, share, access });
            }
        }
        ServicesResult { services: out }
    }

    /// The members whose services are asked for (see [`Mesh::services`]).
    fn offerers(&self, only: Option<&str>, service: Option<&str>) -> Vec<String> {
        let me = self.me.hex();
        if let Some(node) = only {
            return if node == me { Vec::new() } else { vec![node.to_owned()] };
        }
        let connected = self.connections();
        let mut offerers: Vec<String> = self.read_cards(|cards| {
            let offers = |card: &Card| card.services.iter().any(|offered| service.is_none_or(|service| offered.service == service));
            cards.iter().filter(|(node, card)| connected.contains_key(*node) && offers(card)).map(|(node, _)| node.clone()).collect()
        });
        // How many more of each service's members are asked.
        let mut more: HashMap<String, usize> = HashMap::new();
        self.read_contacts(|contacts| {
            for (node, contact) in contacts.filter(|(node, _)| **node != me && !connected.contains_key(*node)) {
                let mut asked = false;
                for offered in contact.offers.iter().filter_map(|offer| offer.strip_prefix(offers::SERVICE)).filter(|offered| service.is_none_or(|service| *offered == service)) {
                    let some = more.entry(offered.to_owned()).or_default();
                    if *some < SOME {
                        *some += 1;
                        asked = true;
                    }
                }
                if asked {
                    offerers.push(node.clone());
                }
            }
        });
        offerers
    }

    /// One call of a shared service from this computer: to this app's own plugin, or to the
    /// provider the rules allow (`edit` and `run` on this machine only).
    pub async fn service_call(&self, mut params: ServiceCallParams, items: mpsc::UnboundedSender<Value>, cancel: CancellationToken) -> Result<Value, RpcError> {
        let access = svc::access_of(&params.method).ok_or_else(|| RpcError::invalid_params(format!("`{}` does not end with a shareable verb", params.method)))?;
        let service = svc::service_of(&params.method).unwrap_or("").to_owned();
        let me = self.me.hex();
        if !params.node.is_empty() {
            params.node = self.resolve_node(&params.node).ok_or_else(|| RpcError::not_found("no such member"))?;
        }
        let offered = self.services_of(Some(params.node.as_str()).filter(|node| !node.is_empty()), Some(&service)).await.services;
        let fits = |offer: &&OfferedService| offer.share.service == service && offer.share.method(&params.method).is_some() && offer.reachable;
        let chosen = if params.node.is_empty() {
            // This app first, then another app on this machine; a read may go anywhere.
            offered.iter().filter(fits).find(|o| o.here).or_else(|| offered.iter().filter(fits).find(|o| o.local)).or_else(|| if access.from_anywhere() { offered.iter().find(fits) } else { None })
        } else {
            offered.iter().filter(fits).find(|o| o.node == params.node)
        };
        let Some(offer) = chosen else {
            let where_ = if access.from_anywhere() { "on the network" } else { "on this machine" };
            return Err(RpcError::new(codes::UNAVAILABLE, format!("no app {where_} offers `{}` now", params.method)));
        };
        // An edit of a thing another computer shared (its scope in the params) goes there: that
        // computer checks the share's role.
        let shared_edit = access == Access::Edit && svc::scope_of(&params.params).is_some() && !params.node.is_empty();
        if !access.from_anywhere() && !offer.local && !shared_edit {
            return Err(RpcError::new(codes::CONTRACT_VIOLATION, format!("`{}` runs only on the machine where your work runs; {} is another computer", params.method, offer.name)));
        }
        if offer.node == me {
            let ctx = self.ctx()?;
            let mut call = ctx.call_stream(&params.method, params.params, true)?;
            loop {
                tokio::select! {
                    item = call.next() => match item {
                        Some(item) => { let _ = items.send(item); }
                        None => return call.finish().await,
                    },
                    _ = cancel.cancelled() => {
                        call.cancel();
                        return Err(RpcError::new(codes::CANCELLED, "cancelled"));
                    }
                }
            }
        }
        let node = offer.node.clone();
        self.call_member(&node, &params.method, params.params, Some(items), cancel).await
    }
}

/// What one plugin declares: nothing when it shares nothing (`unknown_method`) or what it said
/// cannot be read; `None` when it did not answer in time or failed otherwise, so that it is asked
/// again rather than kept as sharing nothing (seen: a plugin slow at start left its computer's
/// card without its services, and every member refused that computer's calls of them).
async fn ask_shares(ctx: &Ctx, category: &str) -> Option<Vec<Share>> {
    let method = format!("{category}.{}", svc::SHARES);
    let value = match tokio::time::timeout(Duration::from_secs(3), ctx.call(&method, json!({}))).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) if error.code == codes::UNKNOWN_METHOD => return Some(Vec::new()),
        _ => return None,
    };
    let Ok(list) = serde_json::from_value::<ShareList>(value) else {
        tracing::warn!(%method, "the shares a plugin declared could not be read");
        return Some(Vec::new());
    };
    let shares = list
        .shares
        .into_iter()
        .filter(|share| share.service.split('.').next() == Some(category))
        .map(|mut share| {
            for problem in share.problems() {
                tracing::warn!(service = %share.service, %problem, "a shared method is not lent");
            }
            let service = share.service.clone();
            share.methods.retain(|m| svc::service_of(&m.method) == Some(service.as_str()) && svc::access_of(&m.method).is_some());
            share
        })
        .filter(|share| !share.methods.is_empty())
        .collect();
    Some(shares)
}
