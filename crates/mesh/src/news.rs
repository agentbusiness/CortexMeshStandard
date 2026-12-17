//! News: what a member says to the whole network, passed on from neighbour to neighbour.
//!
//! An item is a short text one member signs under a topic and a key; its next item under the same
//! two replaces it. Whoever takes one that is new to it passes it on to every neighbour of its
//! own ([`crate::neighbours`]) but the one it came from, so it reaches everyone that is there in a few steps
//! and nobody has to be connected to everybody. An item lives as long as it says ([`Item::ttl_ms`],
//! counted by each holder from when it got it, so clocks need not agree) and is kept in memory
//! only.
//!
//! **Catching up.** Two members that become neighbours compare what they hold: the items fall into
//! [`BUCKETS`] by their id, and each bucket has one sum over its ids. Only the ids of the buckets
//! that differ are said, and only the items one of the two lacks travel.
//!
//! **The address book** is made of two topics of the mesh itself:
//!
//! - `contact`: how a member is reached now and what it offers
//!   ([`cortex_protocol::contracts::mesh::Contact`]), said when it comes, when it changes and again
//!   before it runs out. A member with a contact that has not run out is there ([`Mesh::online`]).
//! - `lost`: a neighbour says that a member it was connected to went without a word (its lid
//!   closed). One that is still there hears it and says its contact again.
//!
//! The last contact heard of a member is kept after it ran out: it may still lead there.
//!
//! An app says and hears its own topics with [`Mesh::publish_news`] and [`crate::Host::news`].

use crate::identity::{Identity, verify};
use crate::service::{Mesh, lock};
use cortex_protocol::contracts::mesh::Contact;
use cortex_protocol::contracts::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The mesh's own topics.
pub(crate) const CONTACT: &str = "contact";
pub(crate) const LOST: &str = "lost";

/// The groups two members compare their items by.
const BUCKETS: usize = 64;
/// Characters of an item's id: 128 bits.
const ID: usize = 32;
/// The longest text of one item, and how many items one member may have going round.
const MOST_TEXT: usize = 8 * 1024;
const MOST_ITEMS: usize = 256;
/// The longest an item may live.
const MOST_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
/// How long a contact holds, and when it is said again.
pub(crate) const CONTACT_TTL: Duration = Duration::from_secs(70 * 60);
pub(crate) const CONTACT_AGAIN: Duration = Duration::from_secs(30 * 60);
/// How long new items wait for others, so that many coming at once travel together.
const GATHER: Duration = Duration::from_millis(100);
/// Items in one message.
const PART: usize = 200;
/// How long a member has to take a message of news.
const ANSWER: Duration = Duration::from_secs(10);

/// One thing a member says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub topic: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// The member that says it (hex).
    pub by: String,
    /// What it says, as text (empty: it takes back what it said under this topic and key).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The order of its items: a later one replaces an earlier one.
    pub ts_ms: u64,
    pub ttl_ms: u64,
    /// Hex Ed25519 signature by `by` over the item without this field.
    #[serde(default)]
    pub sig: String,
}

impl Item {
    fn signed_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&Item { sig: String::new(), ..self.clone() }).unwrap_or_default()
    }

    fn id(&self) -> String {
        let mut id = hex::encode(Sha256::digest(self.sig.as_bytes()));
        id.truncate(ID);
        id
    }

    fn fits(&self) -> bool {
        self.text.len() <= MOST_TEXT && !self.topic.is_empty() && self.topic.len() + self.key.len() <= 512 && Duration::from_millis(self.ttl_ms) <= MOST_TTL
    }
}

/// An item on its way: with how much of its life is over.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Carried {
    pub item: Item,
    #[serde(default)]
    pub age_ms: u64,
}

struct Held {
    item: Item,
    id: String,
    /// When it runs out here.
    until: u64,
}

