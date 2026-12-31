//! The mesh as a frame's plugin: [`main`] is the whole executable of an app's mesh plugin, and
//! [`FrameHost`] is the [`Host`] it gives the mesh. Calls go to the frame; a category served from a
//! member is a client of the frame that serves it (the frame lets a client do that) and forwards
//! every request the frame routes to it to the member, piping items, the result and cancellation.
//! [`main_with`] adds what the app serves in its mesh plugin itself ([`Extra`]); [`serve_with`] is
//! the same plugin as a task of a process that runs several, on a stream and environment it is
//! given.

use crate::config::Config;
use crate::host::{CallStream, Client, Host, Route, Streamed};
use crate::service::{Mesh, PROVIDES, SUBSCRIBES, lock};
use cortex_protocol::contracts::lifecycle::{Hello, HelloAck, ProbeCheck, ProbeReport};
use cortex_protocol::contracts::mesh::Card;
use cortex_protocol::{BoxFuture, Call, Message, Plugin, PluginEnv, RpcError, codes, run_plugin, run_plugin_with};
use futures_util::{SinkExt, StreamExt};
use iroh::endpoint::{RecvStream, SendStream};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_util::sync::CancellationToken;

/// What only the app adds to this computer's card, given the app's frame connection.
pub type Amend = for<'a> fn(&'a cortex_protocol::Ctx, &'a mut Card) -> BoxFuture<'a, ()>;

/// The app's answer to one of its own methods ([`Extra::methods`]): the frame connection, the
/// method and its params. It may hold what the app keeps while this plugin serves.
pub type ExtraCall = Arc<dyn Fn(cortex_protocol::Ctx, String, Value) -> BoxFuture<'static, Result<Value, RpcError>> + Send + Sync>;

/// The app told of one of the mesh's events ([`Extra::topics`]): the frame connection, the topic
/// and its data.
pub type ExtraEvent = Arc<dyn Fn(cortex_protocol::Ctx, String, Value) -> BoxFuture<'static, ()> + Send + Sync>;

/// What an app serves in its mesh plugin beside `mesh@1` ([`main_with`]).
#[derive(Clone, Default)]
pub struct Extra {
    /// Methods of the `mesh` category the app answers itself, with `call`; the frame routes them
    /// to this plugin as any other.
    pub methods: Vec<String>,
    pub call: Option<ExtraCall>,
    /// Topics of the mesh's own events the app is told of too, with `event`, once they are
    /// published.
    pub topics: Vec<String>,
    pub event: Option<ExtraEvent>,
    /// Methods of the app (whole names) a member that may work here calls on this computer as its
    /// own window would ([`Host::serves_members`]).
    pub serve_members: Vec<String>,
}

/// The window's pages, served by the frame's shell (the `browser` category its window serves).
const BROWSER_OPEN: &str = "browser.open";
const BROWSER_NAVIGATE: &str = "browser.navigate";
const BROWSER_CLOSE: &str = "browser.close";

/// How long the frame has to answer a client's hello.
const HELLO_WAIT: Duration = Duration::from_secs(10);

/// The mesh's host in an app with a frame.
pub struct FrameHost {
    ctx: cortex_protocol::Ctx,
    amend: Option<Amend>,
    extra: Arc<Extra>,
}

impl Streamed for cortex_protocol::CallStream {
    fn next(&mut self) -> BoxFuture<'_, Option<Value>> {
        Box::pin(cortex_protocol::CallStream::next(self))
    }

    fn finish(self: Box<Self>) -> BoxFuture<'static, Result<Value, RpcError>> {
        Box::pin(cortex_protocol::CallStream::finish(*self))
    }

    fn cancel(&self) {
        cortex_protocol::CallStream::cancel(self);
    }
}

impl Host for FrameHost {
    fn options(&self) -> Value {
        self.ctx.config()
    }

    fn live_root(&self) -> Option<&Path> {
        self.ctx.env.live_root.as_deref()
    }

    fn call(&self, method: &str, params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
        let (ctx, method) = (self.ctx.clone(), method.to_owned());
        Box::pin(async move { ctx.call(&method, params).await })
    }

