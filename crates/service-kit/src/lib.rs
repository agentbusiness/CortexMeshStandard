//! The caller's side of shared services (`cortex_protocol::contracts::service`) and the one place a
//! service's answers become text for a model.
//!
//! 1. [`client::provider`]: the app on this computer that offers a service now, or `None` (the
//!    caller then does the work itself).
//! 2. [`client::run`]: a `run` call; the answer is a job, "elsewhere" (the provider is gone or
//!    restarting: do it yourself) or a failure to report.
//! 3. [`client::read`]: a `read`, `list` or `get`.
//! 4. [`text`]: what a model reads; a provider that fills `Job.text` is shown as it wrote it.
//!
//! `client::Link` is the caller's connection to its frame (`cortex_protocol::Ctx` implements it).

pub mod client;
pub mod text;

pub use client::{Link, Provider, Ran};