/// The last contact heard of a member.
#[derive(Debug, Clone, Default)]
pub(crate) struct Known {
    pub contact: Contact,
    ts_ms: u64,
    /// When it runs out here (0: it took it back).
    until: u64,
    /// A neighbour lost it after it said this.
    lost: bool,
}

impl Known {
    /// It is there, as far as anyone heard.
    pub fn there(&self, now: u64) -> bool {
        self.until > now && !self.lost
    }
}

type Place = (String, String, String);

/// The items this member holds (see the module).
pub struct News {
    items: HashMap<Place, Held>,
    places: HashMap<String, Place>,
    /// How many items each member has going round.
    count: HashMap<String, usize>,
    sums: [u64; BUCKETS],
    contacts: HashMap<String, Known>,
    /// What waits to be passed on, with the member it came from.
    waiting: Vec<(String, String)>,
}

impl Default for News {
    fn default() -> News {
        News { items: HashMap::new(), places: HashMap::new(), count: HashMap::new(), sums: [0; BUCKETS], contacts: HashMap::new(), waiting: Vec::new() }
    }
}

/// The bucket of an id, and what it adds to the bucket's sum.
fn bucket(id: &str) -> (usize, u64) {
    let number = |range: std::ops::Range<usize>| id.get(range).and_then(|part| u64::from_str_radix(part, 16).ok()).unwrap_or(0);
    (number(0..2) as usize % BUCKETS, number(16..32))
}

impl News {
    /// Put an item in the place of the one before it; false when it is not later than that one.
    fn put(&mut self, item: Item, age_ms: u64, now: u64) -> bool {
        let place = (item.topic.clone(), item.key.clone(), item.by.clone());
        let held = self.items.get(&place);
        if held.is_some_and(|held| held.item.ts_ms >= item.ts_ms) || item.ttl_ms <= age_ms {
            return false;
        }
        if held.is_none() && self.count.get(&item.by).is_some_and(|count| *count >= MOST_ITEMS) {
            return false;
        }
        self.drop_at(&place);
        let until = now + (item.ttl_ms - age_ms);
        self.note(&item, until);
        let id = item.id();
        let (at, adds) = bucket(&id);
        self.sums[at] ^= adds;
        self.places.insert(id.clone(), place.clone());
        *self.count.entry(item.by.clone()).or_default() += 1;
        self.items.insert(place, Held { item, id, until });
        true
    }

    fn drop_at(&mut self, place: &Place) {
        let Some(held) = self.items.remove(place) else { return };
        let (at, adds) = bucket(&held.id);
        self.sums[at] ^= adds;
        self.places.remove(&held.id);
        if let Some(count) = self.count.get_mut(&place.2) {
            *count -= 1;
            if *count == 0 {
                self.count.remove(&place.2);
            }
        }
    }

    /// The address book follows the mesh's own topics.
    fn note(&mut self, item: &Item, until: u64) {
        match item.topic.as_str() {
            CONTACT => {
                let known = self.contacts.entry(item.by.clone()).or_default();
                if item.ts_ms <= known.ts_ms {
                    return;
                }
                match serde_json::from_str::<Contact>(&item.text) {
                    Ok(contact) => *known = Known { contact, ts_ms: item.ts_ms, until, lost: false },
                    // It said goodbye: where it was is still worth a try.
                    Err(_) => {
                        known.ts_ms = item.ts_ms;
                        known.until = 0;
                    }
                }
            }
            LOST => {
                if let Some(known) = self.contacts.get_mut(&item.key)
                    && item.text.parse::<u64>().is_ok_and(|at| at >= known.ts_ms)
                {
                    known.lost = true;
                }
            }
            _ => {}
        }
    }

    /// Drop what ran out, and what `is_member` no longer knows.
    fn sweep(&mut self, now: u64, is_member: impl Fn(&str) -> bool) {
        let gone: Vec<Place> = self.items.iter().filter(|(place, held)| held.until <= now || !is_member(&place.2)).map(|(place, _)| place.clone()).collect();
        for place in &gone {
            self.drop_at(place);
        }
        self.contacts.retain(|node, _| is_member(node));
    }

