use std::sync::Arc;

use cortex_call::{ForwardLine, Joined};
use iroh::endpoint::Connection;
use tokio::sync::mpsc;

use crate::downlink::Downlink;
use crate::join_room::join_room;
use crate::leave_room::leave_room;
use crate::read_control::read_control;
use crate::read_line::read_line;
use crate::read_videos::read_videos;
use crate::read_voice::read_voice;
use crate::watch_down::watch_down;
use crate::write_lines::write_lines;
use crate::{Forwarder, LONGEST_ROOM};

/// What waits on its way to one computer's control stream.
const LINES_QUEUE: usize = 64;

/// One computer's connection to the program, from its first line to its end: it joins the room it
/// names ([`serve_joined`]). A computer that is not served, or that does not say which room, is
/// closed.
pub(crate) async fn serve_member(forwarder: Arc<Forwarder>, connection: Connection) {
    let node = connection.remote_id();
    if forwarder.allow.as_ref().is_some_and(|allow| !allow.contains(&node)) {
        tracing::info!(node = %node.fmt_short(), "a computer that is not served asked for the forwarder; closed");
        connection.close(1u32.into(), b"not served");
        return;
    }
    let Ok((send, mut recv)) = connection.accept_bi().await else { return };
    let mut pending = Vec::new();
    let room = match read_line(&mut recv, &mut pending).await {
        Ok(Some(ForwardLine::Join { room })) if !room.is_empty() && room.len() <= LONGEST_ROOM => room,
        _ => {
            connection.close(5u32.into(), b"no room");
            return;
        }
    };
    serve_joined(&forwarder, Joined { room, connection, send, recv, pending }).await;
}

/// One computer in a call's forwarding: its voice and video are handed to the computers it names,
/// and when the connection ends it leaves the room.
pub(crate) async fn serve_joined(forwarder: &Forwarder, joined: Joined) {
    let Joined { room, connection, send, recv, pending } = joined;
    let node = connection.remote_id();
    let short = &room[..room.floor_char_boundary(10)];
    let (lines, receiver) = mpsc::channel(LINES_QUEUE);
    let writer = tokio::spawn(write_lines(send, receiver));
    let down = Arc::new(Downlink::new());
    let (shared, epoch, sending) = join_room(forwarder, &room, node, &connection, down.clone(), lines);
    tracing::info!(node = %node.fmt_short(), room = short, "a computer joined a call's forwarding");
    let watch = tokio::spawn(watch_down(connection.clone(), down));
    let voice = tokio::spawn(read_voice(sending.clone(), connection.clone()));
    let videos = tokio::spawn(read_videos(sending, connection.clone()));
    tokio::select! {
        () = read_control(shared, node, epoch, recv, pending) => {}
        _ = connection.closed() => {}
    }
    connection.close(0u32.into(), b"left");
    watch.abort();
    voice.abort();
    videos.abort();
    writer.abort();
    leave_room(forwarder, &room, node, epoch);
    tracing::info!(node = %node.fmt_short(), room = short, "a computer left a call's forwarding");
}