    fn call_stream(&self, method: &str, params: Value, relayed: bool) -> Result<CallStream, RpcError> {
        let stream = if relayed { self.ctx.relay_stream(method, params)? } else { self.ctx.call_stream(method, params)? };
        Ok(Box::new(stream))
    }

    fn publish(&self, topic: &str, data: Value) {
        let told = self.extra.event.as_ref().filter(|_| self.extra.topics.iter().any(|wanted| wanted == topic));
        match told {
            Some(event) => {
                self.ctx.publish(topic, data.clone());
                tokio::spawn(event(self.ctx.clone(), topic.to_owned(), data));
            }
            None => self.ctx.publish(topic, data),
        }
    }

    fn serves_members(&self) -> &[String] {
        &self.extra.serve_members
    }

    fn amend_card<'a>(&'a self, card: &'a mut Card) -> BoxFuture<'a, ()> {
        match self.amend {
            Some(amend) => amend(&self.ctx, card),
            None => Box::pin(async {}),
        }
    }

    fn route(&self, mesh: &Arc<Mesh>, route: Route) -> Option<BoxFuture<'static, Result<Client, RpcError>>> {
        Some(Box::pin(open_client(mesh.clone(), self.ctx.env.clone(), route)))
    }

    fn show_page(&self, tab: Option<String>, url: String, owner: String) -> BoxFuture<'static, Result<String, RpcError>> {
        let ctx = self.ctx.clone();
        Box::pin(async move {
            match tab {
                Some(tab_id) => ctx.call(BROWSER_NAVIGATE, json!({ "tab_id": tab_id, "url": url })).await.map(|_| tab_id),
                None => ctx.call(BROWSER_OPEN, json!({ "url": url, "background": true, "owner": owner })).await.map(|tab| tab.get("tab_id").and_then(Value::as_str).unwrap_or_default().to_owned()),
            }
        })
    }

    fn close_page(&self, tab: String) -> BoxFuture<'static, ()> {
        let ctx = self.ctx.clone();
        Box::pin(async move {
            let _ = ctx.call(BROWSER_CLOSE, json!({ "tab_id": tab })).await;
        })
    }

    fn window_ticket(&self) -> Result<Value, RpcError> {
        let frame = frame_info(&self.ctx.env).map_err(|e| RpcError::new(codes::UNAVAILABLE, e))?;
        Ok(json!({"token": frame.token}))
    }

    fn serve_window<'a>(&'a self, _node: &'a str, _params: Value, send: &'a mut SendStream, recv: &'a mut RecvStream) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let frame = frame_info(&self.ctx.env)?;
            let stream = TcpStream::connect(("127.0.0.1", frame.port)).await.map_err(|e| format!("cannot reach this computer's frame: {e}"))?;
            let (mut read, mut write) = stream.into_split();
            let up = async {
                let _ = tokio::io::copy(recv, &mut write).await;
                let _ = tokio::io::AsyncWriteExt::shutdown(&mut write).await;
            };
            let down = async {
                let _ = tokio::io::copy(&mut read, send).await;
                let _ = send.finish();
            };
            tokio::join!(up, down);
            Ok(())
        })
    }
}

#[derive(serde::Deserialize)]
struct FrameInfo {
    port: u16,
    #[serde(default)]
    token: String,
}

/// This computer's frame: its port from `run/frame.json`; its token as the frame gave it to this
/// plugin when it keeps the token out of the file ([`PluginEnv::frame_token`]), else from the file.
fn frame_info(env: &PluginEnv) -> Result<FrameInfo, String> {
    let path = env.home.join("run").join("frame.json");
    let text = std::fs::read_to_string(&path).map_err(|error| format!("the frame is not running ({}: {error})", path.display()))?;
    let mut info: FrameInfo = serde_json::from_str(&text).map_err(|error| format!("{} is not valid: {error}", path.display()))?;
    if let Some(token) = &env.frame_token {
        info.token = token.clone();
    }
    if info.token.is_empty() {
        return Err("the frame gave the mesh no token".to_owned());
    }
    Ok(info)
}