    /// The sums of the buckets.
    pub(crate) fn sums(&self) -> Vec<String> {
        self.sums.iter().map(|sum| format!("{sum:x}")).collect()
    }

    /// The buckets whose sums differ from `theirs`.
    fn differing(&self, theirs: &[String]) -> Vec<usize> {
        (0..BUCKETS).filter(|at| theirs.get(*at).and_then(|sum| u64::from_str_radix(sum, 16).ok()) != Some(self.sums[*at])).collect()
    }

    fn ids_in(&self, buckets: &[usize]) -> Vec<String> {
        self.places.keys().filter(|id| buckets.contains(&bucket(id).0)).cloned().collect()
    }

    fn carried<'a>(&self, ids: impl Iterator<Item = &'a String>, now: u64) -> Vec<Carried> {
        ids.filter_map(|id| self.places.get(id).and_then(|place| self.items.get(place)))
            .filter(|held| held.until > now)
            .map(|held| Carried { item: held.item.clone(), age_ms: held.item.ttl_ms.saturating_sub(held.until - now) })
            .collect()
    }
}

impl Mesh {
    // --- the address book ------------------------------------------------------------------------

    /// Whether a member is there now: connected here, an app running on this computer, or heard
    /// of by its contact. It is dialed when it is needed ([`Mesh::call_member`]).
    pub fn online(&self, node: &str) -> bool {
        self.is_local(node) || self.connection(node).is_some() || (self.in_log(node) && lock(&self.news).contacts.get(node).is_some_and(|known| known.there(now_ms())))
    }

    /// Every other member that is there now ([`Mesh::online`]).
    pub fn online_nodes(&self) -> HashSet<String> {
        let mut nodes: HashSet<String> = self.connections().into_keys().collect();
        nodes.extend(lock(&self.local).keys().cloned());
        let now = now_ms();
        nodes.extend(lock(&self.news).contacts.iter().filter(|(_, known)| known.there(now)).map(|(node, _)| node.clone()));
        nodes.remove(&self.me.hex());
        nodes
    }

    /// The last contact heard of a member: how it is reached, its software, what it offers.
    pub fn contact(&self, node: &str) -> Option<Contact> {
        lock(&self.news).contacts.get(node).map(|known| known.contact.clone())
    }

    /// The contacts of the members that are there, read without copying them. `read` runs under
    /// the news' lock: it must not wait on anything.
    pub fn read_contacts<R>(&self, read: impl FnOnce(&mut dyn Iterator<Item = (&String, &Contact)>) -> R) -> R {
        let now = now_ms();
        let news = lock(&self.news);
        read(&mut news.contacts.iter().filter(|(_, known)| known.there(now)).map(|(node, known)| (node, &known.contact)))
    }

    /// The members that are there and offer one of `offers`
    /// ([`cortex_protocol::contracts::mesh::offers`]).
    pub fn offering(&self, offers: &[String]) -> Vec<String> {
        let me = self.me.hex();
        self.read_contacts(|contacts| contacts.filter(|(node, contact)| **node != me && contact.offers.iter().any(|offer| offers.contains(offer))).map(|(node, _)| node.clone()).collect())
    }

    // --- saying and hearing ----------------------------------------------------------------------

    /// Say `data` to the whole network under a topic and key of the app's own: it replaces what
    /// this member said there before, and lives for `ttl` (a week at most; say it again before).
    /// `None` takes it back. An error: it is too long, or the topic is the mesh's.
    pub fn publish_news(&self, topic: &str, key: &str, data: Option<&Value>, ttl: Duration) -> Result<(), String> {
        if matches!(topic, CONTACT | LOST) {
            return Err(format!("`{topic}` is the mesh's own topic"));
        }
        self.say(topic, key, data.map(Value::to_string).unwrap_or_default(), ttl)
    }

