//! The approval classes a session's write sandbox grants (`sandbox-kit`), as the tools contract
//! carries them in `tools.approve`.

pub mod approval_classes {
    /// `write_outside:<absolute dir or file>`: commands of the session may write there although it
    /// is outside the write sandbox (workspace, CORTEX_HOME, temp dirs, package caches, the
    /// session's Python venv).
    pub const WRITE_OUTSIDE_PREFIX: &str = "write_outside:";
    /// `lift:<command>`: that command runs without the write sandbox (writes anywhere, and the
    /// network, an offline workspace's too).
    pub const LIFT_PREFIX: &str = "lift:";
}
