//! The cortex: the signed membership log every member holds (kept in the app's store as stream
//! `mesh.members`, `crate::store`).
//!
//! Each entry names what changed (a member added or renamed, a computer brought in, a network
//! linked, a member revoked), who signed it and the hashes of the entries it follows. A node is a
//! member when the log says so; a connection from a key the log does not hold is refused. No
//! server can add a node: only a member's key can.
//!
//! **The log is a set.** An entry follows every entry nothing followed when it was made (the
//! *heads*: `prev`, and `also` when two members wrote at the same moment). Two copies are joined by
//! putting the entries of both together: nothing is signed again, nothing is lost, and every
//! member that holds the same entries reads the same membership, whatever order they came in.
//! What a member lacks is told by its heads ([`Log::have`], [`Log::missing`]), so only that
//! travels.
//!
//! **What counts** ([`Log::read`]): the entries are read parents first (by `seq`, then hash). An
//! entry counts when its signer is a member or a computer at that point. A removal cuts what the
//! removed key said that the removal had not seen and that does not follow it: those entries, and
//! whatever rests on them, count for nothing. It also wins over an entry that brought the same key
//! in without having seen the removal. Two members that remove each other at the same moment are
//! both out. What a removed key said before its removal stays.
//!
//! Logs of versions before 3 are one chain (`also` empty everywhere) whose removals may name the
//! entry they follow (`after`) and whose repeated entries name who first said them (`origin`);
//! they are read as they are.

use crate::identity::{Identity, verify};
use cortex_protocol::contracts::mesh::Member;
use cortex_protocol::contracts::now_ms;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Entries one entry may follow: as many members writing at the same moment.
const MOST_PARENTS: usize = 64;
/// New entries from which their signatures are checked on several threads.
const MANY: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    /// One more than the highest `seq` among the entries this one follows (1 for the first).
    pub seq: u64,
    /// Hex SHA-256 of the entry this one follows (empty for the first).
    pub prev: String,
    /// `add` | `rename` | `revoke` | `addrs` (versions before 3) | `link` (`node`: the id of a
    /// network taken in) | `machine` (`node`: a computer's machine key, which may then sign its
    /// own apps in)
    pub kind: String,
    pub node: String,
    #[serde(default)]
    pub name: String,
    /// Where the member was reached when it was added (versions before 3; now its contact says it,
    /// [`crate::news`]).
    #[serde(default)]
    pub addrs: Vec<String>,
    /// The signing member (hex).
    pub by: String,
    pub ts_ms: u64,
    /// On a `revoke` of a version before 3: the hash of the entry the removal follows, when that is
    /// not `prev`. Left out of the bytes when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after: String,
    /// The key that first said this, when `by` said it again on another copy (versions before 3).
    /// Left out of the bytes when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    /// The hashes of the other entries this one follows, sorted. Left out of the bytes when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// Hex Ed25519 signature by `by` over the entry without this field.
    #[serde(default)]
    pub sig: String,
}

impl Entry {
    fn signed_bytes(&self) -> Vec<u8> {
        let mut unsigned = self.clone();
        unsigned.sig = String::new();
        serde_json::to_vec(&unsigned).unwrap_or_default()
    }

    pub fn hash(&self) -> String {
        hex::encode(Sha256::digest(serde_json::to_vec(self).unwrap_or_default()))
    }

    /// The key that first said this entry: `origin` when another member said it again, else the
    /// signer.
    pub fn author(&self) -> &str {
        if self.origin.is_empty() { &self.by } else { &self.origin }
    }

    fn signed(&self) -> bool {
        hex::decode(&self.sig).is_ok_and(|sig| verify(&self.by, &self.signed_bytes(), &sig))
    }
}

/// The membership as the entries that count leave it.
#[derive(Default, Clone)]
struct View {
    members: Arc<BTreeMap<String, Member>>,
    /// Machine key -> the computer's name.
    machines: BTreeMap<String, String>,
    /// Who brought computers in -> their machine keys.
    brought: HashMap<String, Vec<String>>,
    /// Every machine key that was ever in.
    machine_keys: HashSet<String>,
    /// The nodes a member took out (not the ones that left).
    taken_out: HashSet<String>,
    /// The networks linked in.
    linked: HashSet<String>,
}