    pub(crate) fn say(&self, topic: &str, key: &str, text: String, ttl: Duration) -> Result<(), String> {
        let by = self.me.hex();
        let now = now_ms();
        let mut news = lock(&self.news);
        let before = news.items.get(&(topic.to_owned(), key.to_owned(), by.clone())).map_or(0, |held| held.item.ts_ms);
        let item = signed(&self.me, Item { topic: topic.to_owned(), key: key.to_owned(), by, text, ts_ms: now.max(before + 1), ttl_ms: ttl.as_millis() as u64, sig: String::new() });
        if !item.fits() {
            return Err("news must be short: a topic, and at most 8 KB of text that lives a week at most".to_owned());
        }
        let id = item.id();
        if news.put(item, 0, now) {
            news.waiting.push((id, String::new()));
            drop(news);
            self.news_waiting.notify_one();
        }
        Ok(())
    }

    /// What members say now under a topic of the app's own: key, member and data.
    pub fn news_of(&self, topic: &str) -> Vec<(String, String, Value)> {
        let now = now_ms();
        let news = lock(&self.news);
        news.items
            .values()
            .filter(|held| held.item.topic == topic && held.until > now)
            .filter_map(|held| Some((held.item.key.clone(), held.item.by.clone(), serde_json::from_str(&held.item.text).ok()?)))
            .collect()
    }

    /// Take items from a member (hex; a neighbour, not necessarily who said them): the new ones are
    /// heard here and wait to be passed on.
    pub(crate) fn news_received(self: &Arc<Self>, from: &str, carried: Vec<Carried>) {
        let me = self.me.hex();
        let now = now_ms();
        let mut heard = Vec::new();
        let mut again = false;
        for Carried { item, age_ms } in carried {
            if !item.fits() || !self.in_log(&item.by) {
                continue;
            }
            let place = (item.topic.clone(), item.key.clone(), item.by.clone());
            if lock(&self.news).items.get(&place).is_some_and(|held| held.item.ts_ms >= item.ts_ms) {
                continue;
            }
            if !hex::decode(&item.sig).is_ok_and(|sig| verify(&item.by, &item.signed_bytes(), &sig)) {
                tracing::warn!(by = %&item.by[..item.by.len().min(10)], "an item of news whose signature does not verify was dropped");
                continue;
            }
            // This member's own words from an earlier run, or its loss said by a neighbour while it
            // is here: its contact is said again, later than both.
            again |= (item.by == me && item.topic == CONTACT) || (item.topic == LOST && item.key == me);
            let mut news = lock(&self.news);
            if news.put(item.clone(), age_ms, now) {
                let id = item.id();
                news.waiting.push((id, from.to_owned()));
                heard.push(item);
            }
        }
        if heard.is_empty() {
            return;
        }
        self.news_waiting.notify_one();
        if again {
            self.announce(true);
        }
        let mut contacts = false;
        for item in heard.into_iter().filter(|item| item.by != me) {
            match item.topic.as_str() {
                CONTACT => {
                    contacts = true;
                    self.contact_heard(&item.by);
                }
                LOST => contacts = true,
                _ => {
                    if let Some(ctx) = self.ctx.get() {
                        ctx.news(&item.topic, &item.key, &item.by, serde_json::from_str(&item.text).ok());
                    }
                }
            }
        }
        if contacts {
            // Told to the app with the next look ([`crate::net`]): in a large network somebody
            // comes or goes all the time.
            self.contacts_changed.store(true, Ordering::SeqCst);
            self.look_for_neighbours();
        }
    }

    /// A member that was connected here went without a word: the network hears it, unless it is
    /// known already.
    pub(crate) fn say_lost(&self, node: &str) {
        let at = {
            let news = lock(&self.news);
            match news.contacts.get(node) {
                Some(known) if known.there(now_ms()) => known.ts_ms,
                _ => return,
            }
        };
        let _ = self.say(LOST, node, at.to_string(), CONTACT_TTL);
    }

