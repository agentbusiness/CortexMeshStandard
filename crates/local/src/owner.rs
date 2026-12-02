//! What "this person's alone" is on each system.
//!
//! On Unix a folder or file is this person's alone by its owner and its mode bits. Windows has
//! neither: there the proof is where the folder is. The cortex-network folder is in the
//! person's profile, whose access list lets in that person, the system and the computer's
//! administrators, and everything made inside inherits it. A folder named by
//! `CORTEX_NETWORK_DIR` on Windows is as private as whoever named it made it.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};

/// The person's home folder: `HOME`, else `USERPROFILE` (Windows sets only the second).
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|home| !home.is_empty()).or_else(|| std::env::var_os("USERPROFILE").filter(|home| !home.is_empty())).map(PathBuf::from)
}

/// Close a folder to everyone but its owner (0700).
pub fn close_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Close a file to everyone but its owner (0600).
pub fn close_file(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// A new, empty file only its owner reads and writes (0600), replacing the one there.
pub fn create_closed(file: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(file)
}

/// Whether what `meta` describes is this person's and nobody else reads or writes it.
pub fn mine_alone(meta: &Metadata) -> bool {
    mine_without(meta, 0o077)
}

/// Whether what `meta` describes is this person's and nobody else writes it.
pub fn mine_to_write(meta: &Metadata) -> bool {
    mine_without(meta, 0o022)
}

/// This person's, with none of the mode bits in `others` set.
fn mine_without(meta: &Metadata, others: u32) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        meta.uid() == uid && meta.mode() & others == 0
    }
    #[cfg(not(unix))]
    {
        let _ = (meta, others);
        true
    }
}

/// Whether the process `pid` exists.
pub fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let pid = sysinfo::Pid::from_u32(pid);
        // A process list that cannot be read proves nothing: the process counts as there.
        let Ok(mut system) = sysinfo::System::new() else { return true };
        system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        system.process(pid).is_some()
    }
}
