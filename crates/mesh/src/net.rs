//! The connections between members and what flows over them.
//!
//! One QUIC connection per member this computer is connected to ([`crate::neighbours`] says which;
//! iroh: dialed by key, direct on the LAN, hole-punched, passed on by a neighbour
//! ([`crate::passing`]) or relayed elsewhere, TLS 1.3 end to end). A connection from a key the membership log does not hold is
//! closed at once. On `cortex/frame/2` every request is its own bidirectional stream carrying the
//! frame's own envelopes ([`cortex_protocol::envelope::Message`]): the requester writes one `Req`, the
//! serving side answers with `Item`s and one `Res`, and a `Cancel` or a closed stream cancels the
//! forwarded call. What a member may ask is fixed ([`Mesh::lendable`]: the model, what the app declared it
//! lends, and the services the plugins declare); the serving side forwards such a call to its app
//! ([`crate::Host::call_stream`]) and nothing else. Datagrams on these connections are packets
//! passed on.
//!
//! Mesh-level requests on the same streams: `mesh.log.heads`, `mesh.log.pull`, `mesh.log.put`,
//! `mesh.log.changed` (the membership log, [`crate::log_exchange`]), `mesh.near` (to be neighbours,
//! [`crate::neighbours`]), `mesh.news`, `mesh.news.compare`, `mesh.news.get` ([`crate::news`]),
//! `mesh.card` and `mesh.card.push` (a member's card), `mesh.provides {category}` (the methods a category's plugin serves here),
//! `mesh.events {prefixes}` (a stream of the frame's events with those prefixes, as items),
//! `mesh.window.ticket` (this frame's token), `mesh.window` (the rest of the stream is one
//! connection of the member's window to this frame: [`crate::projects`]), `mesh.model.claim |
//! release` (one use of this computer's model for a member's run, when the model has the run's
//! tag: [`crate::claims`]).
//!
//! `cortex/pair/3` runs the pairing exchange while a code is shown ([`crate::pairing`]).
//!
//! `cortex/preview/1` carries a member's look at a running app of this computer, one stream per
//! TCP connection ([`crate::forward`]); the share gateway dials nothing here, it reaches back on
//! the connection this computer opened to it (`cortex/gateway/1`, [`crate::gateway`]).
//!
//! Sharing on the mesh adds on `cortex/frame/2`: `mesh.preview.shared` (the running
//! apps shared with the asking member), `mesh.presence.relay` (a member's pointer on a scope this
//! computer holds), `mesh.file.put` (a file as a stream, [`crate::files`]), `mesh.image.have` and
//! `mesh.image.load` (a container image as a stream, [`crate::images`]); `mesh.events` also
//! serves members on other computers that follow what is shared with them ([`crate::shares`]).
//!
//! `cortex/live/2` is a member's live connection: a connection of its own, admitted like the
//! frame's (members only), whose streams and datagrams belong to the app ([`crate::live`]), for
//! media that must not wait behind requests or behind each other. An app that carries none closes
//! it. It is dialed only when the app asks ([`Mesh::dial_live`]), never kept by the mesh.
//!
//! An app on a version before 3 dials `cortex/frame/1`: it is told that it must be updated
//! ([`EarlierHandler`]).

use crate::members::Entry;
use crate::neighbours::{InUse, Uses};
use crate::pairing;
use crate::service::{Mesh, lock};
use cortex_protocol::codec::{read_message, write_message};
use cortex_protocol::contracts::mesh::{Card, alpns, answers, topics};
use cortex_protocol::contracts::now_ms;
use cortex_protocol::{Message, RpcError, codes};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub const FRAME_ALPN: &[u8] = b"cortex/frame/2";

/// The frame connection of the versions before 3.
const EARLIER_ALPN: &[u8] = b"cortex/frame/1";

/// A member's live connection ([`LiveHandler`], [`Mesh::dial_live`]).
pub const LIVE_ALPN: &[u8] = b"cortex/live/2";

/// How long a dial may take before the member counts as unreachable for now.
const DIAL_TIMEOUT: Duration = Duration::from_secs(12);
/// How often this computer's card is looked at for members that have not got it as it is now
/// ([`Mesh::push_card`]): a change of its models' load reaches them within this long.
const CARD_STEP: Duration = Duration::from_secs(3);

/// How long the inviter gives one pairing exchange, from the connection to the answer. An
/// exchange that reaches it counts as a failed attempt.
const PAIR_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a member has to take a new stream (a request): milliseconds on a live connection.
const OPEN_STREAM: Duration = Duration::from_secs(5);
/// How long a member has to take this computer's card. A member that took the stream and never
/// answered held every push after it: the card round stopped for every other member.
const PUSH_ANSWER: Duration = Duration::from_secs(10);
/// How long a connection may go without a datagram from its member before [`Mesh::wake`] takes it
/// for gone: iroh sends a heartbeat on every path every 5 s, so two missed ones mean the path
/// died while this computer slept or was held back.
const SILENT: Duration = Duration::from_secs(10);
/// How often the connections are looked at, neighbours looked for and the rest of the round run.
const ROUND: Duration = Duration::from_secs(15);
/// How far the wall clock may run ahead of the monotonic one over one round before the round
/// counts as a wake: the monotonic clock stands still while the computer sleeps.
const CLOCK_GAP: Duration = Duration::from_secs(30);
/// Streams a member may hold open at once on one connection, each way (a forwarded app's module
/// requests; a forwarder's video, one stream per sender).
const MAX_STREAMS: u32 = 1024;

/// What was last heard on one member's connection: which connection, how many datagrams had
/// arrived on it, and when that count was first seen (wall clock, ms).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Heard {
    connection: usize,
    datagrams: u64,
    at_ms: u64,
}

// --- accepting ---------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FrameHandler(pub Arc<Mesh>);

