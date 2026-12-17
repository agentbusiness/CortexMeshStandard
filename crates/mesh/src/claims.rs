//! Resources of the network, claimed for one use. Today one kind, `model`: every model call of a session claims the best free model in the network
//! tagged for the call's work (`mesh.claim {tag}`) and gives it back when the call ends (`mesh.release`), so a run holds no model
//! between its calls (a build, a test) and moves to a better model the moment one frees.
//!
//! Each computer decides who uses its own model next ([`Lending`]): one run's call per slot of the
//! model at a time, so a model with two slots serves two calls side by side, and a freed slot goes
//! to the next of the model's line ([`next_turn`]): the calls a person waits for, from this computer
//! or a member, before the others, each by when it began to wait (`since`), and after a person's
//! call that went before a waiting one, the oldest of those, so neither holds the other up for ever.
//! A person's call on this computer's own model waits for no agent work at all when the engine puts
//! a person's request first; an engine that answers in arrival order
//! (`SlotsResult::in_arrival_order`) gives it a free slot or none, and the claim goes on to the next
//! model. Ordering by a run's age (its first claim) starved the
//! youngest run, since older runs call again after every tool step (seen: an agent that waited 82
//! minutes and never ran). A claim that finds nothing free waits at every model it could use
//! (here, and `mesh.model.claim` on each member); the first grant wins, the others are withdrawn.
//! A claim may list several tags, best first (`mesh.claim {tags: ["<tag>", "<other tag>"]}`): a model
//! with an earlier tag wins before the other rules. The tag alone says what a model is for: a
//! model's family is never a reason to pass it by. Every app's model is its own option: the apps on one computer each lend theirs. A
//! model of the claim's tags that another app on this computer has in memory already is used before
//! this app loads its own (`SlotsResult::loaded`, the card's `loaded`): a model is not loaded twice
//! on one computer for the same work, and an app that can do its work with either tag uses what is
//! there.
//! An app that serves before this one on this computer takes the tags it serves over
//! ([`crate::handover`]): this app's own model of those tags is no option, and that app's ranks as
//! this app's own would (tier 0).
//! This computer comes first in every case: a model here (this app's own, the one it handed its
//! tags to, or another app's) takes the call when it is free, before any other computer, whatever
//! their sizes; only when none here is free does the call go to the local network, then farther
//! (seen: a person's turn sent every step to a busy laptop over the relay while the model on its
//! own computer waited free, each step taking minutes).
//! **In a large network** this computer is connected to few members, and everyone's contact says
//! which work it lends a model for (`crate::news`). A claim asks this computer and the members
//! connected to it first; when none of them is free it asks others that lend for its tags, the
//! nearest first, [`GROUP`] at a time and [`GROUPS`] times, reading each one's card as it asks.
//! Finding nothing free it waits in the lines of the best [`GROUP`] and looks for a free model
//! elsewhere every [`ELSEWHERE`], keeping its place in time. Among the models asked together the
//! rules above hold.
//! A claim whose tag no model has yet waits for one: it looks again whenever the models change
//! (a model plugin here starts or swaps, a member connects, goes, sends its card or says what it
//! offers), keeping its
//! place, so the longest waiting call of that tag is first when a tagged model comes up.
//!
//! Slots share one context pool, so a use also holds its part of that pool: the tokens its claim
//! states, and at least one slot's share (the pool over its slots; a claim that states none takes
//! just that). A model takes a call only when the pool has room for it. A call too big for what is
//! free waits, and the calls behind it wait behind it, so it runs when the running ones have ended.
//!
//! A session may also reserve part of this computer's own model beyond its calls
//! (`mesh.reserve`): a session that leads others' work keeps its large conversation in the pool
//! while it waits for them. A reservation counts like a held use's tokens for every other use,
//! here or from a member, so another use is given the model only when it fits beside it; the
//! reserving session's own calls here run inside it (its tokens are not counted twice). It counts
//! at most what leaves room for the use asking, so a model nothing else holds always takes a use.

use crate::service::{Mesh, lock};
use cortex_protocol::contracts::mesh::{Candidate, ClaimParams, Placement, answers, reasons};
use cortex_protocol::contracts::model::{ModelInfo, Priority, SlotsResult};
use cortex_protocol::contracts::now_ms;
use cortex_protocol::{RpcError, codes};
use futures_util::future::select_ok;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, oneshot};
use tokio_util::sync::CancellationToken;

