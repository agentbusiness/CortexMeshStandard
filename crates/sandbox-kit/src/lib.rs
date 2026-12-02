//! The write sandbox every agent command runs in: macOS `sandbox-exec`, Linux Landlock.
//!
//! 1. `Policy::new(home, data_dir, extra_write_paths)` once per plugin instance.
//! 2. `policy.sandbox(workspace, venv, grants)` for a session, `grants` from
//!    `sandbox::grants(&approved_classes)`.
//! 3. `sandbox.command(program)` gives the confined `std::process::Command`.
//!
//! For a command another app on this computer asked for, `policy.for_caller(caller_home)` protects
//! the asking app's home as the serving app's own is.
//!
//! - [`sandbox`]: the policy ([`sandbox::Policy`]), a session's confinement ([`sandbox::Sandbox`]),
//!   the approval classes that widen it, and how a refused write reads in command output;
//! - [`landlock`]: the Linux ruleset behind [`sandbox::Sandbox`] there.

#[cfg(target_os = "linux")]
pub mod landlock;
pub mod sandbox;
mod util;