impl ProtocolHandler for FrameHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let node = connection.remote_id().to_string();
        if !self.0.is_member(&node) {
            // An app on this machine that just started: its file may be new.
            self.0.refresh_local();
        }
        if !self.0.is_member(&node) {
            tracing::info!(node = %&node[..node.len().min(10)], "a connection from a key that is not a member; closed");
            connection.close(1u32.into(), b"not a member");
            return Ok(());
        }
        self.0.reached_by(&node, &connection);
        let uses = self.0.connected(&node, connection.clone(), false);
        if self.0.local_only(&node) {
            // The dialer sends its card; this side's goes back at once (neighbours give each other
            // theirs when they agree).
            let mesh = self.0.clone();
            let node = node.clone();
            tokio::spawn(async move { mesh.push_card_to(&node).await });
        }
        serve_connection(self.0.clone(), node.clone(), connection.clone(), uses).await;
        self.0.disconnected(&node, &connection);
        Ok(())
    }
}

/// Serve a member's requests on a connection, dialed or accepted, until it closes: each stream it
/// opens is one request, each datagram a packet to pass on or one passed on to this computer.
async fn serve_connection(mesh: Arc<Mesh>, node: String, connection: Connection, uses: Arc<Uses>) {
    let packets = async {
        let from = connection.remote_id();
        while let Ok(datagram) = connection.read_datagram().await {
            mesh.passing.received(&from, datagram);
        }
    };
    let requests = async {
        while let Ok((send, recv)) = connection.accept_bi().await {
            let mesh = mesh.clone();
            let node = node.clone();
            let used = InUse::of(&uses);
            tokio::spawn(async move {
                if let Err(error) = serve_stream(mesh, node, send, recv).await {
                    tracing::debug!(%error, "a member's request ended with an error");
                }
                drop(used);
            });
        }
    };
    tokio::join!(packets, requests);
}

/// An app on a version before 3: the two cannot talk, and it is told so.
#[derive(Debug, Clone)]
struct EarlierHandler;

impl ProtocolHandler for EarlierHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        tracing::info!(node = %connection.remote_id().fmt_short(), "a member's app is on an earlier version of the mesh; it must be updated");
        connection.close(7u32.into(), b"this app must be updated to reach the network");
        Ok(())
    }
}

/// A member's live connection: admitted as the frame's are, then the app's ([`crate::live`]).
#[derive(Debug, Clone)]
pub struct LiveHandler(pub Arc<Mesh>);

impl ProtocolHandler for LiveHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let node = connection.remote_id().to_string();
        if !self.0.is_member(&node) {
            self.0.refresh_local();
        }
        if !self.0.is_member(&node) {
            tracing::info!(node = %&node[..node.len().min(10)], "a live connection from a key that is not a member; closed");
            connection.close(1u32.into(), b"not a member");
            return Ok(());
        }
        match self.0.ctx.get() {
            Some(ctx) => ctx.serve_live(node, connection).await,
            None => connection.close(3u32.into(), b"not started"),
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PairHandler(pub Arc<Mesh>);

/// One attempt of the invitation, claimed by a pairing connection (`Mesh::claim_pairing`). Dropped
/// while still open it counts as failed, however the connection ended: a wrong code, an error,
/// the deadline, a joiner that went away. A dropped guess is a guess.
struct PairAttempt {
    mesh: Arc<Mesh>,
    code: String,
    open: bool,
}

impl Drop for PairAttempt {
    fn drop(&mut self) {
        if self.open {
            self.mesh.pairing_attempt_failed(&self.code);
        }
    }
}

impl ProtocolHandler for PairHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // The attempt is claimed before anything is exchanged, so connections opened at once
        // cannot each try the code, and the whole exchange has one deadline.
        let Some(code) = self.0.claim_pairing() else {
            connection.close(2u32.into(), b"not pairing");
            return Ok(());
        };
        let mut attempt = PairAttempt { mesh: self.0.clone(), code: code.clone(), open: true };
        let deadline = tokio::time::Instant::now() + PAIR_TIMEOUT;
        let Ok(Ok((send, recv))) = tokio::time::timeout_at(deadline, connection.accept_bi()).await else { return Ok(()) };
        let mut stream = tokio::io::join(recv, send);
        let mesh = self.0.clone();
        let (me, joiner) = (mesh.me.hex(), connection.remote_id().to_string());
        // The window closes in `pairing_admit`, before the log is touched: a second exchange on
        // the same code that ends later is refused there.
        let exchange = pairing::invite(&mut stream, &code, &me, &joiner, |record| mesh.pairing_admit(&code, record));
        let outcome = tokio::time::timeout_at(deadline, exchange).await.unwrap_or_else(|_| Err("the pairing exchange took too long".to_owned()));
        match outcome {
            Ok(record) => {
                attempt.open = false;
                tracing::info!(name = %record.name, "a computer joined the cortex");
                // The members hear of the joiner, or they would refuse its connection.
                let mesh = self.0.clone();
                tokio::spawn(async move { mesh.spread_log(None).await });
            }
            Err(reason) => {
                tracing::info!(%reason, "a pairing attempt failed");
            }
        }
        // Still open here: the attempt failed, and is counted.
        drop(attempt);
        let _ = tokio::time::timeout(Duration::from_secs(2), connection.closed()).await;
        Ok(())
    }
}