/// How often waiting claims look again whether this computer's model freed from work that does
/// not claim (a project description, a prewarm).
const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// How long a member has to answer a claim that does not wait: it answers at once, granted or
/// not, and loads nothing to answer. A member that lets this pass is not answering on its
/// connection (seen: an ingest stood still for good at the first claim, asking a member that never
/// answered while a free model waited on this computer): the claim goes on to the next model, and
/// the connection is closed so the dial loop connects to the member again. A claim waiting in a
/// member's line is not bounded; its answer comes when it is that call's turn.
const MEMBER_ANSWER: Duration = Duration::from_secs(10);

/// Members asked together for a model, how often a claim asks so many more before it waits, and how
/// often a waiting one looks elsewhere again.
const GROUP: usize = 6;
const GROUPS: usize = 3;
const ELSEWHERE: Duration = Duration::from_secs(10);

/// Who uses this computer's models now, and who waits for them; each use and wait names its
/// model (`plugin`), and each model has its own slots and its own line.
#[derive(Default)]
pub struct Lending {
    holders: Vec<Use>,
    waiting: Vec<Waiter>,
    reserved: Vec<Reservation>,
    /// The models whose last use was a person's that went before a waiting one nobody waits for:
    /// the oldest of those is next.
    background_owed: HashSet<String>,
}

/// Part of this computer's model `plugin` kept for one session beyond its calls.
struct Reservation {
    session: String,
    plugin: String,
    tokens: u32,
}

/// One use of one of this computer's models, as it is asked for.
#[derive(Clone)]
struct Use {
    /// The requesting computer (hex); empty: this one.
    requester: String,
    session: String,
    /// The model it uses.
    plugin: String,
    /// A person waits for it.
    foreground: bool,
    /// The context its claim states (0: none).
    tokens: u32,
}

impl Use {
    fn is(&self, requester: &str, session: &str) -> bool {
        self.requester == requester && self.session == session
    }

    /// A person's call made on this computer, on an engine that puts it before the work it runs.
    fn passes_work(&self, model: &ModelNow) -> bool {
        self.foreground && self.requester.is_empty() && !model.slots.in_arrival_order
    }
}

struct Waiter {
    wants: Use,
    since: u64,
    grant: oneshot::Sender<()>,
}

/// One of this computer's models as it is now: its slots, and the pool they share (0: not known,
/// slots alone decide).
struct ModelNow {
    slots: SlotsResult,
    pool: u64,
}

impl Lending {
    /// Whether `model` can take `wants` now: a slot is free (fewer uses held, and fewer slots busy,
    /// than it has slots), nothing waits inside the engine for one and the context pool has room
    /// for the call's tokens; or, for a person's call the engine puts first, no other person's call
    /// made here holds or runs it and the context other uses state leaves it room.
    fn fits(&self, model: &ModelNow, wants: &Use) -> bool {
        let (slots, pool) = (&model.slots, model.pool);
        // One slot's share of the pool.
        let share = pool / slots.slots.len().max(1) as u64;
        let need = u64::from(wants.tokens).max(share).min(pool);
        let holders = || self.holders.iter().filter(|holder| holder.plugin == wants.plugin);
        // What sessions keep of the pool beyond their calls; a call of the reserving session on
        // this computer runs inside its own reservation.
        let reserved: u64 = self
            .reserved
            .iter()
            .filter(|reservation| reservation.plugin == wants.plugin && !(wants.requester.is_empty() && reservation.session == wants.session))
            .map(|reservation| u64::from(reservation.tokens))
            .sum::<u64>()
            // A reservation keeps room, it never shuts the model: on a model nothing else holds,
            // a use always fits (else a lead reserving too much waits forever on agents that
            // wait on it).
            .min(pool.saturating_sub(need));
        if wants.passes_work(model) {
            let person_holds = holders().any(|holder| holder.foreground && holder.requester.is_empty());
            let person_runs = slots.slots.iter().any(|slot| slot.busy && slot.priority == Some(Priority::Foreground)) || slots.queued_by_priority.foreground > 0;
            let stated: u64 = holders().map(|holder| u64::from(holder.tokens)).sum();
            return !person_holds && !person_runs && (pool == 0 || stated + reserved + need <= pool);
        }
        // A held use may not run yet, and work that does not claim runs without a holder: the
        // larger of the two counts the slots taken.
        let taken = holders().count().max(slots.busy as usize);
        let held = holders().map(|holder| u64::from(holder.tokens).max(share)).sum::<u64>().max(u64::from(slots.busy) * share);
        taken < slots.slots.len().max(1) && slots.queued == 0 && (pool == 0 || held + reserved + need <= pool)
    }

