use std::sync::Arc;
use std::sync::atomic::Ordering;

use cortex_mesh::service::lock;
use tokio::sync::mpsc;

use super::{Calls, HubCommand, SEAT_QUEUE, Seat, SeatOut, open_hub};

/// The client of `who` takes its seat in `call` of `room` on this computer ([`Calls::seat`]).
pub(super) async fn take_seat(calls: &Arc<Calls>, room: &str, call: &str, who: &str) -> Result<(Seat, mpsc::Receiver<SeatOut>), String> {
    open_hub(calls, room, call);
    let hub = lock(&calls.hubs).get(call).cloned().ok_or_else(|| "The call could not be opened here.".to_string())?;
    let (out, receiver) = mpsc::channel(SEAT_QUEUE);
    let id = calls.seats.fetch_add(1, Ordering::Relaxed) + 1;
    hub.commands.send(HubCommand::SeatJoined { id, who: who.to_string(), out }).await.map_err(|_| "The call ended here.".to_string())?;
    Ok((Seat { id, who: who.to_string(), commands: hub.commands }, receiver))
}
