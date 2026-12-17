//! The cortex-network on one computer: every app of this person on it is in the same network,
//! whether the others run or not.
//!
//! - **The machine key** (`cortex-network machine` in the Keychain, or the Secret Service, with the
//!   home folder as the account; [`crate::identity::Identity::machine`]): one Ed25519 key every app
//!   on this computer reads. It never connects. A `machine` entry in the membership log makes it a
//!   signer there, and it signs in only the apps of its own computer (an `add` whose `by` is the
//!   machine key, `Log::absorb`). So an app that starts while the others are closed takes its place
//!   in the network by itself: no invitation, no other app running.
//! - **The shared log** (`~/.cortex-network/network.json`, the folder 0700 and the file 0600;
//!   `CORTEX_NETWORK_DIR` moves the folder): the membership log as the app that changed it last
//!   left it. Every app looks at it at start and every 15 s, reads it when it changed, and writes it
//!   when its own log holds what the file does not (at once when it joins or leaves a network). It
//!   holds public keys and signatures only: a copy of it lets nobody in.
//! - **The rollback guard** (`cortex-network log` in the Keychain): the id, length and heads of the
//!   log written last. Another network's file that does not reach it (an older copy put back, say to
//!   bring in a computer a member removed) is not taken, and a write never loses an entry of the
//!   file.
//!
//! Each app stays its own member with its own key, connection, card and resources: its model is
//! its own and is lent as its own. The machine key only says which computer the apps are on.
//! Removing a member removes its computer (`Log::computer_of`); leaving takes the computer out.
//! Two networks meet by a link (`Log::link`): the network in the file is the computer's, and an
//! app on another one links its own into it.

use crate::identity::{Identity, kept_get, kept_set};
use crate::members::{Entry, Log};
use crate::service::{Mesh, lock};
use cortex_local::{network, owner};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

/// The shared log's file in the folder.
const LOG_FILE: &str = "network.json";
/// The Keychain (Secret Service) service of the rollback guard.
const GUARD: &str = "cortex-network log";

/// This computer's machine key, read once; `None` (with a warning) when no store holds or takes it.
pub fn identity() -> Option<&'static Identity> {
    static MACHINE: OnceLock<Option<Identity>> = OnceLock::new();
    MACHINE
        .get_or_init(|| match Identity::machine() {
            Ok(machine) => Some(machine),
            Err(error) => {
                tracing::warn!(%error, "no machine key: this app joins its computer's network only by an invitation");
                None
            }
        })
        .as_ref()
}

/// The guard's account: the person's home folder, as the machine key's.
fn guard_account() -> Option<String> {
    Some(owner::home()?.display().to_string())
}

/// A file as it was last looked at: when it was written, and how long it is.
type Stamp = (SystemTime, u64);

/// What this app knows of the shared file: the file as it read or wrote it last, and how many of its
/// own log's entries went into it, with the network they were of.
#[derive(Default)]
pub(crate) struct Shared {
    seen: Option<Stamp>,
    written: Option<(String, usize)>,
}

fn path() -> Option<PathBuf> {
    Some(network::private_dir()?.join(LOG_FILE))
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    owner::mine_alone(&meta).then(|| Some((meta.modified().ok()?, meta.len()))).flatten()
}

fn entries_in(path: &Path) -> Option<Vec<Entry>> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Whether `log` is at least the log written last: the same network with every entry that was the
/// last then, or one that linked that network in. No guard: true.
fn reaches_guard(log: &Log) -> bool {
    let Some(text) = guard_account().and_then(|account| kept_get(GUARD, &account)) else { return true };
    let mut parts = text.splitn(3, ':');
    let (Some(id), Some(len), Some(heads)) = (parts.next(), parts.next().and_then(|len| len.parse::<usize>().ok()), parts.next()) else { return true };
    let stands = log.linked(id) || (log.id() == Some(id) && log.entries().len() >= len && heads.split(',').all(|head| log.holds_entry(head)));
    if !stands {
        tracing::warn!("the shared membership log is older than the one written last; it is not taken");
    }
    stands
}

