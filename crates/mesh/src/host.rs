//! What the mesh needs of the app it runs in: the one seam between the mesh and an app.
//!
//! An app with a frame uses [`crate::frame`]'s host: calls go to the frame, the frame routes them.
//! A frame-free app implements [`Host`] itself and answers the same calls in process: `model.*`,
//! `frame.*` (the card's machine, plugins, sessions and projects), the `memory@1` methods the mesh
//! keeps its records through (`cortex_protocol::contracts::graph`, `records::methods`), and the
//! services it shares.

use crate::live::{Connection, RecvStream, SendStream};
use crate::service::Mesh;
use cortex_protocol::contracts::mesh::Card;
use cortex_protocol::{BoxFuture, RpcError, codes};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// The mesh's handle on its app.
pub type Ctx = Arc<dyn Host>;

/// A call whose stream items arrive before its result.
pub trait Streamed: Send {
    /// The next stream item; `None` once the call has ended.
    fn next(&mut self) -> BoxFuture<'_, Option<Value>>;
    /// The call's result.
    fn finish(self: Box<Self>) -> BoxFuture<'static, Result<Value, RpcError>>;
    /// Ask the callee to stop.
    fn cancel(&self);
}

/// A streaming call on the host.
pub type CallStream = Box<dyn Streamed>;

/// A category served here from a member: the host routes the category's calls (or only the
/// sessions it binds) to [`Mesh::call_member`] while the route stands.
pub struct Route {
    /// The category and its contract.
    pub category: String,
    pub contract: String,
    /// The member, and its model the calls name (its card's `plugin`; empty: the member's only one).
    pub node: String,
    pub plugin: String,
    /// The methods the member's plugin serves.
    pub provides: Vec<String>,
    /// `sessions`: only the claimed sessions routed to it; `handover`: the whole category, with this
    /// app's own plugin of it stopped while the route stands.
    pub scope: String,
    /// The member's events of the category are published here too.
    pub events: bool,
    /// Runs once when the route ends.
    pub ended: Box<dyn FnOnce() + Send>,
}

/// A route that stands.
pub struct Client {
    /// How the host names the route (sessions are bound to it).
    pub instance: String,
    /// Cancelled: the route ends.
    pub stop: CancellationToken,
}

/// What only the app can do for the mesh.
pub trait Host: Send + Sync + 'static {
    /// The app's mesh options (`relays`, `gateway`, `join`, …), as a JSON object.
    fn options(&self) -> Value;

    /// Where plugins' live data lives, when the app has plugins (a card hashes it).
    fn live_root(&self) -> Option<&Path> {
        None
    }

    /// One call of the app (a method of any category the app serves).
    fn call(&self, method: &str, params: Value) -> BoxFuture<'static, Result<Value, RpcError>>;

    /// One call with its stream items. `relayed`: made on a member's behalf, not the app's own.
    fn call_stream(&self, method: &str, params: Value, relayed: bool) -> Result<CallStream, RpcError>;

    /// An event of the mesh, to the app's subscribers.
    fn publish(&self, topic: &str, data: Value);

    /// A member said something to the whole network under a topic of the app's own
    /// ([`Mesh::publish_news`]); no `data`: it took back what it said there before.
    fn news(&self, topic: &str, key: &str, node: &str, data: Option<Value>) {
        let _ = (topic, key, node, data);
    }

    /// Whether `proof` shows that a member is one of the computers that are always on
    /// ([`Mesh::set_server`]): they are sought as neighbours and take many, so the app accepts only
    /// what someone who may say so signed. An app without such computers accepts none.
    fn server_stands(&self, node: &str, proof: &str) -> bool {
        let _ = (node, proof);
        false
    }

    /// Methods of the app (whole names) that a member that may work here calls on this computer as
    /// its own window would, beside the person's `serve_members` prefixes: what the app's own
    /// computers in the network hand it (a token a member gives). None by default.
    fn serves_members(&self) -> &[String] {
        &[]
    }

    /// What only the app knows about itself, added to this computer's card after the mesh built it.
    fn amend_card<'a>(&'a self, card: &'a mut Card) -> BoxFuture<'a, ()> {
        let _ = card;
        Box::pin(async {})
    }

    /// Serve a category here from a member; `None`: this app cannot route a category (its calls
    /// to a member's model go through [`Mesh::call_member`] directly).
    fn route(&self, mesh: &Arc<Mesh>, route: Route) -> Option<BoxFuture<'static, Result<Client, RpcError>>> {
        let _ = (mesh, route);
        None
    }

    /// What a member's window needs to open this app's projects (`mesh.window.ticket`).
    fn window_ticket(&self) -> Result<Value, RpcError> {
        Err(RpcError::new(codes::UNAVAILABLE, "this app opens no window for members"))
    }

    /// A member's window on this app (`mesh.window`), already admitted: the stream's bytes to and
    /// from the app until either side closes.
    fn serve_window<'a>(&'a self, node: &'a str, params: Value, send: &'a mut SendStream, recv: &'a mut RecvStream) -> BoxFuture<'a, Result<(), String>> {
        let _ = (node, params, send, recv);
        Box::pin(async { Err("this app opens no window for members".to_owned()) })
    }

    /// Show `url` in the app's window, in the page `tab` when it is still open, else in a new one
    /// in the background that `owner` names; the page's id.
    fn show_page(&self, tab: Option<String>, url: String, owner: String) -> BoxFuture<'static, Result<String, RpcError>> {
        let _ = (tab, url, owner);
        Box::pin(async { Err(RpcError::new(codes::UNAVAILABLE, "this app shows no pages")) })
    }

    /// Close a page [`Host::show_page`] opened.
    fn close_page(&self, tab: String) -> BoxFuture<'static, ()> {
        let _ = tab;
        Box::pin(async {})
    }

    /// A member's live connection (`cortex/live/2`), already admitted. An app without live media
    /// closes it, and the member's app stops asking.
    fn serve_live(&self, node: String, connection: Connection) -> BoxFuture<'static, ()> {
        let _ = node;
        connection.close(3u32.into(), b"no live media here");
        Box::pin(async {})
    }
}