/// Connect to this computer's frame as a client serving the route's category from its member.
async fn open_client(mesh: Arc<Mesh>, env: PluginEnv, route: Route) -> Result<Client, RpcError> {
    let Route { category, contract, node, plugin, provides, scope, events, ended } = route;
    let info = frame_info(&env).map_err(|e| RpcError::new(codes::UNAVAILABLE, e))?;
    let url = format!("ws://127.0.0.1:{}/ws?token={}", info.port, info.token);
    let (socket, _) = tokio_tungstenite::connect_async(&url).await.map_err(|e| RpcError::new(codes::UNAVAILABLE, format!("cannot reach the frame's socket: {e}")))?;
    let (mut sink, mut source) = socket.split();
    let hello = Hello {
        plugin_id: format!("mesh-borrow:{}", &node[..node.len().min(10)]),
        version: cortex_protocol::STANDARD_VERSION.to_owned(),
        category: category.clone(),
        contract,
        provides,
        subscribes: Vec::new(),
        // A borrowed category serves this computer's calls, not the plugin's shell commands.
        commands: Vec::new(),
        scope,
        instance: String::new(),
        pid: std::process::id(),
        swap: Default::default(),
    };
    let hello = serde_json::to_string(&Message::Req { id: 1, method: cortex_protocol::contracts::frame::methods::HELLO.to_owned(), params: serde_json::to_value(&hello).unwrap_or(Value::Null) })
        .unwrap_or_default();
    sink.send(WsMessage::Text(hello.into())).await.map_err(|e| RpcError::new(codes::UNAVAILABLE, e.to_string()))?;
    let ack = tokio::time::timeout(HELLO_WAIT, async {
        loop {
            let Some(Ok(WsMessage::Text(text))) = source.next().await else {
                return Err(RpcError::new(codes::UNAVAILABLE, "the frame closed the socket before answering hello"));
            };
            if let Ok(Message::Res { id: 1, ok, result, error }) = serde_json::from_str::<Message>(&text) {
                if !ok {
                    return Err(error.unwrap_or_else(|| RpcError::internal("the frame refused the hello")));
                }
                return Ok(result.and_then(|value| serde_json::from_value::<HelloAck>(value).ok()));
            }
        }
    })
    .await
    .map_err(|_| RpcError::new(codes::UNAVAILABLE, "the frame did not answer the hello in time"))??;
    let ack = ack.ok_or_else(|| RpcError::new(codes::UNAVAILABLE, "the frame's hello answer could not be read"))?;
    if !ack.accepted {
        return Err(RpcError::new(codes::UNAVAILABLE, format!("the frame refused to let a member serve `{category}`: {}", ack.reason)));
    }
    let stop = CancellationToken::new();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
    // The writer: everything the forwarders answer goes out in order.
    {
        let stop = stop.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    next = out_rx.recv() => match next {
                        Some(message) => {
                            let text = serde_json::to_string(&message).unwrap_or_default();
                            if sink.send(WsMessage::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                    _ = stop.cancelled() => {
                        let _ = sink.close().await;
                        break;
                    }
                }
            }
        });
    }
    // The member's events of the category are published as this frame's.
    if events {
        let (mesh, node, stop, out) = (mesh.clone(), node.clone(), stop.clone(), out_tx.clone());
        let prefix = format!("{category}.");
        tokio::spawn(async move {
            let (items_tx, mut items_rx) = mpsc::unbounded_channel::<Value>();
            let forward = tokio::spawn(async move {
                while let Some(item) = items_rx.recv().await {
                    if let (Some(topic), Some(data)) = (item.get("topic").and_then(Value::as_str), item.get("data")) {
                        let _ = out.send(Message::Evt { topic: topic.to_owned(), data: data.clone() });
                    }
                }
            });
            let _ = mesh.call_member(&node, "mesh.events", json!({"prefixes": [prefix]}), Some(items_tx), stop).await;
            forward.abort();
        });
    }
    // The reader: requests the frame routes here are forwarded to the member.
    {
        let stop = stop.clone();
        tokio::spawn(async move {
            let open: Arc<Mutex<HashMap<u64, CancellationToken>>> = Arc::new(Mutex::new(HashMap::new()));
            loop {
                let next = tokio::select! {
                    next = source.next() => next,
                    _ = stop.cancelled() => break,
                };
                let Some(Ok(WsMessage::Text(text))) = next else {
                    if matches!(next, None | Some(Err(_)) | Some(Ok(WsMessage::Close(_)))) {
                        break;
                    }
                    continue;
                };
                let Ok(message) = serde_json::from_str::<Message>(&text) else { continue };
                match message {
                    Message::Req { id, method, mut params } => {
                        if !plugin.is_empty()
                            && let Some(params) = params.as_object_mut()
                        {
                            params.insert(cortex_protocol::contracts::model::PLUGIN_PARAM.to_owned(), Value::String(plugin.clone()));
                        }
                        let cancel = CancellationToken::new();
                        lock(&open).insert(id, cancel.clone());
                        let (mesh, node, out, open) = (mesh.clone(), node.clone(), out_tx.clone(), open.clone());
                        tokio::spawn(async move {
                            let (items_tx, mut items_rx) = mpsc::unbounded_channel::<Value>();
                            let pump = {
                                let out = out.clone();
                                tokio::spawn(async move {
                                    while let Some(data) = items_rx.recv().await {
                                        let _ = out.send(Message::Item { id, data });
                                    }
                                })
                            };
                            let outcome = mesh.call_member(&node, &method, params, Some(items_tx), cancel).await;
                            let _ = pump.await;
                            let message = match outcome {
                                Ok(result) => Message::Res { id, ok: true, result: Some(result), error: None },
                                Err(error) => Message::Res { id, ok: false, result: None, error: Some(error) },
                            };
                            let _ = out.send(message);
                            lock(&open).remove(&id);
                        });
                    }
                    Message::Cancel { id } => {
                        if let Some(cancel) = lock(&open).get(&id) {
                            cancel.cancel();
                        }
                    }
                    _ => {}
                }
            }
            // The calls it still forwards end with it: nothing waits on a member it no longer
            // serves (seen: a session's model call held for hours after its lender went away).
            for cancel in lock(&open).values() {
                cancel.cancel();
            }
            ended();
        });
    }
    Ok(Client { instance: ack.instance, stop })
}

