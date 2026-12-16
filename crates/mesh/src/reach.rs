//! Which members that are away are dialed, and when.
//!
//! A dial nobody answers is not free: the endpoint keeps sending on every address the member is
//! known by, and through the relay, until [`crate::net`] gives it up. Measured on 2026-12-16 it
//! costs about 12 KB through the relay and 12 KB more for each address. Until then every member
//! that was away was dialed every 15 s, which kept 1.1 Mbit/s going out of a computer with 60
//! members away. The list of members only ever grows (nobody can know that a computer will never
//! come back), so what is spent on the ones that are away must not depend on how many they are:
//!
//! - **Unanswered dials are counted, not members.** At most [`FRESH`] go out when this computer
//!   starts, wakes or changes network, then one every [`MISS_EVERY`], however long the list is. A
//!   dial that is answered costs nothing, so every member that is there is still reached at once.
//! - **The members heard most recently go first**, and every other one is the one tried longest
//!   ago, so none is left out for good.
//! - **One member tells who else is there.** A connected member is asked which members it is
//!   connected to (`mesh.reached`), and those are dialed first. One that comes back after a month
//!   finds everyone from the first member it reaches.
//! - **Whoever comes back dials.** A member that is away is reached because its own computer
//!   dials when it starts or wakes; the dials here are the safety net for when that missed.
//!
//! While this computer is in a call ([`Mesh::spare_line`]) only members heard a moment ago are
//! dialed: a connection that just broke comes back, and nothing else competes with the voice.

use crate::service::{Mesh, lock};
use crate::store::{HEARD_SETTING, Write};
use cortex_protocol::contracts::mesh::Member;
use cortex_protocol::contracts::now_ms;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// The method a member asks another which members it is connected to with.
pub(crate) const REACHED: &str = "mesh.reached";

/// Unanswered dials that may go out at once when this computer starts, wakes or changes network.
const FRESH: u32 = 16;
/// How long after such a start the next one may spend as much again: a network that comes and goes
/// every minute does not start from the beginning each time.
const FRESH_AGAIN: Duration = Duration::from_secs(120);
/// After that, one unanswered dial is allowed this often.
const MISS_EVERY: Duration = Duration::from_secs(30);
/// Unanswered dials always allowed for the members another one just said are there.
const TOLD: u32 = 8;
/// How long a member that did not answer is left alone, to begin with, and at most.
const FIRST_PAUSE: Duration = Duration::from_secs(15);
const LONGEST_PAUSE: Duration = Duration::from_secs(600);
/// How often a connected member is asked who else is there, while some are away.
const ASK_EVERY: Duration = Duration::from_secs(600);
/// How long a member has to say it.
const ASK_ANSWER: Duration = Duration::from_secs(10);
/// How recently a member must have been connected to be dialed during a call.
const JUST_HEARD_MS: u64 = 600_000;
/// How often, at most, when each member was last heard is stored.
const STORE_EVERY: Duration = Duration::from_secs(600);

/// A member that did not answer: when it may be dialed again, and how long it was left alone.
struct Pause {
    until: Instant,
    long: Duration,
}

/// What is known of the members that are away (see the module).
pub(crate) struct Reach {
    /// When each member was last connected, ms, from earlier runs too.
    heard: HashMap<String, u64>,
    paused: HashMap<String, Pause>,
    dialing: HashSet<String>,
    /// Members a connected one said are there, not dialed since.
    told: HashSet<String>,
    /// Unanswered dials allowed now, and when the last one was added.
    left: u32,
    added: Instant,
    fresh: Option<Instant>,
    /// Whether the next member is the one tried longest ago, not the one heard last.
    oldest: bool,
    /// When a member was last asked who is there, and the ones asked since the last answer.
    asked: Option<Instant>,
    asking: HashSet<String>,
    /// `heard` changed since it was stored.
    changed: bool,
    stored: Instant,
}

impl Default for Reach {
    fn default() -> Reach {
        let now = Instant::now();
        Reach {
            heard: HashMap::new(),
            paused: HashMap::new(),
            dialing: HashSet::new(),
            told: HashSet::new(),
            left: FRESH,
            added: now,
            fresh: None,
            oldest: false,
            asked: None,
            asking: HashSet::new(),
            changed: false,
            stored: now,
        }
    }
}