impl View {
    fn holds(&self, key: &str) -> bool {
        self.members.contains_key(key) || self.machines.contains_key(key)
    }

    fn apply(&mut self, entry: &Entry) {
        match entry.kind.as_str() {
            "add" => {
                let member = Member { node: entry.node.clone(), name: entry.name.clone(), added_ms: entry.ts_ms, by: entry.by.clone(), addrs: entry.addrs.clone(), local: false };
                Arc::make_mut(&mut self.members).insert(entry.node.clone(), member);
                self.taken_out.remove(&entry.node);
            }
            "machine" => {
                self.machines.insert(entry.node.clone(), entry.name.clone());
                self.machine_keys.insert(entry.node.clone());
                self.brought.entry(entry.by.clone()).or_default().push(entry.node.clone());
                self.taken_out.remove(&entry.node);
            }
            "rename" => {
                if let Some(member) = Arc::make_mut(&mut self.members).get_mut(&entry.node) {
                    member.name = entry.name.clone();
                }
            }
            "addrs" => {
                if let Some(member) = Arc::make_mut(&mut self.members).get_mut(&entry.node) {
                    member.addrs = entry.addrs.clone();
                }
            }
            "revoke" => {
                Arc::make_mut(&mut self.members).remove(&entry.node);
                self.machines.remove(&entry.node);
                if entry.by != entry.node && !self.machine_keys.contains(&entry.by) {
                    self.taken_out.insert(entry.node.clone());
                } else {
                    self.taken_out.remove(&entry.node);
                }
            }
            "link" => {
                self.linked.insert(entry.node.clone());
            }
            _ => {}
        }
    }
}

/// What [`Log::take`] did with a member's entries.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Taken {
    /// The entries that are new here, parents first.
    pub new: Vec<Entry>,
    /// Some follow an entry this copy does not hold: the copies must be compared.
    pub lacking: bool,
}

/// How much of the log somebody else has: the store, the members connected here.
#[derive(Default)]
struct Mark {
    upto: usize,
    /// What they have is another log, which this one took the place of.
    replaced: bool,
}

impl Mark {
    /// What they lack, and whether it takes the place of what they have. Called again it is `None`
    /// until the log changes.
    fn since(&mut self, entries: &[Entry]) -> Option<(bool, Vec<Entry>)> {
        if !self.replaced && self.upto == entries.len() {
            return None;
        }
        let from = if self.replaced { 0 } else { self.upto };
        let replaced = std::mem::replace(&mut self.replaced, false);
        self.upto = entries.len();
        Some((replaced, entries[from..].to_vec()))
    }
}

#[derive(Default)]
pub struct Log {
    /// Every entry, each after the ones it follows.
    entries: Vec<Entry>,
    /// Their hashes, and where each is.
    hashes: Vec<String>,
    at: HashMap<String, usize>,
    /// The entries each one follows.
    parents: Vec<Vec<usize>>,
    /// The entries nothing follows yet.
    heads: BTreeSet<usize>,
    /// Who first said which entries, and which entries brought a key in.
    said: HashMap<String, Vec<usize>>,
    brought_in: HashMap<String, Vec<usize>>,
    view: View,
    /// What each removal cuts, with how many entries were looked at to say so.
    cuts: HashMap<usize, (usize, Vec<usize>)>,
    /// What the store holds, and what the connected members were told.
    saved: Mark,
    told: Mark,
}

impl Log {
    /// A log an earlier version kept as a file (one entry per line), read once to move it into the
    /// store.
    pub fn load(path: &Path) -> Vec<Entry> {
        std::fs::read_to_string(path).map(|text| text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()).unwrap_or_default()
    }

    /// The log these entries are; what does not stand in it is left out.
    pub fn of(entries: Vec<Entry>) -> Log {
        let held = entries.len();
        let mut log = Log::default();
        if let Err(error) = log.take(entries) {
            tracing::warn!(%error, "the membership log could not be read");
        }
        if log.entries.len() < held {
            tracing::warn!(held, read = log.entries.len(), "some entries of the membership log do not stand and are left out");
        }
        log.replacing()
    }