    /// Whether `wants`, waiting since `since`, is before every use that waits for its model.
    fn is_next(&self, model: &ModelNow, wants: &Use, since: u64) -> bool {
        let mut waiting = self.waiting.iter().filter(|waiter| waiter.wants.plugin == wants.plugin && !waiter.grant.is_closed());
        if wants.passes_work(model) {
            // It waits only for an older one of its own kind.
            return !waiting.any(|waiter| waiter.since < since && waiter.wants.passes_work(model));
        }
        let mut line: Vec<(bool, u64)> = waiting.filter(|waiter| !waiter.wants.passes_work(model)).map(|waiter| (waiter.wants.foreground, waiter.since)).collect();
        line.push((wants.foreground, since));
        next_turn(&line, self.background_owed.contains(&wants.plugin)) == Some(line.len() - 1)
    }

    /// The waiting use `model` (named `plugin`) takes now, by its place in `waiting`: the oldest
    /// person's call its engine puts first that fits, else the next of its line when that one fits.
    /// A use it cannot take holds back the line behind it, so a big call is not passed by small
    /// ones for ever.
    fn taken_next(&self, model: &ModelNow, plugin: &str) -> Option<usize> {
        let of_model = || self.waiting.iter().enumerate().filter(|(_, waiter)| waiter.wants.plugin == plugin);
        let first = of_model().filter(|(_, waiter)| waiter.wants.passes_work(model) && self.fits(model, &waiter.wants)).min_by_key(|(_, waiter)| waiter.since);
        if let Some((index, _)) = first {
            return Some(index);
        }
        let line: Vec<(usize, &Waiter)> = of_model().filter(|(_, waiter)| !waiter.wants.passes_work(model)).collect();
        let turns: Vec<(bool, u64)> = line.iter().map(|(_, waiter)| (waiter.wants.foreground, waiter.since)).collect();
        let (index, waiter) = line[next_turn(&turns, self.background_owed.contains(plugin))?];
        self.fits(model, &waiter.wants).then_some(index)
    }

    /// `wants` uses its model from now on.
    fn hold(&mut self, wants: Use) {
        // A person's use that went before a waiting one nobody waits for: the oldest of those is
        // next.
        if wants.foreground && self.waiting.iter().any(|waiter| waiter.wants.plugin == wants.plugin && !waiter.wants.foreground) {
            self.background_owed.insert(wants.plugin.clone());
        } else {
            self.background_owed.remove(&wants.plugin);
        }
        self.holders.retain(|holder| !holder.is(&wants.requester, &wants.session));
        self.holders.push(wants);
    }
}

/// Which of the uses waiting for one model is next, by its place in `waiting` (a person waits for
/// it, and when it began to wait): the oldest a person waits for, else the oldest of the others;
/// with `background_owed` (a person's use went before a waiting other one last time) the oldest of
/// the others first.
pub fn next_turn(waiting: &[(bool, u64)], background_owed: bool) -> Option<usize> {
    let oldest = |person: bool| waiting.iter().enumerate().filter(|(_, (foreground, _))| *foreground == person).min_by_key(|(_, (_, since))| *since).map(|(index, _)| index);
    oldest(!background_owed).or_else(|| oldest(background_owed))
}

/// The order a claim asks models in, best first: the better tag, then the nearest (this computer,
/// the local network, remote), then the strongest, the one its prompt is cached on, then the faster.
pub fn order(candidates: &mut [Candidate]) {
    candidates.sort_by(|a, b| {
        a.rank.cmp(&b.rank).then(a.tier.cmp(&b.tier)).then(b.weights.cmp(&a.weights)).then(b.cached.cmp(&a.cached)).then(b.tok_s.partial_cmp(&a.tok_s).unwrap_or(std::cmp::Ordering::Equal))
    });
}

/// A prompt of `tokens` goes only to a model whose conversation holds it; when none does, to the
/// largest.
fn hold_prompt(options: &mut Vec<Candidate>, tokens: u32) {
    if tokens == 0 || options.iter().all(|option| option.window == 0) {
        return;
    }
    let holds = |option: &Candidate| option.window == 0 || option.window >= tokens;
    if options.iter().any(holds) {
        options.retain(holds);
    } else {
        let largest = options.iter().map(|option| option.window).max().unwrap_or(0);
        options.retain(|option| option.window == largest);
    }
}

