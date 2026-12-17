//! The mesh: this person's computers and the apps on them, linked by key. Pairing with a short
//! code, a signed membership log, encrypted connections over the local network or a relay,
//! capability cards, claims of the network's models and lending of this computer's, handover to
//! the app that serves a tag first on a computer, shared services, what the person shares with
//! members and guests, a member's running app shown here, the share gateway, and files and
//! container images sent as streams.
//!
//! An app declares what it is ([`Config`]) and implements [`Host`] for what only it can do; an app
//! with a frame uses [`frame`], which is the whole mesh plugin.

pub mod borrow;
pub mod card;
pub mod claims;
pub mod config;
pub mod files;
pub mod forward;
pub mod frame;
pub mod gateway;
pub mod handover;
pub mod host;
pub mod identity;
pub mod images;
#[cfg(target_os = "macos")]
pub mod keychain;
pub mod live;
mod log_exchange;
pub mod machine;
pub mod members;
mod neighbours;
pub mod net;
pub mod news;
pub mod pairing;
mod passing;
pub mod person;
pub mod place;
pub mod projects;
pub mod service;
pub mod services;
pub mod shares;
pub mod store;
pub mod words;

pub use config::{Config, Lent};
pub use host::{CallStream, Ctx, Host, Route, Streamed};
pub use service::Mesh;