/// A member's request on one stream: answer mesh-level ones here, forward the allowed rest to the
/// frame, piping items and the result back; a `Cancel` or a closed stream cancels the call.
async fn serve_stream(mesh: Arc<Mesh>, node: String, mut send: SendStream, mut recv: RecvStream) -> Result<(), String> {
    let first = read_message(&mut recv).await.map_err(|e| e.to_string())?;
    let Some(Message::Req { id, method, params }) = first else {
        return Err("the stream did not start with a request".to_owned());
    };
    let answer = |outcome: Result<Value, RpcError>| match outcome {
        Ok(result) => Message::Res { id, ok: true, result: Some(result), error: None },
        Err(error) => Message::Res { id, ok: false, result: None, error: Some(error) },
    };
    if !crate::log_exchange::before_all(&method) && !mesh.is_local(&node) {
        // Who was taken out while this computer was away is known first.
        mesh.log_compared().await;
        if !mesh.is_member(&node) {
            return Err("the member was removed".to_owned());
        }
    }
    match method.as_str() {
        "mesh.card.push" => {
            // A card that cannot be read is refused, never taken in silence: the sender then sends
            // it again instead of believing it arrived, while this computer, without it, refused
            // that member's calls of every service for peers.
            let outcome = match serde_json::from_value::<Card>(params) {
                Ok(card) => {
                    mesh.card_received(&node, card);
                    mesh.listen_services(&node);
                    Ok(json!({}))
                }
                Err(error) => Err(RpcError::invalid_params(format!("the card could not be read: {error}"))),
            };
            let message = answer(outcome);
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.log.heads" | "mesh.near" | "mesh.news" | "mesh.news.compare" | "mesh.news.get" | "mesh.log.put" | "mesh.log.changed" if mesh.local_only(&node) => {
            // An app on this computer that is in another network is told nothing of this one.
            let message = answer(Err(RpcError::new(codes::CONTRACT_VIOLATION, "this app is in another network")));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.log.heads" => {
            let message = answer(Ok(mesh.log_heads(&params)));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.log.pull" => {
            let have: Vec<String> = serde_json::from_value(params.get("have").cloned().unwrap_or(Value::Null)).unwrap_or_default();
            let (entries, mine) = if mesh.local_only(&node) {
                Default::default()
            } else {
                let log = lock(&mesh.log);
                (log.missing(&have), log.have())
            };
            for part in entries.chunks(crate::log_exchange::PART) {
                write_message(&mut send, &Message::Item { id, data: json!({ "entries": part }) }).await.map_err(|e| e.to_string())?;
            }
            write_message(&mut send, &answer(Ok(json!({ "have": mine })))).await.map_err(|e| e.to_string())?;
        }
        "mesh.log.put" => {
            let network = params.get("network").and_then(Value::as_str).unwrap_or_default().to_owned();
            let outcome = serde_json::from_value::<Vec<Entry>>(params.get("entries").cloned().unwrap_or(Value::Null))
                .map(|entries| json!({ "lacking": mesh.log_received(&node, &network, entries) }))
                .map_err(|error| crate::log_exchange::unreadable(&error));
            write_message(&mut send, &answer(outcome)).await.map_err(|e| e.to_string())?;
            // What was new here goes on, so it reaches every member, not only those its author is
            // connected to.
            mesh.spread_log(Some(&node)).await;
        }
        "mesh.log.changed" => {
            write_message(&mut send, &answer(Ok(json!({})))).await.map_err(|e| e.to_string())?;
            mesh.compare_log(&node).await;
        }
        "mesh.near" => {
            let message = answer(Ok(mesh.near_asked(&node)));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.news" => {
            let outcome = serde_json::from_value(params.get("items").cloned().unwrap_or(Value::Null)).map_err(|error| crate::log_exchange::unreadable(&error)).map(|items| {
                mesh.news_received(&node, items);
                json!({})
            });
            write_message(&mut send, &answer(outcome)).await.map_err(|e| e.to_string())?;
        }
        "mesh.news.compare" => {
            let message = answer(Ok(mesh.news_compared(&params)));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.news.get" => {
            let message = answer(Ok(mesh.news_asked(&params)));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.provides" => {
            let category = params.get("category").and_then(Value::as_str).unwrap_or("").to_owned();
            let provides = mesh.provides(&category).await;
            let message = answer(Ok(json!({"category": category, "provides": provides})));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.model.claim" => {
            // A member's run asks for this computer's model for one call; with `wait` the answer
            // comes when it is that run's turn. A `Cancel` or a closed stream withdraws it.
            let session = params.get("session_id").and_then(Value::as_str).unwrap_or("").to_owned();
            let since = params.get("since_ms").and_then(Value::as_u64).unwrap_or_else(now_ms);
            let wait = params.get("wait").and_then(Value::as_bool).unwrap_or(false);
            let tokens = params.get("tokens").and_then(Value::as_u64).unwrap_or(0) as u32;
            // A person waits for it there; a member from before this says nothing: background work.
            let foreground = params.get("foreground").and_then(Value::as_bool).unwrap_or(false);
            let tag = params.get("tag").and_then(Value::as_str).filter(|tag| !tag.is_empty()).unwrap_or(&mesh.config.default_tag).to_owned();
            // The model the claim is for (its card's `plugin`); none named: the first for the tag.
            let named = params.get("plugin").and_then(Value::as_str).unwrap_or("").to_owned();
            let served = if mesh.lends() { mesh.local_serves(&named, &tag).await } else { None };
            let Some(plugin) = served else {
                let message = answer(Ok(json!({"granted": false, "reason": answers::NOT_SERVED})));
                write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
                return Ok(());
            };
            mesh.start_granting();
            let withdrawn = CancellationToken::new();
            let watcher = {
                let withdrawn = withdrawn.clone();
                tokio::spawn(async move {
                    loop {
                        match read_message(&mut recv).await {
                            Ok(Some(Message::Cancel { .. })) | Ok(None) | Err(_) => {
                                withdrawn.cancel();
                                break;
                            }
                            Ok(Some(_)) => {}
                        }
                    }
                })
            };
            let lent = mesh.lend(&node, &session, &plugin, since, foreground, tokens, wait, withdrawn.clone()).await;
            watcher.abort();
            let message = answer(Ok(json!({"granted": lent.is_ok(), "reason": lent.err().unwrap_or(answers::GRANTED)})));
            if write_message(&mut send, &message).await.is_err() && lent.is_ok() {
                mesh.give_back(&node, &session);
            }
        }
        "mesh.model.release" => {
            let session = params.get("session_id").and_then(Value::as_str).unwrap_or("");
            mesh.give_back(&node, session);
            let message = answer(Ok(json!({})));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.window.ticket" => {
            let outcome = match mesh.ctx() {
                Ok(ctx) if mesh.may_work(&node) => ctx.window_ticket(),
                Ok(_) => Err(RpcError::new(codes::CONTRACT_VIOLATION, "this computer does not let you work on it")),
                Err(error) => Err(error),
            };
            let message = answer(outcome);
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        crate::projects::WINDOW => {
            // The rest of the stream is a connection of the member's window to this frame, for a
            // member that may work here only.
            if !mesh.may_work(&node) {
                return Err("a member that may not work here asked for a window".to_owned());
            }
            let ctx = mesh.ctx().map_err(|error| error.message)?;
            ctx.serve_window(&node, params, &mut send, &mut recv).await?;
        }
        "mesh.shares" => {
            // What this computer shares, in full (descriptions and schemas): a member reads it to
            // offer the services to its own apps and model.
            let shares = mesh.local_shares().await;
            let message = answer(Ok(json!({"shares": shares})));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.preview.shared" => {
            let previews = mesh.previews_shared_with(&node).await;
            let message = answer(Ok(json!({"previews": previews})));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.presence.relay" => {
            let message = answer(mesh.presence_relayed(&node, &params).map(|()| json!({})));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.file.put" => {
            // A file for a lent job or for the person here: taken while this computer lends, and
            // from a member of this network that may work here at any time.
            if !mesh.lends() && (mesh.local_only(&node) || !mesh.may_work(&node)) {
                let message = answer(Err(RpcError::new(codes::CONTRACT_VIOLATION, "this computer takes no files from you now")));
                write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
            } else {
                crate::files::receive(&mesh, &node, &params, &mut send, &mut recv).await?;
            }
        }
        "mesh.image.have" | "mesh.image.load" => {
            // A container image for this computer to run: from a member that may work here.
            if !mesh.may_work(&node) {
                let message = answer(Err(RpcError::new(codes::CONTRACT_VIOLATION, "this computer does not let you work on it")));
                write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
            } else if method == "mesh.image.have" {
                let message = answer(Ok(crate::images::have(&params).await));
                write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
            } else {
                crate::images::load(&mesh.home, &params, &mut send, &mut recv).await?;
            }
        }
        "mesh.card" => {
            let card = mesh.card_for(&node).await;
            let message = answer(serde_json::to_value(card).map_err(|e| RpcError::internal(e.to_string())));
            write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
        }
        "mesh.events" => {
            let prefixes: Vec<String> = serde_json::from_value(params.get("prefixes").cloned().unwrap_or(Value::Null)).unwrap_or_default();
            // The model's events for any member; an app on this machine also gets the events of a
            // service this computer shares, only those naming it; a member on
            // another computer follows the services shared with it and presence
            // (`crate::shares`), only what it may see.
            let local = mesh.is_local(&node);
            let services: Vec<String> = if local { mesh.local_shares().await.into_iter().map(|share| format!("{}.", share.service)).collect() } else { mesh.followable(&node).await };
            let prefixes: Vec<String> = prefixes
                .into_iter()
                .map(|prefix| prefix.trim_end_matches('.').to_owned() + ".")
                .filter(|prefix| cortex_protocol::contracts::category_of(prefix) == cortex_protocol::contracts::model::CATEGORY || services.iter().any(|service| prefix.starts_with(service.as_str())))
                .collect();
            let presence = format!("{}.", topics::PRESENCE);
            let wanted: Vec<String> = prefixes.iter().filter(|prefix| **prefix != presence && services.iter().any(|service| prefix.starts_with(service.as_str()))).cloned().collect();
            if !wanted.is_empty()
                && let Some(ctx) = mesh.ctx.get()
            {
                let _ = ctx.call(cortex_protocol::contracts::frame::methods::SUBSCRIBE, json!({"topics": wanted})).await;
            }
            let (tx, mut rx) = mpsc::unbounded_channel::<(String, Value)>();
            mesh.subscribe_events(&node, prefixes, !local, tx);
            loop {
                tokio::select! {
                    next = rx.recv() => match next {
                        Some((topic, data)) => {
                            if write_message(&mut send, &Message::Item { id, data: json!({"topic": topic, "data": data}) }).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                    closed = read_message(&mut recv) => {
                        // A `Cancel` or the end of the stream ends the subscription.
                        if !matches!(closed, Ok(Some(_))) || matches!(closed, Ok(Some(Message::Cancel { .. }))) {
                            break;
                        }
                    }
                }
            }
            drop(rx);
        }
        _ => {
            // A server node serves its members what its own window would do (`serve_members`).
            let lent = mesh.lendable(&method);
            let own = !lent && mesh.serves_member(&node, &method);
            let shared = !lent && !own;
            let params = if own {
                let mut params = if params.is_object() { params } else { json!({}) };
                let name = mesh.member(&node).map(|member| member.name).unwrap_or_default();
                params["caller"] = json!({ "app": "", "node": node, "name": name, "local": false });
                params
            } else if shared {
                match mesh.accept_call(&node, &method, params).await {
                    Ok(params) => params,
                    Err(error) => {
                        let message = answer(Err(error));
                        write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
                        return Ok(());
                    }
                }
            } else if mesh.lends() {
                // A lent call that names files on this computer names only the app's keys and files
                // a member sent (`crate::files`).
                if !mesh.lent_paths_ok(&method, &params) {
                    let message = answer(Err(RpcError::invalid_params("a lent call names files by the app's keys or as files sent with mesh.file.send")));
                    write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
                    return Ok(());
                }
                params
            } else {
                let message = answer(Err(RpcError::new(codes::CONTRACT_VIOLATION, format!("`{method}` is not lent to this member"))));
                write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
                return Ok(());
            };
            let ctx = mesh.ctx().map_err(|e| e.message)?;
            let mut call = match ctx.call_stream(&method, params, true) {
                Ok(call) => call,
                Err(error) => {
                    let message = answer(Err(error));
                    write_message(&mut send, &message).await.map_err(|e| e.to_string())?;
                    return Ok(());
                }
            };
            let cancelled = CancellationToken::new();
            let watcher = {
                let cancelled = cancelled.clone();
                tokio::spawn(async move {
                    loop {
                        match read_message(&mut recv).await {
                            Ok(Some(Message::Cancel { .. })) | Ok(None) | Err(_) => {
                                cancelled.cancel();
                                break;
                            }
                            Ok(Some(_)) => {}
                        }
                    }
                })
            };
            loop {
                tokio::select! {
                    item = call.next() => match item {
                        Some(data) => {
                            if write_message(&mut send, &Message::Item { id, data }).await.is_err() {
                                call.cancel();
                                break;
                            }
                        }
                        None => {
                            let outcome = call.finish().await;
                            let message = answer(outcome);
                            let _ = write_message(&mut send, &message).await;
                            break;
                        }
                    },
                    _ = cancelled.cancelled() => {
                        call.cancel();
                        let message = answer(Err(RpcError::new(codes::CANCELLED, "cancelled by the member")));
                        let _ = write_message(&mut send, &message).await;
                        break;
                    }
                }
            }
            watcher.abort();
        }
    }
    let _ = send.finish();
    Ok(())
}

// --- dialing and calling -------------------------------------------------------------------------

impl Mesh {
    /// The relays this node uses: the person's (`relays` in the options), or the app's declared
    /// ones ([`crate::Config::relays`]) when none is set or none of them can be read. n0's public
    /// relays are never among them.
    pub fn relays_in_use(&self) -> Vec<iroh::RelayUrl> {
        let parse = |urls: &[String]| -> Vec<iroh::RelayUrl> {
            urls.iter()
                .filter_map(|url| match url.parse::<iroh::RelayUrl>() {
                    Ok(parsed) => Some(parsed),
                    Err(error) => {
                        tracing::warn!(url, %error, "a relay URL could not be read");
                        None
                    }
                })
                .collect()
        };
        let relays = parse(&lock(&self.options).relays);
        if relays.is_empty() { parse(&self.config.relays) } else { relays }
    }

    /// A member's address as this computer may dial it: through the relays it was bound with only
    /// ([`own_relays_only`]).
    pub(crate) fn reachable(&self, addr: EndpointAddr) -> EndpointAddr {
        own_relays_only(addr, self.own_relays.get().map(Vec::as_slice).unwrap_or_default())
    }

    /// Bind the endpoint, start the accept loop and the local-network lookup.
    pub async fn start_net(self: &Arc<Self>) -> Result<(), String> {
        let _ = self.itself.set(Arc::downgrade(self));
        let secret = self.me.secret.clone();
        // A forwarded development build opens hundreds of module requests at once, each its own
        // stream, and a call forwarder sends each sender's video in a call of hundreds on its own
        // one-way stream: both limits are raised from QUIC's 100.
        let most = iroh::endpoint::VarInt::from_u32(MAX_STREAMS);
        let transport = iroh::endpoint::QuicTransportConfig::builder().max_concurrent_bidi_streams(most).max_concurrent_uni_streams(most).build();
        // Relays: the person's (`relays`), or the app's declared ones when none is set; never n0's
        // public relays. A relay sees only encrypted traffic. `Minimal`, not iroh's `N0` preset:
        // that one also publishes this computer's address to n0's public directory and looks
        // members up there, and a member that still names n0's relay as its home would pull this
        // computer onto that relay. Members are found by their contacts (`crate::news`),
        // on the LAN by mDNS, and through the relays here.
        let own = self.relays_in_use();
        let endpoint = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(vec![FRAME_ALPN.to_vec(), EARLIER_ALPN.to_vec(), pairing::ALPN.to_vec(), LIVE_ALPN.to_vec(), alpns::PREVIEW.to_vec()])
            .transport_config(transport)
            .relay_mode(iroh::RelayMode::custom(own.clone()))
            .add_custom_transport(Arc::new(crate::passing::PassedOn(self.passing.clone())))
            .path_selector(Arc::new(crate::passing::Nearest))
            .bind()
            .await
            .map_err(|e| format!("cannot bind the mesh endpoint: {e}"))?;
        let _ = self.own_relays.set(own.clone());
        match iroh_mdns_address_lookup::MdnsAddressLookup::builder().build(endpoint.id()) {
            Ok(mdns) => {
                if let Ok(services) = endpoint.address_lookup() {
                    services.add(OwnRelaysLookup { inner: mdns.clone(), own });
                }
                let _ = self.mdns.set(mdns);
            }
            Err(error) => tracing::warn!(%error, "local-network lookup is not available; members are found by their addresses"),
        }
        let router = Router::builder(endpoint.clone())
            .accept(FRAME_ALPN, FrameHandler(self.clone()))
            .accept(EARLIER_ALPN, EarlierHandler)
            .accept(pairing::ALPN, PairHandler(self.clone()))
            .accept(LIVE_ALPN, LiveHandler(self.clone()))
            .accept(alpns::PREVIEW, crate::forward::PreviewHandler(self.clone()))
            .spawn();
        let _ = self.endpoint.set(endpoint);
        let _ = self.router.set(router);
        let mesh = self.clone();
        tokio::spawn(async move {
            mesh.refresh_local();
            mesh.start_over();
            loop {
                let (steady, wall) = (std::time::Instant::now(), now_ms());
                tokio::time::sleep(ROUND).await;
                // A computer that slept wakes here with its connections dead but still held.
                let ran = u128::from(now_ms().saturating_sub(wall));
                if ran.saturating_sub(steady.elapsed().as_millis()) > CLOCK_GAP.as_millis() {
                    tracing::info!("this computer slept; it looks for its neighbours again");
                    mesh.wake().await;
                } else {
                    mesh.silent_connections();
                }
                mesh.load_changed();
                mesh.refresh_local();
                mesh.sweep_news();
                mesh.look_at_servers();
                mesh.let_go();
                mesh.refresh_ways();
                mesh.announce(false);
                mesh.look_for_neighbours();
                mesh.sample_memory();
                mesh.store_memory();
                mesh.sync_machine().await;
                mesh.hand_over().await;
                mesh.keep_gateway().await;
                mesh.auto_join().await;
            }
        });
        tokio::spawn(self.clone().pass_news_on());
        tokio::spawn(self.clone().look_around());
        tokio::spawn(self.clone().watch_address());
        let mesh = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CARD_STEP).await;
                mesh.push_card().await;
                if mesh.contacts_changed.swap(false, Ordering::SeqCst) {
                    mesh.models_changed();
                    mesh.notify("peers");
                }
            }
        });
        Ok(())
    }

    /// The members heard on the local network, as they come and go.
    async fn look_around(self: Arc<Self>) {
        use futures_util::StreamExt;
        use iroh_mdns_address_lookup::DiscoveryEvent;
        let Some(mdns) = self.mdns.get() else { return };
        let mut events = mdns.subscribe().await;
        while let Some(event) = events.next().await {
            match event {
                DiscoveryEvent::Discovered { endpoint_info, .. } => self.around(endpoint_info.endpoint_id.to_string(), true),
                DiscoveryEvent::Expired { endpoint_id } => self.around(endpoint_id.to_string(), false),
                _ => {}
            }
        }
    }

    /// Say this computer's contact again as soon as its address changed.
    async fn watch_address(self: Arc<Self>) {
        use n0_watcher::Watcher;
        let Some(endpoint) = self.endpoint.get() else { return };
        let mut address = endpoint.watch_addr();
        while address.updated().await.is_ok() {
            self.announce(false);
        }
    }

    pub fn endpoint(&self) -> Option<&Endpoint> {
        self.endpoint.get()
    }

    /// This node's address, for the others to dial without a lookup.
    pub fn my_addr(&self) -> Option<EndpointAddr> {
        self.endpoint.get().map(Endpoint::addr)
    }

    /// Be in touch again at once, after this computer woke, its screen was unlocked or its
    /// network changed: the endpoint looks at its network again, a connection nothing was heard on
    /// for [`SILENT`] is closed (it would keep its member from being dialed), this computer's
    /// contact is said again, neighbours are looked for ([`Mesh::start_over`]), and the card goes to
    /// the ones there are. The app calls it when it
    /// learns of a wake; the mesh's own round calls it when its clocks show the computer slept.
    pub async fn wake(self: &Arc<Self>) {
        if let Some(endpoint) = self.endpoint.get() {
            endpoint.network_change().await;
        }
        for (node, connection) in self.silent_connections() {
            connection.close(0u32.into(), b"silent");
            self.disconnected(&node, &connection);
        }
        self.look_again();
        let standing: Vec<String> = self.neighbours();
        for node in standing {
            let mesh = self.clone();
            tokio::spawn(async move { mesh.compare_log(&node).await });
        }
        self.start_over();
        self.push_card().await;
    }

    /// Takes in what was heard on every connection since the last look, and returns the ones
    /// nothing arrived on for [`SILENT`]. Looked at each round, so a wake measures from the last
    /// round, on the wall clock, which goes on while the computer sleeps.
    pub(crate) fn silent_connections(&self) -> Vec<(String, Connection)> {
        let connections = self.connections();
        let now = now_ms();
        let mut heard = lock(&self.heard);
        heard.retain(|node, _| connections.contains_key(node));
        let mut silent = Vec::new();
        for (node, connection) in connections {
            let datagrams = connection.stats().udp_rx.datagrams;
            let id = connection.stable_id();
            match heard.get_mut(&node) {
                Some(last) if last.connection == id && last.datagrams == datagrams => {
                    if now.saturating_sub(last.at_ms) > SILENT.as_millis() as u64 {
                        silent.push((node, connection));
                    }
                }
                _ => {
                    heard.insert(node, Heard { connection: id, datagrams, at_ms: now });
                }
            }
        }
        silent
    }

    /// Dial one member, once ([`Mesh::connect`] is the way to it); its requests are then served on
    /// the connection in the background. False when it is not reachable now.
    pub(crate) async fn dial(self: &Arc<Self>, node: &str) -> bool {
        let (Some(endpoint), Some(addr)) = (self.endpoint.get(), self.address_of(node).await) else { return false };
        match tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(addr, FRAME_ALPN)).await {
            Ok(Ok(connection)) => {
                let uses = self.connected(node, connection.clone(), true);
                // The member's requests come over this connection too.
                self.clone().serve_dialed(node.to_owned(), connection, uses);
                true
            }
            Ok(Err(error)) => {
                tracing::debug!(node = %&node[..node.len().min(10)], %error, "member not reachable");
                false
            }
            Err(_) => {
                tracing::debug!(node = %&node[..node.len().min(10)], "member not reachable (timeout)");
                false
            }
        }
    }

    /// Serve a member's requests on a connection dialed here, in the background, until it closes. A
    /// request may dial in turn, so this is where the types of the two end.
    fn serve_dialed(self: Arc<Self>, node: String, connection: Connection, uses: Arc<Uses>) {
        let serving: futures_util::future::BoxFuture<'static, ()> = Box::pin(async move {
            serve_connection(self.clone(), node.clone(), connection.clone(), uses).await;
            self.disconnected(&node, &connection);
        });
        tokio::spawn(serving);
    }

    /// A live connection to a member, for the app's own streams and datagrams ([`crate::live`]).
    /// The mesh keeps no record of it: the app holds it and closes it.
    pub async fn dial_live(&self, node: &str) -> Result<Connection, RpcError> {
        self.dial_alpn(node, LIVE_ALPN).await
    }

    /// A connection of its own to a member for one connection kind (`cortex/live/2`,
    /// `cortex/preview/1`); the caller holds it and closes it.
    pub async fn dial_alpn(&self, node: &str, alpn: &[u8]) -> Result<Connection, RpcError> {
        let unreachable = || self.unreachable(node);
        let mesh = self.arc().filter(|_| self.is_member(node)).ok_or_else(unreachable)?;
        let (Some(endpoint), Some(addr)) = (self.endpoint.get(), mesh.address_of(node).await) else { return Err(unreachable()) };
        match tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(addr, alpn)).await {
            Ok(Ok(connection)) => Ok(connection),
            _ => Err(unreachable()),
        }
    }

    /// One call on a member's frame, dialed for it when it is there and not connected: `items` gets
    /// every stream item; the result comes back.
    pub async fn call_member(&self, node: &str, method: &str, params: Value, items: Option<mpsc::UnboundedSender<Value>>, cancel: CancellationToken) -> Result<Value, RpcError> {
        let reached = self.reach(node).await?;
        call_on(reached, method, params, items, cancel).await
    }

    /// One call on a member that is connected now.
    pub(crate) async fn call_connected(&self, node: &str, method: &str, params: Value, items: Option<mpsc::UnboundedSender<Value>>, cancel: CancellationToken) -> Result<Value, RpcError> {
        let reached = self.in_use(node).ok_or_else(|| self.unreachable(node))?;
        call_on(reached, method, params, items, cancel).await
    }

    /// This computer's card to every neighbour and every app on this computer that has not got it as
    /// it is now: read once for all of them, and sent only where it changed. The load of its
    /// models, which changes all the time, is a change for the apps on this computer only; a
    /// member elsewhere hears it when it asks for the model. What everyone should know of the card
    /// goes into this computer's contact.
    pub async fn push_card(self: &Arc<Self>) {
        let card = self.my_card().await;
        let offers = self.offers_of(&card);
        if std::mem::replace(&mut *lock(&self.offers), offers.clone()) != offers {
            self.announce(false);
        }
        let nodes: Vec<String> = lock(&self.links).iter().filter(|(node, link)| link.near || self.is_local(node)).map(|(node, _)| node.clone()).collect();
        for node in nodes {
            let card = self.card_as_seen_by(card.clone(), &node);
            let fingerprint = crate::card::fingerprint(&card, self.is_local(&node));
            let known = lock(&self.sent_cards).get(&node).cloned();
            if known.as_ref() == Some(&fingerprint) {
                continue;
            }
            self.send_card(&node, card, fingerprint).await;
        }
    }

    /// This computer's card to one connected member, whatever it was sent before: a new neighbour,
    /// or a member whose rights here changed.
    pub async fn push_card_to(&self, node: &str) {
        let card = self.card_for(node).await;
        let fingerprint = crate::card::fingerprint(&card, self.is_local(node));
        self.send_card(node, card, fingerprint).await;
    }

    /// One card to one member, remembered as its own once the member took it within
    /// [`PUSH_ANSWER`] (a card that did not arrive is sent again on the next look).
    async fn send_card(&self, node: &str, card: Card, fingerprint: String) {
        let sent = tokio::time::timeout(PUSH_ANSWER, self.call_connected(node, "mesh.card.push", serde_json::to_value(card).unwrap_or(Value::Null), None, CancellationToken::new())).await;
        let mut sent_cards = lock(&self.sent_cards);
        if matches!(sent, Ok(Ok(_))) {
            sent_cards.insert(node.to_owned(), fingerprint);
        } else {
            sent_cards.remove(node);
        }
    }

    /// The path a connection uses now: `lan` (direct, a private address: the local network),
    /// `direct` (across networks), `passed` (through a neighbour of both, [`crate::passing`]),
    /// `relay`, or empty; and its round trip.
    pub fn path_of(connection: &Connection) -> (String, u32) {
        for path in connection.paths().iter() {
            if path.is_selected() {
                let kind = if path.is_relay() {
                    "relay"
                } else if !path.is_ip() {
                    "passed"
                } else if let iroh::TransportAddr::Ip(addr) = path.remote_addr()
                    && is_local_network(&addr.ip())
                {
                    "lan"
                } else {
                    "direct"
                };
                return (kind.to_owned(), path.rtt().as_millis() as u32);
            }
        }
        (String::new(), 0)
    }

    /// Join another cortex with a code: the inviter is found on the local network or named by the
    /// invitation's ticket; once let in, this node reads the membership log from it.
    pub async fn join(self: &Arc<Self>, code: &str, name: &str) -> Result<(), String> {
        let endpoint = self.endpoint.get().ok_or("the mesh is not started")?;
        let (words, ticket) = match code.split_once('@') {
            Some((words, ticket)) => (crate::words::normalize(words), Some(ticket.trim().to_owned())),
            None => (crate::words::normalize(code), None),
        };
        let try_one = |addr: EndpointAddr| {
            let words = words.clone();
            let name = name.to_owned();
            let endpoint = endpoint.clone();
            let me = self.clone();
            async move {
                let inviter = addr.id.to_string();
                let connection = tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(addr.clone(), pairing::ALPN)).await.map_err(|_| "no answer".to_owned())?.map_err(|e| e.to_string())?;
                let (send, recv) = connection.open_bi().await.map_err(|e| e.to_string())?;
                let mut stream = tokio::io::join(recv, send);
                let network = pairing::join(&mut stream, &words, &me.me, &inviter, &name).await?;
                connection.close(0u32.into(), b"paired");
                Ok::<(EndpointAddr, String), String>((addr, network))
            }
        };
        let (inviter, network) = match ticket {
            Some(ticket) => {
                let addr = self.reachable(decode_ticket(&ticket)?);
                try_one(addr).await?
            }
            None => {
                let mdns = self.mdns.get().ok_or("local-network lookup is not available here; use the full invitation")?;
                let mut found = None;
                let mut tried = std::collections::HashSet::new();
                let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
                let mut stream = mdns.subscribe().await;
                use futures_util::StreamExt;
                while found.is_none() {
                    let next = tokio::time::timeout_at(deadline, stream.next()).await;
                    let Ok(Some(event)) = next else { break };
                    let iroh_mdns_address_lookup::DiscoveryEvent::Discovered { endpoint_info, .. } = event else { continue };
                    let addr = self.reachable(endpoint_info.into());
                    if addr.id == endpoint.id() || !tried.insert(addr.id) {
                        continue;
                    }
                    match try_one(addr).await {
                        Ok(joined) => found = Some(joined),
                        Err(reason) => tracing::debug!(%reason, "a nearby node did not take the code"),
                    }
                }
                found.ok_or("no computer nearby accepted the code (is the code shown there, and are both on the same network?)")?
            }
        };
        // A member now, this computer reads the list of members on a connection as any member's. The
        // inviter is no member here yet, so the connection stands apart from the others.
        let node = inviter.id.to_string();
        let connection = tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(inviter, FRAME_ALPN)).await.map_err(|_| "no answer".to_owned())?.map_err(|e| e.to_string())?;
        let uses = self.connected(&node, connection.clone(), true);
        let read = self.read_new_log(&node, &network).await;
        if read.is_err() {
            connection.close(0u32.into(), b"not joined");
        }
        self.clone().serve_dialed(node, connection, uses);
        read?;
        // This computer's machine key comes in with this app, so its other apps follow it; the
        // members of a network linked in by this join hear of it now.
        self.sync_machine().await;
        self.spread_log(None).await;
        self.start_over();
        Ok(())
    }
}