#[derive(Default)]
pub struct Claims {
    pub lending: Mutex<Lending>,
    freed: Notify,
    /// The models of the network changed: claims waiting for a tag no model has look again.
    models_changed: Notify,
    /// session -> the computer whose model its current call holds (empty: this one).
    held: Mutex<HashMap<String, String>>,
    /// session -> the computer its last call ran on: its prompt is cached there.
    last: Mutex<HashMap<String, String>>,
    /// model id -> its weights' size (a model's files do not change while it is loaded).
    weights: Mutex<HashMap<String, u64>>,
    granting: std::sync::OnceLock<()>,
}

impl Mesh {
    // --- the lending side: this computer's model ----------------------------------------------

    /// This computer's model `plugin` as it is now; `None` when it does not answer.
    async fn model_now(&self, plugin: &str) -> Option<ModelNow> {
        let ctx = self.ctx.get()?;
        let slots = ctx.call(cortex_protocol::contracts::model::methods::SLOTS, crate::card::for_model(plugin)).await.ok()?;
        let slots = serde_json::from_value::<SlotsResult>(slots).ok()?;
        let info = ctx.call(cortex_protocol::contracts::model::methods::INFO, crate::card::for_model(plugin)).await.ok().and_then(|value| serde_json::from_value::<ModelInfo>(value).ok());
        Some(ModelNow { slots, pool: info.map_or(0, |info| u64::from(info.ctx_total)) })
    }