/// Put the entries into the shared file, and raise the guard to them.
fn write(path: &Path, entries: &[Entry], guard: &str) -> bool {
    use std::io::Write;
    let Ok(text) = serde_json::to_vec(entries) else { return false };
    let tmp = path.with_extension("json.tmp");
    let written = owner::create_closed(&tmp).and_then(|mut out| out.write_all(&text));
    if written.is_err() || std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        tracing::warn!("the shared membership log could not be written");
        return false;
    }
    if !guard_account().is_some_and(|account| kept_set(GUARD, &account, guard)) {
        tracing::warn!("the shared membership log's guard could not be kept");
    }
    true
}

impl Mesh {
    /// Keep this app in its computer's network, at start and every 15 s: fold the shared log in
    /// (`Log::absorb`: this app signed in by the machine key, its own network linked in), bring
    /// this computer's machine key into a network this app is in (`Log::bring_machine`), and leave
    /// the result in the shared folder for the apps that start later.
    pub async fn sync_machine(self: &Arc<Self>) {
        if !self.loaded() {
            return;
        }
        let Some(machine) = identity() else { return };
        let file = self.read_shared();
        let name = self.name();
        let changed = {
            let mut log = lock(&self.log);
            let absorbed = file.is_some_and(|file| log.absorb(&self.me, machine, file, &name, reaches_guard));
            log.bring_machine(&self.me, machine, &name) | absorbed
        };
        if !self.in_log(&self.me.hex()) && changed {
            // The computer left, or a member removed it: this app is alone again.
            tracing::info!("this computer is no longer in its network");
            self.forget_network();
            return;
        }
        if self.network().is_some() {
            self.share_log();
        }
        if changed {
            self.log_changed();
            self.spread_log(None).await;
            self.look_for_neighbours();
        }
    }

    /// The shared log, when it changed since this app last looked.
    fn read_shared(&self) -> Option<Vec<Entry>> {
        let path = path()?;
        let stamp = stamp(&path)?;
        if lock(&self.shared).seen == Some(stamp) {
            return None;
        }
        let entries = entries_in(&path)?;
        lock(&self.shared).seen = Some(stamp);
        Some(entries)
    }

    /// Leave this log in the shared folder when it holds what was not written there yet. A file with
    /// entries this log lacks, or of a network that linked this one in, is newer and stays: it is
    /// read with the next look.
    fn share_log(&self) {
        let Some(path) = path() else { return };
        let (entries, id, guard) = {
            let log = lock(&self.log);
            let Some(id) = log.id() else { return };
            if lock(&self.shared).written.as_ref().is_some_and(|(of, upto)| of == id && *upto == log.entries().len()) {
                return;
            }
            (log.entries().to_vec(), id.to_owned(), format!("{id}:{}:{}", log.entries().len(), log.heads().join(",")))
        };
        let held = entries_in(&path).unwrap_or_default();
        if held.len() != entries.len() || held != entries {
            let newer = {
                let log = lock(&self.log);
                if held.first().map(Entry::hash).is_some_and(|theirs| theirs == id) {
                    held.iter().any(|entry| !log.holds_entry(&entry.hash()))
                } else {
                    held.iter().any(|entry| entry.kind == "link" && entry.node == id)
                }
            };
            if newer {
                lock(&self.shared).seen = None;
                return;
            }
            if !write(&path, &entries, &guard) {
                return;
            }
        }
        *lock(&self.shared) = Shared { seen: stamp(&path), written: Some((id, entries.len())) };
    }

    /// The other apps on this computer learn from the shared log that this one left its network, or
    /// was taken out of it.
    pub(crate) fn leave_for_apps(&self) {
        if lock(&self.log).entries().len() > 1 {
            self.share_log();
        }
    }
}
