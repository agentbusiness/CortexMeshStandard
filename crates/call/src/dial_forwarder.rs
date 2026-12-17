use std::sync::Arc;
use std::time::Duration;

use cortex_mesh::live::Connection;

use super::{Calls, ForwardLine, Forwarder, HubCommand, HubHandle, forward_room, forwarder_now, reach_forwarder, write_forward_line};

/// The first wait between two rounds of tries, and the longest: a backoff timer, not a wait on an
/// event.
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// Dials the call forwarder for the call until a connection is up or the hub is gone: the one the
/// app names first, and at once the next one it names when that could not be reached. A call goes
/// on without any: everything is then sent between the computers themselves.
///
/// The computers of a call hand media on to each other only on the same forwarder. One that had to
/// take a later one goes on trying the first, every 30 s, and moves over when it answers, so a
/// computer that missed it for a moment does not stay apart from the others for the whole call.
pub(super) async fn dial_forwarder(calls: Arc<Calls>, hub: HubHandle, call: String) {
    let room = hub.shared.room.clone();
    let named = |tried: u32| forwarder_now(&calls, &room, &call, tried);
    let mut wait = FIRST_WAIT;
    let mut tried = 0_u32;
    let mut later: Option<Connection> = None;
    while !hub.commands.is_closed() {
        let first = named(0);
        let wanted = if later.is_some() { first.clone() } else { named(tried) };
        match wanted {
            Some(forwarder) => match try_dial(&calls, &hub, &call, forwarder.clone()).await {
                Ok(_) if first.as_ref().is_none_or(|first| *first == forwarder) => break,
                Ok(connection) => {
                    later = Some(connection);
                    wait = LONGEST_WAIT;
                }
                Err(error) => tracing::info!(%room, %call, ?forwarder, %error, "the call forwarder could not be reached yet"),
            },
            // The app no longer names a first one: the one that is up stays.
            None if later.is_some() => break,
            None => {}
        }
        if later.is_none() {
            tried = tried.saturating_add(1);
            // Another one to try: at once.
            if named(tried).is_some_and(|next| first.as_ref() != Some(&next)) {
                continue;
            }
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = hub.commands.closed() => break,
            () = ended(later.as_ref()) => {
                later = None;
                tried = 0;
                wait = FIRST_WAIT;
                continue;
            }
        }
        if later.is_none() {
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }
    let _ = hub.commands.send(HubCommand::ForwardDialDone).await;
}

/// Waits for the end of `connection`; without one, for ever.
async fn ended(connection: Option<&Connection>) {
    match connection {
        Some(connection) => {
            connection.closed().await;
        }
        None => std::future::pending().await,
    }
}

/// One try: the connection, and the line that says which call.
async fn try_dial(calls: &Calls, hub: &HubHandle, call: &str, forwarder: Forwarder) -> Result<Connection, String> {
    let mesh = calls.rooms.mesh().ok_or_else(|| "this computer is not on a mesh".to_string())?;
    let connection = reach_forwarder(&mesh, forwarder).await?;
    let (mut send, recv) = connection.open_bi().await.map_err(|error| error.to_string())?;
    write_forward_line(&mut send, &ForwardLine::Join { room: forward_room(&mesh.config.software, &hub.shared.room, call) }).await?;
    hub.commands.send(HubCommand::ForwardUp { connection: connection.clone(), control: send, control_in: recv }).await.map_err(|_| "the call ended here".to_string())?;
    Ok(connection)
}