struct MeshPlugin {
    config: Config,
    amend: Option<Amend>,
    extra: Arc<Extra>,
    mesh: OnceLock<Arc<Mesh>>,
}

impl MeshPlugin {
    /// The mesh, made on the first call (the frame's connection gives the home folder) and attached
    /// to its host once.
    fn mesh(&self, ctx: &cortex_protocol::Ctx) -> Arc<Mesh> {
        let mesh = self
            .mesh
            .get_or_init(|| match Mesh::new(self.config.clone(), &ctx.env.home) {
                Ok(mesh) => Arc::new(mesh),
                Err(error) => {
                    // Without its key the mesh cannot be this node: it stops, and the frame starts
                    // it again.
                    tracing::error!(%error, "the mesh identity cannot be read");
                    eprintln!("mesh: {error}");
                    std::process::exit(1)
                }
            })
            .clone();
        if mesh.ctx.get().is_none() {
            mesh.attach(Arc::new(FrameHost { ctx: ctx.clone(), amend: self.amend, extra: self.extra.clone() }));
        }
        mesh
    }
}

impl Plugin for MeshPlugin {
    fn handle(&self, ctx: cortex_protocol::Ctx, call: Call) -> BoxFuture<'static, Result<Value, RpcError>> {
        let mesh = self.mesh(&ctx);
        if let Some(own) = self.extra.call.as_ref().filter(|_| self.extra.methods.contains(&call.method)) {
            return own(ctx, call.method, call.params);
        }
        Box::pin(async move {
            let Call { method, params, items, cancel } = call;
            let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
            let pump = tokio::spawn(async move {
                while let Some(item) = rx.recv().await {
                    items.send(item);
                }
            });
            let outcome = mesh.handle(&method, params, tx, cancel).await;
            let _ = pump.await;
            outcome
        })
    }

    fn probe(&self, ctx: cortex_protocol::Ctx) -> BoxFuture<'static, Result<ProbeReport, RpcError>> {
        let mesh = self.mesh(&ctx);
        Box::pin(async move {
            let started = std::time::Instant::now();
            let node = mesh.me.hex();
            let checks = vec![ProbeCheck { name: "identity".into(), ok: node.len() == 64, detail: format!("node {}", &node[..node.len().min(10)]), ms: started.elapsed().as_millis() as u64 }];
            Ok(ProbeReport::from_checks(checks))
        })
    }

    fn activate(&self, ctx: cortex_protocol::Ctx) -> BoxFuture<'static, Result<(), RpcError>> {
        let mesh = self.mesh(&ctx);
        Box::pin(async move {
            if mesh.endpoint.get().is_none()
                && let Err(error) = mesh.start_net().await
            {
                tracing::warn!(%error, "the mesh endpoint did not start; pairing and members are unavailable until it does");
            }
            Ok(())
        })
    }

    fn event(&self, ctx: cortex_protocol::Ctx, topic: String, data: Value) -> BoxFuture<'static, ()> {
        let mesh = self.mesh(&ctx);
        Box::pin(async move { mesh.heard(&topic, &data).await })
    }

    fn shutdown(&self, ctx: cortex_protocol::Ctx) -> BoxFuture<'static, ()> {
        let mesh = self.mesh(&ctx);
        Box::pin(async move { mesh.stop().await })
    }
}

