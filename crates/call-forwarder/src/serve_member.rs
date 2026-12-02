use std::sync::Arc;

use cortex_call::ForwardLine;
use iroh::endpoint::Connection;
use tokio::sync::mpsc;

use crate::join_room::join_room;
use crate::leave_room::leave_room;
use crate::read_control::read_control;
use crate::read_line::read_line;
use crate::read_videos::read_videos;
use crate::read_voice::read_voice;
use crate::tell_members::tell_members;
use crate::write_lines::write_lines;
use crate::{Forwarder, LONGEST_ROOM};

/// What waits on its way to one computer's control stream.
const LINES_QUEUE: usize = 64;

/// One computer's connection, from its first line to its end: it joins the room it names, its
/// voice and video are handed to the computers it names, and when the connection ends it leaves
/// the room. A computer that is not served, or that does not say which room, is closed.
pub(crate) async fn serve_member(forwarder: Arc<Forwarder>, connection: Connection) {
    let node = connection.remote_id().to_string();
    let short = node[..node.len().min(10)].to_string();
    if forwarder.allow.as_ref().is_some_and(|allow| !allow.contains(&node)) {
        tracing::info!(node = %short, "a computer that is not served asked for the forwarder; closed");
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
    let (lines, receiver) = mpsc::channel(LINES_QUEUE);
    let (shared, epoch) = join_room(&forwarder, &room, &node, &connection, lines);
    tracing::info!(node = %short, room = %&room[..room.len().min(10)], "a computer joined a call's forwarding");
    let writer = tokio::spawn(write_lines(send, receiver));
    tell_members(&shared);
    let voice = tokio::spawn(read_voice(shared.clone(), node.clone(), connection.clone()));
    let videos = tokio::spawn(read_videos(shared.clone(), node.clone(), connection.clone()));
    tokio::select! {
        () = read_control(shared.clone(), node.clone(), epoch, recv, pending) => {}
        _ = connection.closed() => {}
    }
    connection.close(0u32.into(), b"left");
    voice.abort();
    videos.abort();
    writer.abort();
    leave_room(&forwarder, &room, &node, epoch);
    tracing::info!(node = %short, room = %&room[..room.len().min(10)], "a computer left a call's forwarding");
}