/// A private, link-local or loopback address: the other computer is on this network.
pub(crate) fn is_local_network(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_private() || v4.is_link_local()),
    }
}

/// A member's address with only this computer's own relays: its direct addresses, and a relay
/// only when it is one of `own`. iroh dials any relay an address names, whatever this computer's
/// relay map holds, so an address kept from before, a ticket or an mDNS answer from a member that
/// still names n0's public relay (or any other) would connect there. With no own relay left in
/// it, the address gets `own`: the network's members share its relays, so the member is reached
/// there by its key.
pub fn own_relays_only(addr: EndpointAddr, own: &[iroh::RelayUrl]) -> EndpointAddr {
    let id = addr.id;
    let mut kept: Vec<TransportAddr> = addr.addrs.into_iter().filter(|transport| !matches!(transport, TransportAddr::Relay(url) if !own.contains(url))).collect();
    if !kept.iter().any(|transport| matches!(transport, TransportAddr::Relay(_))) {
        kept.extend(own.iter().cloned().map(TransportAddr::Relay));
    }
    EndpointAddr::from_parts(id, kept)
}

/// The LAN lookup, answering with [`own_relays_only`] addresses: a member on this network that
/// still advertises another relay is dialed directly or through this computer's relays.
#[derive(Debug)]
struct OwnRelaysLookup {
    inner: iroh_mdns_address_lookup::MdnsAddressLookup,
    own: Vec<iroh::RelayUrl>,
}

