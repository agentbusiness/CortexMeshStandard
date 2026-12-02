//! The apps of this person running on this computer.
//!
//! Every running app writes one small file into the cortex-network folder's `apps/`
//! (`<software>-<node>.json`, the folder 0700, the file 0600): its node id, software, name, home
//! folder, process id and the loopback addresses it listens on. The others read it and skip files
//! whose process is gone. Being able to write into this person's folder is the proof; the trust
//! ends when the file or its process goes.

use crate::{network, owner};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// One running app, as it declares itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalApp {
    pub node: String,
    pub software: String,
    pub name: String,
    /// The app's home folder.
    pub home: String,
    pub pid: u32,
    /// Loopback addresses of its endpoint (`127.0.0.1:<port>`).
    pub addrs: Vec<String>,
}

fn dir() -> Option<PathBuf> {
    Some(network::private_dir()?.join("apps"))
}

fn file_of(software: &str, node: &str) -> Option<PathBuf> {
    Some(dir()?.join(format!("{software}-{}.json", &node[..node.len().min(16)])))
}

/// Write (or refresh) this app's file; nothing is written when it is unchanged.
pub fn announce(me: &LocalApp) {
    let (Some(dir), Some(file)) = (dir(), file_of(&me.software, &me.node)) else { return };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    owner::close_dir(&dir);
    let Ok(text) = serde_json::to_vec_pretty(me) else { return };
    if std::fs::read(&file).is_ok_and(|current| current == text) {
        return;
    }
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        owner::close_file(&tmp);
        let _ = std::fs::rename(&tmp, &file);
    }
}

/// Remove this app's file (on shutdown), unless a newer process of it wrote it since.
pub fn withdraw(software: &str, node: &str) {
    let Some(file) = file_of(software, node) else { return };
    let writer = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<LocalApp>(&bytes).ok()).map(|app| app.pid);
    if writer == Some(std::process::id()) {
        let _ = std::fs::remove_file(file);
    }
}

/// Every app running on this computer as this person, this one included: node -> app.
pub fn running() -> HashMap<String, LocalApp> {
    let mut found = HashMap::new();
    let Some(dir) = dir() else { return found };
    // Only a folder of this person that nobody else can write into is a proof.
    if !std::fs::metadata(&dir).is_ok_and(|meta| owner::mine_to_write(&meta)) {
        return found;
    }
    let Ok(entries) = std::fs::read_dir(&dir) else { return found };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") || !entry.metadata().is_ok_and(|meta| owner::mine_to_write(&meta)) {
            continue;
        }
        let Some(app) = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<LocalApp>(&bytes).ok()) else { continue };
        if owner::alive(app.pid) {
            found.insert(app.node.clone(), app);
        }
    }
    found
}

/// Loopback addresses for the sockets an endpoint is bound to.
pub fn loopback(bound: &[std::net::SocketAddr]) -> Vec<String> {
    bound
        .iter()
        .map(|addr| match addr {
            std::net::SocketAddr::V4(v4) => std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, v4.port())),
            std::net::SocketAddr::V6(v6) => std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, v6.port())),
        })
        .map(|addr| addr.to_string())
        .collect()
}
