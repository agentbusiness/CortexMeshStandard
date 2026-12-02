//! The cortex-network folder: `~/.cortex-network` (0700), moved by `CORTEX_NETWORK_DIR`. Every app
//! of this person on this computer reads and writes it; nothing in it is used unless the folder is
//! this person's alone.

use crate::owner;
use std::path::PathBuf;

/// The cortex-network folder of this person.
pub fn dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CORTEX_NETWORK_DIR").filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(owner::home()?.join(".cortex-network"))
}

/// The folder, made (0700) when missing; `None` when it is not this person's alone, and then
/// nothing in it is read or written.
pub fn private_dir() -> Option<PathBuf> {
    let dir = dir()?;
    if !dir.exists() && std::fs::create_dir_all(&dir).is_ok() {
        owner::close_dir(&dir);
    }
    let meta = std::fs::metadata(&dir).ok()?;
    owner::mine_alone(&meta).then_some(dir)
}