impl iroh::address_lookup::AddressLookup for OwnRelaysLookup {
    fn publish(&self, data: &iroh::endpoint_info::EndpointData) {
        self.inner.publish(data);
    }

    fn resolve(&self, endpoint_id: EndpointId) -> Option<std::pin::Pin<Box<dyn futures_util::Stream<Item = Result<iroh::address_lookup::Item, iroh::address_lookup::Error>> + Send + 'static>>> {
        use futures_util::StreamExt;
        let own = self.own.clone();
        let found = self.inner.resolve(endpoint_id)?;
        Some(Box::pin(found.map(move |answer| {
            answer.map(|item| {
                let (provenance, updated, user) = (item.provenance(), item.last_updated(), item.user_data());
                let info = iroh::endpoint_info::EndpointInfo::from(own_relays_only(item.into_endpoint_addr(), &own)).with_user_data(user);
                iroh::address_lookup::Item::new(info, provenance, updated)
            })
        })))
    }
}

/// An invitation's ticket: this node's address, base32 of its JSON.
pub fn encode_ticket(addr: &EndpointAddr) -> String {
    let json = serde_json::to_vec(addr).unwrap_or_default();
    data_encoding::BASE32_NOPAD.encode(&json).to_lowercase()
}

pub fn decode_ticket(ticket: &str) -> Result<EndpointAddr, String> {
    let bytes = data_encoding::BASE32_NOPAD.decode(ticket.trim().to_uppercase().as_bytes()).map_err(|_| "the invitation is not readable".to_owned())?;
    serde_json::from_slice(&bytes).map_err(|_| "the invitation is not readable".to_owned())
}