    /// The log as the store holds it: nothing of it is unsaved unless some of it did not stand.
    pub fn stored(entries: Vec<Entry>) -> Log {
        let held = entries.len();
        let mut log = Log::of(entries);
        if log.entries.len() == held {
            log.saved = Mark { upto: held, replaced: false };
        }
        // Whoever connects compares its copy with this one.
        log.told = Mark { upto: log.entries.len(), replaced: false };
        log
    }

    /// What the store lacks, and whether it must drop what it holds first. Called again it is
    /// `None` until the log changes.
    pub fn unsaved(&mut self) -> Option<(bool, Vec<Entry>)> {
        self.saved.since(&self.entries)
    }

    /// What the connected members were not told yet, and whether this log took another's place.
    /// Called again it is `None` until the log changes.
    pub fn untold(&mut self) -> Option<(bool, Vec<Entry>)> {
        self.told.since(&self.entries)
    }

    /// This log takes the place of the one held until now, here and for everyone that has it.
    fn replacing(mut self) -> Log {
        self.saved = Mark { upto: 0, replaced: true };
        self.told = Mark { upto: 0, replaced: true };
        self
    }

    /// An empty log in the place of this one (the node left its network).
    pub fn forgotten() -> Log {
        Log::default().replacing()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The members as the log stands: node id -> member.
    pub fn members(&self) -> &Arc<BTreeMap<String, Member>> {
        &self.view.members
    }

    pub fn is_member(&self, node: &str) -> bool {
        self.view.members.contains_key(node)
    }

    pub fn member(&self, node: &str) -> Option<&Member> {
        self.view.members.get(node)
    }

    /// The computers in this log: machine key -> the computer's name. Every app on a computer
    /// keeps its machine key (`crate::machine`); a machine key signs its own apps in.
    pub fn machines(&self) -> &BTreeMap<String, String> {
        &self.view.machines
    }

    /// Whether a member took `node` out (it comes back only by an invitation). A node that left
    /// was revoked by itself or by its computer's machine key, and is not removed.
    pub fn removed(&self, node: &str) -> bool {
        self.view.taken_out.contains(node)
    }

    /// Whether this log took in the network `id` (a `link` entry naming it).
    pub fn linked(&self, id: &str) -> bool {
        self.view.linked.contains(id)
    }

    /// The network this log is: the hash of its first entry (`Mesh::network` shows its first ten
    /// characters).
    pub fn id(&self) -> Option<&str> {
        self.hashes.first().map(String::as_str)
    }

    /// The first member (the founder) made this node's own cortex.
    pub fn founded(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn holds_entry(&self, hash: &str) -> bool {
        self.at.contains_key(hash)
    }

    // --- comparing two copies --------------------------------------------------------------------

    /// The entries nothing follows yet, sorted: two copies with the same heads are the same.
    pub fn heads(&self) -> Vec<String> {
        let mut heads: Vec<String> = self.heads.iter().map(|at| self.hashes[*at].clone()).collect();
        heads.sort();
        heads
    }

    /// What this copy holds, said shortly: its heads, and entries farther and farther back, so a
    /// copy that lacks the heads still finds where the two parted.
    pub fn have(&self) -> Vec<String> {
        let mut have = self.heads();
        let mut back = 1;
        while back < self.hashes.len() {
            have.push(self.hashes[self.hashes.len() - 1 - back].clone());
            back *= 2;
        }
        if let Some(first) = self.hashes.first() {
            have.push(first.clone());
        }
        have
    }

    /// The entries a copy that said `have` lacks, parents first.
    pub fn missing(&self, have: &[String]) -> Vec<Entry> {
        let held = self.before(have.iter().filter_map(|hash| self.at.get(hash).copied()).collect(), 0);
        self.entries.iter().enumerate().filter(|(at, _)| !held.contains(at)).map(|(_, entry)| entry.clone()).collect()
    }

    /// `from` and every entry they follow, however far back, down to `seq`.
    fn before(&self, mut from: Vec<usize>, seq: u64) -> HashSet<usize> {
        let mut seen = HashSet::new();
        while let Some(at) = from.pop() {
            if self.entries[at].seq >= seq && seen.insert(at) {
                from.extend(&self.parents[at]);
            }
        }
        seen
    }

    /// Whether the entry `late` follows `early`, however far back.
    fn follows(&self, late: usize, early: usize) -> bool {
        late != early && self.entries[late].seq > self.entries[early].seq && self.before(vec![late], self.entries[early].seq).contains(&early)
    }

    // --- taking and making entries ---------------------------------------------------------------

    /// Take a member's entries. One is taken when its signature stands, it follows entries held
    /// here and a key this log ever brought in signed it; whether it counts is read from the whole
    /// ([`Log::read`]). An error: the entries are another network's.
    pub fn take(&mut self, entries: Vec<Entry>) -> Result<Taken, String> {
        let mut seen: HashSet<String> = HashSet::new();
        let fresh: Vec<(String, Entry)> = entries.into_iter().map(|entry| (entry.hash(), entry)).filter(|(hash, _)| !self.at.contains_key(hash) && seen.insert(hash.clone())).collect();
        if fresh.is_empty() {
            return Ok(Taken::default());
        }
        if let (Some(_), Some((_, root))) = (self.entries.first(), fresh.iter().find(|(_, entry)| entry.prev.is_empty())) {
            return Err(format!("the entries belong to another network, which {} began", root.name));
        }
        let signed = signatures(&fresh);
        let mut taken = Taken::default();
        let mut on_top = true;
        for ((hash, entry), signed) in fresh.into_iter().zip(signed) {
            if !signed {
                tracing::warn!(by = %entry.by, seq = entry.seq, "a membership entry whose signature does not verify was left out");
                continue;
            }
            match self.place(&entry) {
                Ok(parents) => {
                    taken.new.push(entry.clone());
                    on_top &= self.put(hash, entry, parents);
                }
                Err(lacks) => taken.lacking |= lacks,
            }
        }
        if !on_top {
            self.read();
        }
        Ok(taken)
    }

    /// The entries `entry` follows here; an error: it has no place here, `true` when it follows
    /// one this copy does not hold.
    fn place(&self, entry: &Entry) -> Result<Vec<usize>, bool> {
        if self.entries.is_empty() {
            let first = entry.prev.is_empty() && entry.also.is_empty() && entry.seq == 1 && entry.kind == "add" && entry.by == entry.node;
            return if first { Ok(Vec::new()) } else { Err(!entry.prev.is_empty()) };
        }
        if entry.also.len() >= MOST_PARENTS || !entry.also.is_sorted() {
            return Err(false);
        }
        let parents: Vec<usize> = std::iter::once(&entry.prev).chain(&entry.also).map(|hash| self.at.get(hash).copied()).collect::<Option<_>>().ok_or(true)?;
        let seq = parents.iter().map(|at| self.entries[*at].seq).max().unwrap_or(0) + 1;
        let known = |key: &str| self.brought_in.contains_key(key);
        let stands = entry.seq == seq && known(&entry.by) && (entry.origin.is_empty() || known(&entry.origin)) && (entry.after.is_empty() || self.at.contains_key(&entry.after));
        if stands { Ok(parents) } else { Err(false) }
    }

    /// Put one entry in; true when it follows everything held before it, and the view was brought
    /// up to date with it alone.
    fn put(&mut self, hash: String, entry: Entry, parents: Vec<usize>) -> bool {
        let at = self.entries.len();
        let on_top = self.heads.len() == parents.len() && parents.iter().all(|parent| self.heads.contains(parent)) && (entry.after.is_empty() || entry.after == entry.prev);
        for parent in &parents {
            self.heads.remove(parent);
        }
        self.heads.insert(at);
        if on_top && (at == 0 || (self.view.holds(&entry.by) && (entry.origin.is_empty() || self.view.holds(&entry.origin)))) {
            self.view.apply(&entry);
        }
        self.said.entry(entry.author().to_owned()).or_default().push(at);
        if matches!(entry.kind.as_str(), "add" | "machine") {
            self.brought_in.entry(entry.node.clone()).or_default().push(at);
        }
        self.at.insert(hash.clone(), at);
        self.hashes.push(hash);
        self.parents.push(parents);
        self.entries.push(entry);
        on_top
    }

    /// Add an entry signed by `me`, following everything this copy holds.
    pub fn append(&mut self, me: &Identity, kind: &str, node: &str, name: &str) -> Entry {
        let mut heads: Vec<usize> = self.heads.iter().copied().collect();
        heads.sort_by(|a, b| self.entries[*b].seq.cmp(&self.entries[*a].seq).then_with(|| self.hashes[*a].cmp(&self.hashes[*b])));
        heads.truncate(MOST_PARENTS);
        let mut also: Vec<String> = heads.iter().skip(1).map(|at| self.hashes[*at].clone()).collect();
        also.sort();
        let mut entry = Entry {
            seq: heads.first().map_or(0, |at| self.entries[*at].seq) + 1,
            prev: heads.first().map(|at| self.hashes[*at].clone()).unwrap_or_default(),
            kind: kind.to_owned(),
            node: node.to_owned(),
            name: name.to_owned(),
            addrs: Vec::new(),
            by: me.hex(),
            ts_ms: now_ms(),
            after: String::new(),
            origin: String::new(),
            also,
            sig: String::new(),
        };
        entry.sig = hex::encode(me.sign(&entry.signed_bytes()));
        if !self.put(entry.hash(), entry.clone(), heads) {
            self.read();
        }
        entry
    }

    // --- what counts -----------------------------------------------------------------------------

    /// Read the membership from every entry (see the module). The removals are taken from the last
    /// to the first; an entry once cut stays cut.
    fn read(&mut self) {
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by(|a, b| self.entries[*a].seq.cmp(&self.entries[*b].seq).then_with(|| self.hashes[*a].cmp(&self.hashes[*b])));
        let mut cut = vec![false; self.entries.len()];
        let counts = loop {
            let counts = self.pass(&order, &cut);
            let mut more = false;
            for at in order.iter().rev().copied().filter(|at| counts[*at] && self.entries[*at].kind == "revoke").collect::<Vec<_>>() {
                for gone in self.cut_by(at) {
                    more |= !std::mem::replace(&mut cut[gone], true);
                }
                if more {
                    break;
                }
            }
            if !more {
                break counts;
            }
        };
        let mut view = View::default();
        for at in order.into_iter().filter(|at| counts[*at]) {
            view.apply(&self.entries[at]);
        }
        self.view = view;
    }

    /// One reading from the first entry with the ones in `cut` left out: which count.
    fn pass(&self, order: &[usize], cut: &[bool]) -> Vec<bool> {
        let mut signers: HashSet<&str> = HashSet::new();
        // Who was taken out, by which entry: the other side of two removals made at once.
        let mut out: HashMap<&str, usize> = HashMap::new();
        let mut counts = vec![false; self.entries.len()];
        for (nth, at) in order.iter().copied().enumerate() {
            let entry = &self.entries[at];
            let may = |key: &str| {
                signers.contains(key) || (entry.kind == "revoke" && out.get(key).is_some_and(|by| self.entries[*by].author() == entry.node && !self.follows(at, *by)))
            };
            if nth > 0 && (cut[at] || !may(&entry.by) || !(entry.origin.is_empty() || may(&entry.origin))) {
                continue;
            }
            counts[at] = true;
            match entry.kind.as_str() {
                "add" | "machine" => {
                    signers.insert(&entry.node);
                    out.remove(entry.node.as_str());
                }
                "revoke" => {
                    signers.remove(entry.node.as_str());
                    out.insert(&entry.node, at);
                }
                _ => {}
            }
        }
        counts
    }

    /// What the removal `at` cuts: what the removed key said that the removal had not seen and
    /// that does not follow it (except its removal of this removal's signer, made at the same
    /// moment), and what brought the key in at the same moment.
    fn cut_by(&mut self, at: usize) -> Vec<usize> {
        let node = self.entries[at].node.as_str();
        let (none, empty) = (Vec::new(), Vec::new());
        let said = self.said.get(node).unwrap_or(&none);
        let brought = self.brought_in.get(node).unwrap_or(&empty);
        let looked = said.len() + brought.len();
        if let Some((seen, cut)) = self.cuts.get(&at)
            && *seen == looked
        {
            return cut.clone();
        }
        let removal = &self.entries[at];
        let oldest = said.iter().chain(brought).map(|entry| self.entries[*entry].seq).min().unwrap_or(0);
        let seen = self.before(self.parents[at].clone(), oldest);
        // A removal of an earlier version may follow an entry farther back than its parents.
        let earlier = (!removal.after.is_empty() && removal.after != removal.prev).then(|| self.at.get(&removal.after)).flatten().map(|point| self.before(vec![*point], oldest));
        let followed = earlier.as_ref().unwrap_or(&seen);
        let open = |entry: usize| entry != at && entry != 0 && !self.follows(entry, at);
        let mut cut: Vec<usize> = said
            .iter()
            .copied()
            .filter(|entry| !followed.contains(entry) && open(*entry))
            .filter(|entry| !(self.entries[*entry].kind == "revoke" && self.entries[*entry].node == removal.author() && !seen.contains(entry)))
            .collect();
        cut.extend(brought.iter().copied().filter(|entry| !seen.contains(entry) && open(*entry)));
        self.cuts.insert(at, (looked, cut.clone()));
        cut
    }

    // --- linking, computers ----------------------------------------------------------------------

    /// Take in the network `old` this node was in: a `link` entry naming it, then its members
    /// ([`Log::carry_over`]). Its members move onto this log when it reaches them
    /// (`Mesh::linked_log`), so joining a second network links the two instead of leaving one.
    pub fn link(&mut self, me: &Identity, old: &Log) {
        let Some(id) = old.id() else { return };
        if self.id() == Some(id) {
            return;
        }
        if !self.linked(id) {
            self.append(me, "link", id, "");
        }
        self.carry_over(me, old);
    }

    /// A `machine` for each computer of `old` this log does not hold, then an `add` for each of its
    /// members; one this log revoked stays out (a member removed it, or it left).
    pub fn carry_over(&mut self, me: &Identity, old: &Log) {
        let was_in = |log: &Log, key: &str| log.brought_in.contains_key(key);
        for (key, name) in old.machines() {
            if !self.machines().contains_key(key) && !self.removed(key) {
                self.append(me, "machine", key, name);
            }
        }
        for (node, member) in old.members().iter() {
            if !self.is_member(node) && !was_in(self, node) {
                self.append(me, "add", node, &member.name);
            }
        }
    }

    /// The machine key of the computer a member is on: the key that signed it in, or that it
    /// brought in.
    pub fn machine_of(&self, node: &str) -> Option<&str> {
        let signed_in = self.member(node).map(|member| member.by.as_str()).filter(|by| self.machines().contains_key(*by));
        signed_in.or_else(|| self.view.brought.get(node).and_then(|keys| keys.iter().find(|key| self.machines().contains_key(*key))).map(String::as_str))
    }

    /// A member and everything of its computer, apps first and machine keys last: the machine
    /// keys that signed it in or that it brought in, and every member those keys signed in or
    /// that brought them in. Removing or leaving takes the whole computer out, or its machine key
    /// would sign its apps straight back in.
    pub fn computer_of(&self, node: &str) -> Vec<String> {
        let brought = |by: &str| self.view.brought.get(by).into_iter().flatten().filter(|key| self.machines().contains_key(*key));
        let mut keys: BTreeSet<&str> = brought(node).map(String::as_str).collect();
        keys.extend(self.member(node).map(|member| member.by.as_str()).filter(|by| self.machines().contains_key(*by)));
        let mut computer = vec![node.to_owned()];
        if !keys.is_empty() {
            computer.extend(
                self.members().iter().filter(|(app, member)| app.as_str() != node && (keys.contains(member.by.as_str()) || brought(app).any(|key| keys.contains(key.as_str())))).map(|(app, _)| app.clone()),
            );
        }
        computer.extend(keys.into_iter().map(str::to_owned));
        computer
    }

    /// Fold in the computer's shared log (`crate::machine`): the entries of this network; or
    /// another network that linked this one in, or that this computer is in (its machine key is in
    /// it), when `stands` accepts it, with this app signed in by the machine key when it is not a
    /// member and this app's own network linked in. Nothing changes for a copy of a network this
    /// log already linked in, or a network this computer is not in. True when this log changed.
    pub fn absorb(&mut self, me: &Identity, machine: &Identity, file: Vec<Entry>, name: &str, stands: impl FnOnce(&Log) -> bool) -> bool {
        let Some(theirs) = file.first().map(Entry::hash) else { return false };
        let node = me.hex();
        if self.id() == Some(theirs.as_str()) {
            let mut changed = self.take(file).is_ok_and(|taken| !taken.new.is_empty());
            changed |= self.sign_in(machine, &node, name);
            return changed;
        }
        let mut candidate = Log::of(file);
        if !stands(&candidate) {
            return false;
        }
        if let Some(mine) = self.id()
            && self.linked(&theirs)
            && !(candidate.linked(mine) && theirs.as_str() < mine)
        {
            return false;
        }
        if !candidate.sign_in(machine, &node, name) && !candidate.is_member(&node) {
            return false;
        }
        if self.members().len() > 1 {
            candidate.link(me, self);
        }
        *self = candidate.replacing();
        true
    }

    /// Move onto `theirs`, another network's log that took this one in (`link`), with the members
    /// this one holds that it does not. `None`: the two are not linked, or this node is not in it;
    /// false: it is this network that took the other in, whose copy is an old one. Two networks that
    /// took each other in at once settle on the one with the smaller id.
    pub fn move_onto(&mut self, me: &Identity, theirs: Vec<Entry>) -> Option<bool> {
        let mut candidate = Log::of(theirs);
        let (mine, other) = (self.id()?, candidate.id()?);
        let took_mine = candidate.linked(mine);
        if self.linked(other) && !(took_mine && other < mine) {
            return Some(false);
        }
        if !took_mine || !candidate.is_member(&me.hex()) {
            return None;
        }
        candidate.carry_over(me, self);
        *self = candidate.replacing();
        Some(true)
    }

    /// Take the log of the network this node was just let into in the place of its own; the members
    /// of the one it was in come along ([`Log::link`]). An error: it is not that network's, or this
    /// node is not in it.
    pub fn adopt(&mut self, me: &Identity, network: &str, entries: Vec<Entry>) -> Result<(), String> {
        let mut candidate = Log::of(entries);
        if candidate.id() != Some(network) || !candidate.is_member(&me.hex()) {
            return Err("the other side did not admit this node".to_owned());
        }
        if self.members().len() > 1 {
            candidate.link(me, self);
        }
        *self = candidate.replacing();
        Ok(())
    }

    /// Sign this app in with its computer's machine key: when the key is in this log, the app is
    /// not a member, and no member took the app out. True when an `add` was made.
    fn sign_in(&mut self, machine: &Identity, node: &str, name: &str) -> bool {
        if self.is_member(node) || !self.machines().contains_key(&machine.hex()) || self.removed(node) {
            return false;
        }
        self.append(machine, "add", node, name);
        true
    }

    /// Bring this app's computer into its network: a `machine` entry for the machine key, signed
    /// by this app, once this app is a member of a network with others and the key is not in it.
    /// A computer a member removed is not brought back. True when the entry was made.
    pub fn bring_machine(&mut self, me: &Identity, machine: &Identity, name: &str) -> bool {
        let key = machine.hex();
        if self.members().len() < 2 || !self.is_member(&me.hex()) || self.machines().contains_key(&key) || self.removed(&key) {
            return false;
        }
        self.append(me, "machine", &key, name);
        true
    }
}

/// Which of these entries carry a signature that stands, checked on every core when they are many
/// (a computer that joins a large network takes its whole log at once).
fn signatures(entries: &[(String, Entry)]) -> Vec<bool> {
    let check = |part: &[(String, Entry)]| -> Vec<bool> { part.iter().map(|(_, entry)| entry.signed()).collect() };
    if entries.len() < MANY {
        return check(entries);
    }
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    std::thread::scope(|scope| {
        let parts: Vec<_> = entries.chunks(entries.len().div_ceil(cores)).map(|part| (part.len(), scope.spawn(move || check(part)))).collect();
        parts.into_iter().flat_map(|(len, part)| part.join().unwrap_or_else(|_| vec![false; len])).collect()
    })
}

/// Where an earlier version kept the log.
pub fn log_path(home: &Path) -> PathBuf {
    crate::store::mesh_dir(home).join("members.jsonl")
}