    /// Lend this computer's model `plugin` for one use: at once when it is free and the use is next
    /// in its line; else, with `wait`, when its turn comes. Not lent: why, one of [`answers`].
    #[allow(clippy::too_many_arguments)]
    pub async fn lend(&self, requester: &str, session: &str, plugin: &str, since: u64, foreground: bool, tokens: u32, wait: bool, cancel: CancellationToken) -> Result<(), &'static str> {
        let wants = Use { requester: requester.to_owned(), session: session.to_owned(), plugin: plugin.to_owned(), foreground, tokens };
        let model = self.model_now(plugin).await;
        let granted = {
            let mut lending = lock(&self.claims.lending);
            let refused = match &model {
                None => answers::NOT_SERVED,
                Some(model) if !lending.is_next(model, &wants, since) => answers::LINE,
                Some(model) if !lending.fits(model, &wants) => answers::FULL,
                Some(_) => {
                    lending.hold(wants);
                    return Ok(());
                }
            };
            if !wait {
                return Err(refused);
            }
            let (grant, granted) = oneshot::channel();
            lending.waiting.push(Waiter { wants, since, grant });
            granted
        };
        self.claims.freed.notify_one();
        tokio::select! {
            outcome = granted => outcome.map_err(|_| answers::WITHDRAWN),
            _ = cancel.cancelled() => {
                // Granted in the same moment: the use is given back at once.
                self.give_back(requester, session);
                Err(answers::WITHDRAWN)
            }
        }
    }

    /// A use of this computer's model is over (or a waiting one withdrawn).
    pub fn give_back(&self, requester: &str, session: &str) {
        let mut lending = lock(&self.claims.lending);
        lending.holders.retain(|holder| !holder.is(requester, session));
        lending.waiting.retain(|waiter| !waiter.wants.is(requester, session));
        drop(lending);
        self.claims.freed.notify_one();
    }

    /// A use of this computer's model `plugin` is held, reserved or waited for.
    pub fn model_in_use(&self, plugin: &str) -> bool {
        let lending = lock(&self.claims.lending);
        lending.holders.iter().any(|holder| holder.plugin == plugin)
            || lending.reserved.iter().any(|reservation| reservation.plugin == plugin)
            || lending.waiting.iter().any(|waiter| waiter.wants.plugin == plugin)
    }

    /// Keep `tokens` of each of this computer's models `plugins` for `session` beyond its calls
    /// (stated again: replaced), or give the session's reservations back (`plugins` empty).
    pub fn reserve(&self, session: &str, plugins: &[String], tokens: u32) {
        let mut lending = lock(&self.claims.lending);
        lending.reserved.retain(|reservation| reservation.session != session);
        for plugin in plugins {
            lending.reserved.push(Reservation { session: session.to_owned(), plugin: plugin.clone(), tokens });
        }
        drop(lending);
        // Less kept: a waiting use may fit now.
        self.claims.freed.notify_one();
    }

    /// A member went away: what it held or waited for here is over.
    pub fn requester_gone(&self, node: &str) {
        let mut lending = lock(&self.claims.lending);
        lending.holders.retain(|holder| holder.requester != node);
        lending.waiting.retain(|waiter| waiter.wants.requester != node);
        drop(lending);
        self.claims.freed.notify_one();
    }

    /// Start handing this computer's model to waiting runs (once).
    pub fn start_granting(self: &Arc<Self>) {
        let mesh = self.clone();
        if self.claims.granting.set(()).is_ok() {
            tokio::spawn(mesh.grant_loop());
        }
    }

    /// Hand each of this computer's models to the next of its line whenever it frees: on a release, on a
    /// new waiter, and every half second while someone waits (work that does not claim ends too).
    async fn grant_loop(self: Arc<Self>) {
        loop {
            let waiting = !lock(&self.claims.lending).waiting.is_empty();
            if waiting {
                tokio::select! {
                    _ = self.claims.freed.notified() => {}
                    _ = tokio::time::sleep(LOOK_AGAIN) => {}
                }
            } else {
                self.claims.freed.notified().await;
            }
            // Each model hands itself to the next of its own line until it can take no more.
            let plugins: HashSet<String> = {
                let mut lending = lock(&self.claims.lending);
                lending.waiting.retain(|waiter| !waiter.grant.is_closed());
                lending.waiting.iter().map(|waiter| waiter.wants.plugin.clone()).collect()
            };
            for plugin in plugins {
                let Some(model) = self.model_now(&plugin).await else { continue };
                let mut lending = lock(&self.claims.lending);
                lending.waiting.retain(|waiter| !waiter.grant.is_closed());
                while let Some(index) = lending.taken_next(&model, &plugin) {
                    let Waiter { wants, grant, .. } = lending.waiting.remove(index);
                    if grant.send(()).is_ok() {
                        lending.hold(wants);
                    }
                }
            }
        }
    }

    /// The models of the network may have changed: waiting claims look again.
    pub fn models_changed(&self) {
        self.claims.models_changed.notify_waiters();
    }

    // --- the claiming side: a session's model call -----------------------------------------------

    /// The weights' size of a model (asked once per model id).
    async fn weights_of(&self, node: &str, plugin: &str, model_id: &str) -> u64 {
        if let Some(known) = lock(&self.claims.weights).get(model_id).copied() {
            return known;
        }
        let info = if node.is_empty() {
            match self.ctx.get() {
                Some(ctx) => ctx.call(cortex_protocol::contracts::model::methods::INFO, crate::card::for_model(plugin)).await.ok(),
                None => None,
            }
        } else {
            self.call_member(node, cortex_protocol::contracts::model::methods::INFO, crate::card::for_model(plugin), None, CancellationToken::new()).await.ok()
        };
        let Some(info) = info.and_then(|value| serde_json::from_value::<ModelInfo>(value).ok()) else { return 0 };
        lock(&self.claims.weights).insert(model_id.to_owned(), info.file_bytes);
        info.file_bytes
    }

    /// Every model tagged for one of `tags` the session could use on this computer and on the
    /// members connected to it, best first ([`order`]), with what is known of each now.
    /// A prompt of `tokens` goes only to a model whose conversation holds it (seen: an agent's
    /// 80k prompt sent to a member whose load holds 64k, and the run failed); when none does, to
    /// the largest.
    pub async fn candidates(&self, session: &str, tags: &[String], tokens: u32) -> Vec<Candidate> {
        // The best of the claim's tags a model has: (position, tag).
        let ranked = |own: &[String]| tags.iter().enumerate().find(|(_, tag)| own.contains(tag)).map(|(rank, tag)| (rank as u32, tag.clone()));
        let last = lock(&self.claims.last).get(session).cloned();
        let mut options = Vec::new();
        // This app's own models while they are not in memory: options only when no other app on
        // this computer has a model of the claim's tags loaded already.
        let mut own_cold: Vec<Candidate> = Vec::new();
        let mut loaded_here: Vec<usize> = Vec::new();
        if let Some(ctx) = self.ctx.get()
            && !lock(&self.borrows).contains_key(cortex_protocol::contracts::model::CATEGORY)
        {
            for (plugin, info) in crate::card::local_models(ctx).await {
                // Another app serves these tags on this computer: its model is used instead.
                if self.is_handed(&info.tags) {
                    continue;
                }
                let Some((rank, tag)) = ranked(&info.tags) else { continue };
                // One read of the slots: they carry the recent throughput too (`model.metrics` is
                // optional, and most models do not answer it).
                let slots = ctx.call(cortex_protocol::contracts::model::methods::SLOTS, crate::card::for_model(&plugin)).await.ok().and_then(|value| serde_json::from_value::<SlotsResult>(value).ok());
                let metrics = slots.as_ref().and_then(|slots| slots.metrics.clone()).unwrap_or_default();
                let loaded = slots.as_ref().is_some_and(|slots| slots.loaded);
                lock(&self.claims.weights).insert(info.model_id.clone(), info.file_bytes);
                let own = Candidate {
                    plugin,
                    tag,
                    rank,
                    name: self.name(),
                    model_id: info.model_id.clone(),
                    weights: info.file_bytes,
                    window: if info.ctx_native == 0 { info.ctx_total } else { info.ctx_total.min(info.ctx_native) },
                    slots: info.slots,
                    busy: slots.as_ref().map_or(0, |slots| slots.busy),
                    queued: slots.as_ref().map_or(0, |slots| slots.queued),
                    loaded,
                    tok_s: metrics.decode_tps_per_stream,
                    prefill_tok_s: metrics.prefill_tps,
                    load_ms: metrics.load_ms,
                    cached: last.as_deref() == Some(""),
                    ..Candidate::default()
                };
                if loaded {
                    options.push(own);
                } else {
                    own_cold.push(own);
                }
            }
        }
        let connected: Vec<String> = self.connections().into_keys().collect();
        let theirs = self.lent_by(&connected, tags, last.as_deref()).await;
        loaded_here.extend(theirs.iter().enumerate().filter(|(_, option)| option.loaded && self.is_local(&option.node)).map(|(at, _)| options.len() + at));
        options.extend(theirs);
        // A model of the claim's tags already in memory on this computer is used before this app
        // loads its own: the best of them takes the own model's place (tier 0, and its rank when
        // that is better), so a model is not loaded twice on one computer for the same work.
        if !own_cold.is_empty() {
            let best = loaded_here.into_iter().min_by(|a, b| options[*a].rank.cmp(&options[*b].rank).then(options[*b].weights.cmp(&options[*a].weights)));
            match best {
                Some(index) => {
                    let own_rank = own_cold.iter().map(|own| own.rank).min().unwrap_or(u32::MAX);
                    let shared = &mut options[index];
                    shared.tier = 0;
                    shared.rank = shared.rank.min(own_rank);
                }
                None => options.extend(own_cold),
            }
        }
        hold_prompt(&mut options, tokens);
        order(&mut options);
        options
    }

    /// The models these members lend for one of `tags`, as their cards say.
    async fn lent_by(&self, nodes: &[String], tags: &[String], last: Option<&str>) -> Vec<Candidate> {
        let connections = self.connections();
        let read = futures_util::future::join_all(nodes.iter().map(|node| async move { (node, self.card_of(node).await) })).await;
        let mut options = Vec::new();
        for (node, card) in read {
            let (Some(card), Some(member)) = (card, self.member(node)) else { continue };
            let connection = connections.get(node).cloned().or_else(|| self.connection(node));
            let tier = self.tier_of(member.local, &card, connection.as_ref());
            for model in &card.models {
                let Some((rank, tag)) = tags.iter().enumerate().find(|(_, tag)| model.tags.contains(tag)) else { continue };
                options.push(Candidate {
                    node: node.clone(),
                    plugin: model.plugin.clone(),
                    tag: tag.clone(),
                    rank: rank as u32,
                    name: member.name.clone(),
                    model_id: model.model_id.clone(),
                    tier,
                    weights: self.weights_of(node, &model.plugin, &model.model_id).await,
                    window: model.ctx_total,
                    slots: model.slots,
                    busy: model.slots_busy,
                    queued: model.queued,
                    loaded: model.loaded,
                    tok_s: model.tok_s,
                    prefill_tok_s: model.prefill_tok_s,
                    load_ms: model.load_ms,
                    cached: last == Some(node.as_str()),
                    answer: String::new(),
                });
            }
        }
        options
    }

    /// Members not asked yet that lend for one of `tags`, the nearest first, [`GROUP`] at most.
    fn lenders(&self, tags: &[String], asked: &HashSet<String>) -> Vec<String> {
        let offers: Vec<String> = tags.iter().map(|tag| format!("{}{tag}", cortex_protocol::contracts::mesh::offers::MODEL)).collect();
        let mut lenders = self.offering(&offers);
        lenders.retain(|node| !asked.contains(node));
        self.nearest_first(&mut lenders);
        lenders.truncate(GROUP);
        lenders
    }

    /// Ask the models one after another for one use, without waiting; the place of the first that
    /// gave it.
    async fn ask_each(&self, options: &mut [Candidate], session: &str, since: u64, foreground: bool, tokens: u32) -> Option<usize> {
        for (index, option) in options.iter_mut().enumerate() {
            option.answer = self.ask(&option.node, &option.plugin, session, &option.tag, since, foreground, tokens, false, CancellationToken::new()).await;
            if option.answer == answers::GRANTED {
                return Some(index);
            }
        }
        None
    }

    /// Wait in the line of every one of `options` until one gives the use (its place), or until
    /// `cancel`, or, with `look_again`, for [`ELSEWHERE`]: every other line is left.
    #[allow(clippy::too_many_arguments)]
    async fn wait_in_lines(self: &Arc<Self>, options: &[Candidate], session: &str, since: u64, foreground: bool, tokens: u32, look_again: bool, cancel: &CancellationToken) -> Option<usize> {
        let stop = cancel.child_token();
        let waits = options.iter().enumerate().map(|(index, option)| {
            let (mesh, node, plugin, session, tag, stop) = (self.clone(), option.node.clone(), option.plugin.clone(), session.to_owned(), option.tag.clone(), stop.clone());
            Box::pin(async move { if mesh.ask(&node, &plugin, &session, &tag, since, foreground, tokens, true, stop).await == answers::GRANTED { Ok(index) } else { Err(()) } })
        });
        let wait = select_ok(waits);
        let granted = if look_again { tokio::time::timeout(ELSEWHERE, wait).await.ok().and_then(Result::ok) } else { wait.await.ok() }.map(|(index, _)| index);
        stop.cancel();
        // A wait elsewhere may have been granted in the same moment: given back.
        for (index, option) in options.iter().enumerate() {
            if Some(index) != granted {
                self.give_back_at(&option.node, session).await;
            }
        }
        granted
    }

    /// Ask one computer's model `plugin` for one use for `tag`'s work (`wait`: until it is this
    /// run's turn). Its answer, one of [`answers`]; empty when a member refused without saying why.
    #[allow(clippy::too_many_arguments)]
    async fn ask(&self, node: &str, plugin: &str, session: &str, tag: &str, since: u64, foreground: bool, tokens: u32, wait: bool, cancel: CancellationToken) -> String {
        if node.is_empty() {
            return self.lend("", session, plugin, since, foreground, tokens, wait, cancel).await.err().unwrap_or(answers::GRANTED).to_owned();
        }
        let params = json!({"session_id": session, "plugin": plugin, "tag": tag, "since_ms": since, "wait": wait, "tokens": tokens, "foreground": foreground});
        let call = self.call_member(node, "mesh.model.claim", params, None, cancel);
        let answer = if wait {
            call.await
        } else {
            match tokio::time::timeout(MEMBER_ANSWER, call).await {
                Ok(answer) => answer,
                Err(_) => {
                    tracing::info!(node = %&node[..node.len().min(10)], "a member did not answer a claim; its connection is closed and dialled again");
                    if let Some(connection) = self.connection(node) {
                        connection.close(6u32.into(), b"no answer");
                    }
                    return answers::NO_ANSWER.to_owned();
                }
            }
        };
        let Ok(answer) = answer else { return answers::NO_ANSWER.to_owned() };
        if answer.get("granted").and_then(Value::as_bool) == Some(true) {
            return answers::GRANTED.to_owned();
        }
        // A refusal is never read as a grant, whatever reason it names.
        answer.get("reason").and_then(Value::as_str).filter(|reason| *reason != answers::GRANTED).unwrap_or_default().to_owned()
    }

    /// Give one computer's model back for a session (a use, or a wait withdrawn).
    async fn give_back_at(&self, node: &str, session: &str) {
        if node.is_empty() {
            self.give_back("", session);
        } else {
            // A member that is not connected any more gave it back by itself.
            let _ = self.call_connected(node, "mesh.model.release", json!({"session_id": session}), None, CancellationToken::new()).await;
        }
    }

    /// One use of the best free model for a session's call; the frame routes the call there.
    pub async fn claim(self: &Arc<Self>, params: ClaimParams, cancel: CancellationToken) -> Result<Placement, RpcError> {
        if params.kind != cortex_protocol::contracts::model::CATEGORY {
            return Err(RpcError::invalid_params(format!("`{}` is not a resource of the network (model)", params.kind)));
        }
        let session = params.session_id.clone();
        if session.is_empty() {
            return Err(RpcError::invalid_params("session_id must not be empty"));
        }
        // A claim that finds nothing free waits at this computer's model too, and only the grant
        // loop serves that wait: it runs from the first claim, whoever makes it (seen: an app that
        // claims in process, not through `mesh.claim`, stopped for good at its first call that had
        // to wait).
        self.start_granting();
        // A use still held (a call that never gave it back) is over now.
        self.release(&session).await;
        // The call's place in the line: when it began to wait.
        let since = now_ms();
        let tags = params.accepted();
        let last = lock(&self.claims.last).get(&session).cloned();
        let (mut options, chosen, reason) = loop {
            let changed = self.claims.models_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let mut options = self.candidates(&session, &tags, params.tokens).await;
            let mut chosen = self.ask_each(&mut options, &session, since, params.foreground, params.tokens).await;
            // Nothing free near: others that lend for this work.
            let mut asked: HashSet<String> = options.iter().map(|option| option.node.clone()).chain(self.connections().into_keys()).collect();
            let mut elsewhere = false;
            for _ in 0..GROUPS {
                if chosen.is_some() {
                    break;
                }
                let lenders = self.lenders(&tags, &asked);
                if lenders.is_empty() {
                    break;
                }
                elsewhere = true;
                let mut more = self.lent_by(&lenders, &tags, last.as_deref()).await;
                asked.extend(lenders);
                hold_prompt(&mut more, params.tokens);
                order(&mut more);
                let first = options.len();
                chosen = self.ask_each(&mut more, &session, since, params.foreground, params.tokens).await.map(|index| first + index);
                options.extend(more);
            }
            if let Some(index) = chosen {
                break (options, index, reasons::FREE);
            }
            if !params.wait {
                return Ok(Placement { tier: "busy".to_owned(), candidates: options, ..Placement::default() });
            }
            if options.is_empty() {
                // No model with the tag anywhere yet: the claim waits for one.
                tokio::select! {
                    _ = changed => continue,
                    _ = cancel.cancelled() => return Err(RpcError::new(codes::CANCELLED, "cancelled while waiting for a model tagged for this work")),
                }
            }
            if elsewhere {
                order(&mut options);
                options.truncate(GROUP);
            }
            // Nothing free: wait at every model; the first grant wins.
            match self.wait_in_lines(&options, &session, since, params.foreground, params.tokens, elsewhere, &cancel).await {
                Some(index) => break (options, index, reasons::TURN),
                None if elsewhere && !cancel.is_cancelled() => {}
                None => return Err(RpcError::new(codes::CANCELLED, "cancelled while waiting for a free model")),
            }
        };
        // Each other model keeps what it answered when it was first asked.
        options[chosen].answer = answers::GRANTED.to_owned();
        let waited_ms = now_ms().saturating_sub(since);
        let option = &options[chosen];
        let was = lock(&self.placements.placed).get(&session).cloned();
        if option.node.is_empty() {
            if let Some(ctx) = self.ctx.get() {
                let _ = ctx.call(cortex_protocol::contracts::frame::methods::ROUTE_CLEAR, json!({"category": cortex_protocol::contracts::model::CATEGORY, "key": session})).await;
            }
            lock(&self.placements.placed).remove(&session);
        } else if let Err(error) = self.bind(&session, &option.node, &option.plugin).await {
            self.give_back_at(&option.node, &session).await;
            return Err(error);
        }
        lock(&self.claims.held).insert(session.clone(), option.node.clone());
        let moved = lock(&self.claims.last).insert(session.clone(), option.node.clone()).is_some_and(|before| before != option.node);
        if moved {
            tracing::info!(session = %session, to = %option.name, "a session's next model call moves to a better free model");
        }
        // Where the session's calls run is shown (the sidebar's agents): every change is published.
        if moved || was != lock(&self.placements.placed).get(&session).cloned() {
            self.notify("placed");
        }
        let tier = match option.tier {
            0 => "local",
            1 => "machine",
            2 => "lan",
            _ => "remote",
        };
        Ok(Placement {
            node: (!option.node.is_empty()).then(|| option.node.clone()),
            name: option.name.clone(),
            model_id: option.model_id.clone(),
            plugin: option.plugin.clone(),
            tier: tier.to_owned(),
            reason: reason.to_owned(),
            waited_ms,
            candidates: options,
        })
    }

    /// The session's call is over: its model is free for the next run.
    pub async fn release(&self, session: &str) {
        let held = lock(&self.claims.held).remove(session);
        if let Some(node) = held {
            self.give_back_at(&node, session).await;
        }
    }

    /// The run is over: its cached-prompt preference goes.
    pub async fn claims_end(&self, session: &str) {
        self.release(session).await;
        lock(&self.claims.last).remove(session);
    }
}