/// One call on a connection, which is in use until the call ends.
async fn call_on((connection, _used): (Connection, InUse), method: &str, params: Value, items: Option<mpsc::UnboundedSender<Value>>, cancel: CancellationToken) -> Result<Value, RpcError> {
    // A connection that still looks open but carries nothing (the member's computer slept, its
    // path died) would hold the call until it closes, about half a minute: a stream not opened
    // in time is a member that is not there.
    let opened = tokio::time::timeout(OPEN_STREAM, connection.open_bi()).await.map_err(|_| RpcError::new(codes::UNAVAILABLE, "the member did not take a stream in time").retryable())?;
    let (mut send, mut recv) = opened.map_err(|e| RpcError::new(codes::UNAVAILABLE, format!("cannot open a stream to the member: {e}")).retryable())?;
    let id = 1;
    write_message(&mut send, &Message::Req { id, method: method.to_owned(), params }).await.map_err(|e| RpcError::new(codes::UNAVAILABLE, e.to_string()).retryable())?;
    loop {
        tokio::select! {
            next = read_message(&mut recv) => match next {
                Ok(Some(Message::Item { data, .. })) => {
                    if let Some(items) = &items {
                        let _ = items.send(data);
                    }
                }
                Ok(Some(Message::Res { ok, result, error, .. })) => {
                    let _ = send.finish();
                    return if ok { Ok(result.unwrap_or(Value::Null)) } else { Err(error.unwrap_or_else(|| RpcError::internal("the member answered with an empty error"))) };
                }
                Ok(Some(_)) => {}
                Ok(None) => return Err(RpcError::new(codes::CONNECTION_CLOSED, "the member closed the stream").retryable()),
                Err(error) => return Err(RpcError::new(codes::CONNECTION_CLOSED, error.to_string()).retryable()),
            },
            _ = cancel.cancelled() => {
                let _ = write_message(&mut send, &Message::Cancel { id }).await;
                let _ = send.finish();
                return Err(RpcError::new(codes::CANCELLED, "cancelled"));
            }
        }
    }
}

/// A received event for the events subscribers (called from the plugin's `event`).
pub fn event_matches(prefixes: &[String], topic: &str) -> bool {
    // A prefix ends with a dot; the topic it names itself (`mesh.presence`) matches too.
    prefixes.iter().any(|prefix| topic.starts_with(prefix.as_str()) || topic == prefix.trim_end_matches('.'))
}