impl Reach {
    /// The unanswered dials the time since the last look allows.
    fn refill(&mut self, now: Instant) {
        let more = (now.duration_since(self.added).as_secs() / MISS_EVERY.as_secs()) as u32;
        if more > 0 {
            self.added += MISS_EVERY * more;
            self.left = self.left.saturating_add(more).min(FRESH);
        }
    }

    /// The members of `away` to dial now, each taken off what may go unanswered.
    fn take(&mut self, mut away: Vec<Member>) -> Vec<Member> {
        // Heard last at the end, where it is popped: the ones a member said are there before all
        // others, and one that never connected counts from when it joined.
        away.sort_by_cached_key(|member| (self.told.contains(&member.node), self.heard.get(&member.node).copied().unwrap_or(0).max(member.added_ms)));
        let mut taken = Vec::new();
        while self.left > 0 && !away.is_empty() {
            let fresh = self.fresh.is_some() && self.paused.is_empty();
            self.oldest = !fresh && !self.oldest;
            let told = away.last().is_some_and(|member| self.told.contains(&member.node));
            let at = if self.oldest && !told {
                // Not dialed since the start comes before every pause that is over.
                (0..away.len()).min_by_key(|at| self.paused.get(&away[*at].node).map(|pause| pause.until)).unwrap_or(0)
            } else {
                away.len() - 1
            };
            let member = away.remove(at);
            self.told.remove(&member.node);
            self.left -= 1;
            self.dialing.insert(member.node.clone());
            taken.push(member);
        }
        taken
    }
}

impl Mesh {
    /// Start again with every member that is away, the ones heard last first: this computer
    /// started, woke, changed network, or a computer joined.
    pub fn reach_all(self: &Arc<Self>) {
        {
            let now = Instant::now();
            let mut reach = lock(&self.reach);
            reach.paused.clear();
            reach.asked = None;
            reach.asking.clear();
            if reach.fresh.is_none_or(|at| now.duration_since(at) >= FRESH_AGAIN) {
                reach.fresh = Some(now);
                reach.left = FRESH;
            }
            // Whoever just joined is dialed whatever was spent.
            reach.left = reach.left.max(1);
        }
        self.reach_due();
    }

    /// Dial the members that are away and whose turn it is (see the module). Every round, and
    /// after every dial that was answered.
    pub(crate) fn reach_due(self: &Arc<Self>) {
        let connected = self.connections();
        let me = self.me.hex();
        let members = self.members();
        let now = Instant::now();
        let spared = self.spared.load(Ordering::SeqCst) > 0;
        let (local, due) = {
            let mut reach = lock(&self.reach);
            reach.refill(now);
            reach.paused.retain(|node, _| members.contains_key(node));
            reach.heard.retain(|node, _| members.contains_key(node));
            let wall = now_ms();
            let away = members.into_values().filter(|member| {
                member.node != me
                    && !connected.contains_key(&member.node)
                    && !reach.dialing.contains(&member.node)
                    && (reach.told.contains(&member.node) || reach.paused.get(&member.node).is_none_or(|pause| pause.until <= now))
            });
            // An app on this computer is dialed at its loopback address and answers: it costs
            // nothing outside.
            let (local, away): (Vec<Member>, Vec<Member>) = away.partition(|member| member.local);
            let away = away.into_iter().filter(|member| !spared || reach.heard.get(&member.node).is_some_and(|at| wall.saturating_sub(*at) <= JUST_HEARD_MS)).collect();
            reach.dialing.extend(local.iter().map(|member| member.node.clone()));
            (local, reach.take(away))
        };
        for member in local.into_iter().chain(due) {
            let mesh = self.clone();
            tokio::spawn(async move {
                let reached = mesh.dial(&member).await;
                mesh.dialed(&member, reached);
            });
        }
    }