    /// What ran out goes.
    pub(crate) fn sweep_news(&self) {
        let members = self.members();
        lock(&self.news).sweep(now_ms(), |node| members.contains_key(node));
    }

    /// The contacts of these members, to be given to another one.
    pub(crate) fn contacts_of(&self, nodes: &[String]) -> Vec<Carried> {
        let news = lock(&self.news);
        let ids: Vec<String> = nodes.iter().filter_map(|node| news.items.get(&(CONTACT.to_owned(), String::new(), node.clone()))).map(|held| held.id.clone()).collect();
        news.carried(ids.iter(), now_ms())
    }

    /// Pass the waiting items on, to every neighbour but the one each came from.
    pub(crate) async fn pass_news_on(self: Arc<Self>) {
        loop {
            self.news_waiting.notified().await;
            tokio::time::sleep(GATHER).await;
            let waiting = std::mem::take(&mut lock(&self.news).waiting);
            let now = now_ms();
            for node in self.neighbours() {
                let items = lock(&self.news).carried(waiting.iter().filter(|(_, from)| *from != node).map(|(id, _)| id), now);
                if !items.is_empty() {
                    let mesh = self.clone();
                    tokio::spawn(async move { mesh.send_news(&node, items).await });
                }
            }
        }
    }

    pub(crate) async fn send_news(&self, node: &str, items: Vec<Carried>) {
        for part in items.chunks(PART) {
            let sent = tokio::time::timeout(ANSWER, self.call_connected(node, "mesh.news", json!({ "items": part }), None, CancellationToken::new())).await;
            if !matches!(sent, Ok(Ok(_))) {
                // It takes what it missed when it connects again.
                return;
            }
        }
    }

    /// Compare news with a member that just became a neighbour, and give each other what is lacking.
    pub(crate) async fn compare_news(self: &Arc<Self>, node: &str) {
        let sums = lock(&self.news).sums();
        let call = |method: &'static str, params: Value| async move { tokio::time::timeout(ANSWER, self.call_connected(node, method, params, None, CancellationToken::new())).await.ok()?.ok() };
        let Some(answer) = call("mesh.news.compare", json!({ "sums": sums })).await else { return };
        let buckets: Vec<usize> = serde_json::from_value(answer["buckets"].clone()).unwrap_or_default();
        let theirs: HashSet<String> = serde_json::from_value(answer["ids"].clone()).unwrap_or_default();
        if buckets.is_empty() {
            return;
        }
        let (lacking, ours) = {
            let news = lock(&self.news);
            let lacking: Vec<String> = theirs.iter().filter(|id| !news.places.contains_key(*id)).cloned().collect();
            let extra: Vec<String> = news.ids_in(&buckets).into_iter().filter(|id| !theirs.contains(id)).collect();
            (lacking, news.carried(extra.iter(), now_ms()))
        };
        for part in lacking.chunks(PART) {
            let Some(answer) = call("mesh.news.get", json!({ "ids": part })).await else { return };
            self.news_received(node, serde_json::from_value(answer["items"].clone()).unwrap_or_default());
        }
        self.send_news(node, ours).await;
    }

    /// A member's question which buckets differ from its own, with this side's ids in them.
    pub(crate) fn news_compared(&self, params: &Value) -> Value {
        let theirs: Vec<String> = serde_json::from_value(params["sums"].clone()).unwrap_or_default();
        let news = lock(&self.news);
        let buckets = news.differing(&theirs);
        json!({ "ids": news.ids_in(&buckets), "buckets": buckets })
    }

    /// The items a member asks for by their ids.
    pub(crate) fn news_asked(&self, params: &Value) -> Value {
        let ids: Vec<String> = serde_json::from_value(params["ids"].clone()).unwrap_or_default();
        json!({ "items": lock(&self.news).carried(ids.iter().take(PART), now_ms()) })
    }
}

fn signed(me: &Identity, mut item: Item) -> Item {
    item.sig = hex::encode(me.sign(&item.signed_bytes()));
    item
}
