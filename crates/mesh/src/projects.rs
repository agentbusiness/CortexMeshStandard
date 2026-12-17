//! Every project of the network, worked on at its own computer. Each card carries its computer's
//! projects; `mesh.projects` joins them. The window reaches the computer of the project it shows through a link: a local port whose every connection is
//! carried over the mesh to that computer's frame (`mesh.window` on the member's side), with the
//! token that frame takes (`mesh.window.ticket`). Sessions, files, commands and memory stay at the
//! project's computer; the window only shows them.

use crate::neighbours::InUse;
use crate::service::{Mesh, lock};
use cortex_protocol::codec::write_message;
use cortex_protocol::contracts::mesh::{Link, NetworkProject, ProjectsResult, offers};
use cortex_protocol::{Message, RpcError, codes};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// The request that turns a stream into a window connection (served in [`crate::net`]).
pub const WINDOW: &str = "mesh.window";

/// Cards read from members at once.
const CARDS_AT_ONCE: usize = 16;

/// A window stream to a member ([`Mesh::open_window`]); the connection stays while it is held.
#[derive(Debug)]
pub struct Window {
    stream: tokio::io::Join<iroh::endpoint::RecvStream, iroh::endpoint::SendStream>,
    _used: InUse,
}

impl AsyncRead for Window {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Window {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// node -> the local port that leads to its frame.
#[derive(Default)]
pub struct Links {
    ports: Mutex<HashMap<String, u16>>,
}

impl Mesh {
    /// This computer's projects and every member's, a member's greyed out while it is away.
    pub async fn projects(&self) -> ProjectsResult {
        let mine = self.my_card().await;
        let me = self.me.hex();
        let mut projects: Vec<NetworkProject> = mine.projects.into_iter().map(|project| NetworkProject { project, node: String::new(), computer: self.name(), reachable: true }).collect();
        // The cards of the members that have projects and are there, read now where this computer is
        // not given them; a member that is away keeps the projects its last card named.
        let offering = self.offering(&[offers::PROJECTS.to_owned()]);
        for part in offering.chunks(CARDS_AT_ONCE) {
            futures_util::future::join_all(part.iter().map(|node| self.card_of(node))).await;
        }
        let online = self.online_nodes();
        let members = self.members();
        self.read_cards(|cards| {
            for (node, card) in cards.iter().filter(|(node, _)| **node != me && !self.local_only(node)) {
                // Another app on this machine is not a computer of the network: its projects are its own.
                let Some(member) = members.get(node) else { continue };
                for project in &card.projects {
                    projects.push(NetworkProject { project: project.clone(), node: node.clone(), computer: member.name.clone(), reachable: online.contains(node) });
                }
            }
        });
        projects.sort_by(|a, b| a.node.cmp(&b.node));
        ProjectsResult { projects }
    }

    /// A project was added, removed or described here: the card is built again and sent now,
    /// so every computer's sidebar has it within seconds.
    pub async fn projects_changed(self: &Arc<Self>) {
        self.forget_card();
        self.notify("projects");
        self.push_card().await;
    }

    /// The local address of a member's frame and the token it takes.
    pub async fn link(self: &Arc<Self>, node: &str) -> Result<Link, RpcError> {
        // The token is asked every time: the member's frame takes a new one when it restarts.
        let ticket = self.call_member(node, "mesh.window.ticket", json!({}), None, CancellationToken::new()).await?;
        let token = ticket.get("token").and_then(Value::as_str).unwrap_or_default().to_owned();
        let known = lock(&self.windows.ports).get(node).copied();
        let port = match known {
            Some(port) => port,
            None => {
                let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| RpcError::internal(format!("cannot open a local port for the link: {e}")))?;
                let port = listener.local_addr().map_err(|e| RpcError::internal(e.to_string()))?.port();
                lock(&self.windows.ports).insert(node.to_owned(), port);
                let mesh = self.clone();
                let node = node.to_owned();
                tokio::spawn(async move {
                    while let Ok((stream, _)) = listener.accept().await {
                        let mesh = mesh.clone();
                        let node = node.clone();
                        tokio::spawn(async move { mesh.carry(&node, stream).await });
                    }
                });
                port
            }
        };
        Ok(Link { url: format!("http://127.0.0.1:{port}"), token })
    }

    /// One connection of the window to a member's frame: a stream that starts with `mesh.window`
    /// and then carries the bytes both ways until either side closes.
    async fn carry(&self, node: &str, stream: TcpStream) {
        let Ok((connection, _used)) = self.reach(node).await else { return };
        let Ok((mut send, mut recv)) = connection.open_bi().await else { return };
        if write_message(&mut send, &Message::Req { id: 1, method: WINDOW.to_owned(), params: json!({}) }).await.is_err() {
            return;
        }
        let (mut read, mut write) = stream.into_split();
        let up = async {
            let _ = tokio::io::copy(&mut read, &mut send).await;
            let _ = send.finish();
        };
        let down = async {
            let _ = tokio::io::copy(&mut recv, &mut write).await;
            let _ = tokio::io::AsyncWriteExt::shutdown(&mut write).await;
        };
        tokio::join!(up, down);
    }

    /// One window stream to a member for an app that serves the member's window itself (not
    /// through a local port): `mesh.window` with `params` is sent, and the rest of the stream is
    /// one connection to what the member's app serves for it ([`crate::Host::serve_window`]).
    pub async fn open_window(&self, node: &str, params: Value) -> Result<Window, RpcError> {
        let (connection, used) = self.reach(node).await?;
        let (mut send, recv) = connection.open_bi().await.map_err(|e| RpcError::new(codes::UNAVAILABLE, format!("cannot open a stream to the member: {e}")).retryable())?;
        write_message(&mut send, &Message::Req { id: 1, method: WINDOW.to_owned(), params }).await.map_err(|e| RpcError::new(codes::UNAVAILABLE, e.to_string()).retryable())?;
        Ok(Window { stream: tokio::io::join(recv, send), _used: used })
    }
}