    /// A dial ended: one that was answered is given back and the next member is dialed at once;
    /// a member that did not answer is left alone twice as long as the last time.
    fn dialed(self: &Arc<Self>, member: &Member, reached: bool) {
        // It may have dialed this computer meanwhile.
        let reached = reached || self.connection(&member.node).is_some();
        {
            let mut reach = lock(&self.reach);
            reach.dialing.remove(&member.node);
            if reached {
                reach.paused.remove(&member.node);
                if !member.local {
                    reach.left = (reach.left + 1).min(FRESH);
                }
            } else {
                let long = reach.paused.get(&member.node).map_or(FIRST_PAUSE, |pause| (pause.long * 2).min(LONGEST_PAUSE));
                reach.paused.insert(member.node.clone(), Pause { until: Instant::now() + long, long });
                return;
            }
        }
        self.reach_due();
        let mesh = self.clone();
        tokio::spawn(async move { mesh.ask_reached().await });
    }

    /// Ask one connected member which members it is connected to, when some are away and none was
    /// asked for [`ASK_EVERY`], and dial those first. A member on an earlier version cannot say;
    /// the next one is asked in the next round.
    pub(crate) async fn ask_reached(self: &Arc<Self>) {
        let connected = self.connections();
        let some_away = self.members().into_values().any(|member| !member.local && member.node != self.me.hex() && !connected.contains_key(&member.node));
        let mut able: Vec<String> = connected.keys().filter(|node| !self.is_local(node)).cloned().collect();
        let node = {
            let mut reach = lock(&self.reach);
            if !some_away || reach.asked.is_some_and(|at| at.elapsed() < ASK_EVERY) {
                return;
            }
            able.retain(|node| !reach.asking.contains(node));
            let Some(node) = able.pop() else { return };
            reach.asking.insert(node.clone());
            node
        };
        let answer = tokio::time::timeout(ASK_ANSWER, self.call_member(&node, REACHED, json!({}), None, CancellationToken::new())).await;
        let there: Vec<String> = match answer {
            Ok(Ok(answer)) => serde_json::from_value(answer.get("nodes").cloned().unwrap_or(Value::Null)).unwrap_or_default(),
            _ => return,
        };
        {
            let mut reach = lock(&self.reach);
            reach.asked = Some(Instant::now());
            reach.asking.clear();
            reach.told = there.into_iter().filter(|node| !connected.contains_key(node)).collect();
            if !reach.told.is_empty() {
                reach.left = reach.left.max(TOLD);
            }
        }
        self.reach_due();
    }

    /// The members of this network connected here now, for one that asks (`mesh.reached`).
    pub(crate) fn reached(&self) -> Vec<String> {
        self.connections().into_keys().filter(|node| self.in_log(node)).collect()
    }

    /// A member's connection came up or ended now.
    pub(crate) fn heard_now(&self, node: &str) {
        let mut reach = lock(&self.reach);
        reach.heard.insert(node.to_owned(), now_ms());
        reach.paused.remove(node);
        reach.told.remove(node);
        reach.changed = true;
    }

    /// When each member was last heard, from the store.
    pub(crate) fn heard_loaded(&self, heard: HashMap<String, u64>) {
        let mut reach = lock(&self.reach);
        for (node, at) in heard {
            let known = reach.heard.entry(node).or_insert(at);
            *known = (*known).max(at);
        }
    }

    /// Store when each member was last heard, when that changed and not more often than every
    /// [`STORE_EVERY`]; a member connected now is heard now.
    pub(crate) fn store_heard(&self) {
        if !self.loaded() {
            return;
        }
        let connected = self.connections();
        let heard = {
            let mut reach = lock(&self.reach);
            if !reach.changed || reach.stored.elapsed() < STORE_EVERY {
                return;
            }
            reach.changed = false;
            reach.stored = Instant::now();
            let now = now_ms();
            reach.heard.extend(connected.into_keys().map(|node| (node, now)));
            json!(reach.heard)
        };
        self.write(Write::Setting(HEARD_SETTING, heard));
    }

    /// This computer is in a call from now on (`true`), or one of its calls ended (`false`): what
    /// its line carries besides the call is kept small meanwhile (see the module).
    pub fn spare_line(&self, spare: bool) {
        if spare {
            self.spared.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = self.spared.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |calls| calls.checked_sub(1));
        }
    }
}