/// The app's mesh plugin: serve `mesh@1` to the frame until it closes. `plugin` is the plugin's id
/// in its hello (its version is [`Config::version`]); `amend` adds what only the app knows to this
/// computer's card. Exits the process with an error when the plugin cannot start.
pub fn main(config: Config, plugin: &str, amend: Option<Amend>) {
    main_with(config, plugin, amend, Extra::default());
}

/// [`main`], with what the app serves in its mesh plugin itself: its own methods, the mesh's events
/// it acts on, and the methods its members call here ([`Extra`]).
pub fn main_with(config: Config, plugin: &str, amend: Option<Amend>, extra: Extra) {
    let version = config.version.clone();
    cortex_stats_kit::start("CORTEX_LOG", "info", plugin, &version);
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{plugin}: cannot start the async runtime: {error}");
            std::process::exit(1);
        }
    };
    let hello = hello(&config, plugin, &extra);
    let plugin_state = Arc::new(MeshPlugin { config, amend, extra: Arc::new(extra), mesh: OnceLock::new() });
    if let Err(error) = runtime.block_on(run_plugin(hello, plugin_state)) {
        eprintln!("{plugin}: {error}");
        std::process::exit(1);
    }
}

/// [`main_with`] as a task of a process that runs several plugins: it serves on `stream`, a
/// connection to the frame its caller made, as `env` says (the frame's token too,
/// [`PluginEnv::frame_token`]), and reads nothing from the process's environment; it starts no
/// runtime and no statistics of its own. Give the mesh its secret store first where the system has
/// none ([`crate::identity::use_store`]). Returns when the frame closes
/// or shuts the plugin down, with the mesh stopped (the process goes on without it), or with the
/// error that kept it from starting (the mesh identity cannot be read, the frame refused its hello).
pub async fn serve_with<S>(config: Config, plugin: &str, amend: Option<Amend>, extra: Extra, env: PluginEnv, stream: S) -> Result<(), RpcError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
{
    let hello = hello(&config, plugin, &extra);
    let mesh = Arc::new(Mesh::new(config.clone(), &env.home).map_err(|error| RpcError::new(codes::UNAVAILABLE, format!("the mesh identity cannot be read: {error}")))?);
    let plugin_state = Arc::new(MeshPlugin { config, amend, extra: Arc::new(extra), mesh: OnceLock::from(mesh.clone()) });
    let served = run_plugin_with(hello, plugin_state, env, stream).await;
    mesh.stop().await;
    served
}

/// The mesh plugin's hello: `mesh@1`'s methods and the app's own, and what the mesh hears.
fn hello(config: &Config, plugin: &str, extra: &Extra) -> Hello {
    let mut hello = Hello::new(plugin, &config.version, cortex_protocol::contracts::mesh::CATEGORY, cortex_protocol::contracts::mesh::CONTRACT);
    hello.provides = PROVIDES.iter().map(|m| (*m).to_owned()).chain(extra.methods.iter().cloned()).collect();
    hello.subscribes = SUBSCRIBES.iter().map(|t| (*t).to_owned()).collect();
    hello
}
