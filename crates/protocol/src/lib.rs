//! The Cortex Plugin Protocol (CPP/1) and the contracts of the mesh standard.
//!
//! Length-prefixed JSON messages ([`envelope::Message`]) carry requests, streamed items, final
//! responses, events and cancellations between a frame and its plugins, and between the members of
//! a mesh. [`contracts`] holds the shared contracts; an app adds its own beside them.

pub mod codec;
pub mod conn;
pub mod contracts;
pub mod envelope;
#[cfg(feature = "host")]
pub mod host;
pub mod plugin;
pub mod sha256;
pub mod version;

pub use conn::{BoxFuture, CallStream, Connection, Handler, IncomingRequest, ItemSink, NoHandler, Responder};
pub use envelope::{Message, RpcError, codes, parse_params, to_value};
pub use plugin::{Call, Ctx, Plugin, PluginEnv, run_plugin, run_plugin_with};

/// Protocol version spoken by this crate.
pub const PROTOCOL_VERSION: &str = "CPP/1";

/// This SDK's version, as a member states it on its card (`mesh::Card::standard`).
pub const STANDARD_VERSION: &str = env!("CARGO_PKG_VERSION");
