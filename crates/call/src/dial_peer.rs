use std::sync::Arc;
use std::time::Duration;

use cortex_mesh::service::lock;
use iroh::endpoint::ConnectionError;

use super::carry::{PeerWire, Reach};
use super::{Calls, ControlLine, HubCommand, HubHandle, Standing, our_hello, read_line, verify_peer, write_line};

/// The first wait between two tries, and the longest: a backoff timer, not a wait on an event.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(8);
/// The wait while the forwarder carries the two: a connection is better, and nothing waits for it.
const CARRIED_WAIT: Duration = Duration::from_secs(30);
/// The code `serve_live` closes a connection with when nobody is in the call on its computer.
const NOT_IN_THIS_CALL: u32 = 4;

/// How one try ended when it did not end with a connection.
enum Missed {
    /// Nobody is in the call on that computer: dialling again finds nothing.
    Absent,
    /// There is no way to it now: the forwarder may carry the two meanwhile.
    Unreachable(String),
    /// It may answer on a later try.
    Retry(String),
}

/// Dials the computer `node` for the call until a checked connection is up (its own, or one the
/// other computer dialled), the hub is gone, nobody is in the call on that computer any more as
/// this computer sees it and the forwarder lists it, or that computer answers that nobody is in it
/// there. While there is no way to it the forwarder carries the two (`peer_unreachable`), and it is
/// dialled on, less often. Each failed try waits a little longer, up to a few seconds, so a
/// computer that comes back is in the call again within seconds. `first` is how long to wait before
/// the first try: the computer whose key sorts higher gives the other the first turn
/// ([`super::connect_peers`]).
pub(super) async fn dial_peer(calls: Arc<Calls>, hub: HubHandle, call: String, node: String, first: Duration) {
    tokio::time::sleep(first).await;
    let mut wait = FIRST_WAIT;
    loop {
        let wanted =
            calls.rooms.present(&hub.shared.room, &call).iter().any(|participant| participant.node == node && participant.standing != Standing::Out) || lock(&hub.shared.listed).contains(&node);
        if hub.commands.is_closed() || !wanted {
            break;
        }
        let reach = reach(&hub, &node).await;
        if reach == Reach::Direct {
            break;
        }
        match try_dial(&calls, &hub, &call, &node).await {
            Ok(()) => break,
            Err(Missed::Absent) => {
                tracing::info!(room = %hub.shared.room, %call, node = %&node[..node.len().min(10)], "a computer this one shows in a call answered that nobody is in it there");
                let _ = hub.commands.send(HubCommand::PeerAbsent { node: node.clone() }).await;
                break;
            }
            Err(missed @ (Missed::Unreachable(_) | Missed::Retry(_))) => {
                let unreachable = matches!(missed, Missed::Unreachable(_));
                let (Missed::Unreachable(error) | Missed::Retry(error)) = missed else { break };
                if unreachable {
                    let _ = hub.commands.send(HubCommand::PeerUnreachable { node: node.clone() }).await;
                }
                if reach == Reach::Carried {
                    wait = CARRIED_WAIT;
                }
                tracing::info!(room = %hub.shared.room, %call, node = %&node[..node.len().min(10)], %error, retry_in_ms = wait.as_millis() as u64, "a computer in a call could not be reached for its media yet");
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
    let _ = hub.commands.send(HubCommand::DialDone { node }).await;
}

/// How the hub reaches `node` now: over a connection when the other computer dialled first. Answers
/// so too when the hub is gone, as nothing is to be dialled then.
async fn reach(hub: &HubHandle, node: &str) -> Reach {
    let (answer, asked) = tokio::sync::oneshot::channel();
    if hub.commands.send(HubCommand::Linked { node: node.to_string(), answer }).await.is_err() {
        return Reach::Direct;
    }
    asked.await.unwrap_or(Reach::Direct)
}

/// One try: the live connection, the hellos both ways, the check of the other computer's participants.
async fn try_dial(calls: &Calls, hub: &HubHandle, call: &str, node: &str) -> Result<(), Missed> {
    let mesh = calls.rooms.mesh().ok_or_else(|| Missed::Retry("this computer is not on a mesh".to_string()))?;
    let connection = mesh.dial_live(node).await.map_err(|error| Missed::Unreachable(error.message))?;
    let (mut send, mut recv) = connection.open_bi().await.map_err(|error| Missed::Unreachable(error.to_string()))?;
    let room = hub.shared.room.clone();
    let hello = our_hello(calls, hub, call).await.map_err(Missed::Retry)?;
    write_line(&mut send, &hello).await.map_err(Missed::Retry)?;
    let mut pending = Vec::new();
    let (their_room, their_call, participants, companions, proofs, decodes, their_hub) = match read_line(&mut recv, &mut pending).await {
        Ok(Some(ControlLine::Hello { room, call, participants, proofs, decodes, hub, companions })) => (room, call, participants, companions, proofs, decodes, hub),
        answer => {
            // Closed before its hello: `serve_live` says why with the close code.
            if let Some(ConnectionError::ApplicationClosed(close)) = connection.close_reason()
                && u64::from(close.error_code) == u64::from(NOT_IN_THIS_CALL)
            {
                return Err(Missed::Absent);
            }
            connection.close(5u32.into(), b"no hello");
            return Err(Missed::Retry(answer.err().unwrap_or_else(|| "the other computer did not say hello".to_string())));
        }
    };
    if their_room != room || their_call != call || !verify_peer(calls, node, &room, &participants, &proofs).await {
        connection.close(5u32.into(), b"refused");
        return Err(Missed::Retry("the other computer's participants are not in this call".to_string()));
    }
    hub.commands
        .send(HubCommand::PeerUp {
            node: node.to_string(),
            hub: their_hub,
            participants,
            companions,
            decodes,
            wire: PeerWire::Direct { connection, control: send, control_in: recv, pending, dialed: true },
        })
        .await
        .map_err(|_| Missed::Retry("the call ended here".to_string()))
}
