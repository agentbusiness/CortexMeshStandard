use std::time::Instant;

use cortex_mesh::live::Connection;
use serde_json::json;

use super::{HubState, Link, PICTURES_MOST, Paced, SeatOut, line_drop, path_now, tell_pace};

/// Loss, in percent, from which a path counts as behind.
const LOSS_BEHIND: u8 = 8;

/// Looks at every path this computer sends pictures on, to another computer or to the forwarder,
/// and at what each can take ([`super::Pace`]). Where much waits, the pictures stop and what is on
/// its way is dropped, so the voice goes; when they go again every client starts with a key frame.
/// The clients send at the bits the weakest path takes, and hear it at once when that moved.
pub(super) fn pace_links(state: &mut HubState) {
    let now = Instant::now();
    let mut resumed = false;
    let mut rate = PICTURES_MOST;
    let mut sends = 0;
    for (node, peer) in &mut state.peers {
        // One the forwarder carries has no path of its own.
        let Some(connection) = peer.way.direct() else { continue };
        let paced = pace_link(&mut peer.link, connection, now, &state.room, &state.call, &node[..node.len().min(10)]);
        resumed |= paced == Paced::Resumed;
        if paced == Paced::Stopped {
            for out in peer.videos.values_mut() {
                line_drop(&out.line.0);
                out.broken = true;
            }
        }
        if !peer.forwarded {
            sends += 1;
            rate = rate.min(peer.link.pace.rate());
        }
    }
    let through_forwarder = state.peers.values().any(|peer| peer.forwarded);
    if let Some(forward) = state.forward.as_mut() {
        let paced = pace_link(&mut forward.link, &forward.connection, now, &state.room, &state.call, "forwarder");
        resumed |= paced == Paced::Resumed;
        if paced == Paced::Stopped {
            for out in forward.videos.values_mut() {
                line_drop(&out.line.0);
                out.broken = true;
            }
        }
        if through_forwarder {
            sends += 1;
            rate = rate.min(forward.link.pace.rate());
        }
    }
    // What a computer sends grows with the computers it sends to directly; everything that goes
    // through the forwarder is sent once. From four sends on the pictures are 540p at most, from
    // six on 360p, which keeps what it sends near three megabits a second.
    rate = rate.min(match sends {
        0..=3 => PICTURES_MOST,
        4..=5 => 1_500_000,
        _ => 400_000,
    });
    if resumed {
        for screen in [false, true] {
            let ask = SeatOut::Text(json!({ "t": "keyframe", "screen": screen }).to_string());
            for seat in state.seats.values() {
                let _ = seat.out.try_send(ask.clone());
            }
        }
    }
    if rate != state.pictures {
        state.pictures = rate;
        tell_pace(state);
    }
}

/// One path: what a look at it changed. A stop and a start again are logged.
fn pace_link(link: &mut Link, connection: &Connection, now: Instant, room: &str, call: &str, who: &str) -> Paced {
    let behind = link.voice_held || link.video_blocked || link.loss >= LOSS_BEHIND;
    link.voice_held = false;
    link.video_blocked = false;
    let Some(path) = path_now(connection) else { return Paced::Same };
    let paced = link.pace.look(path, behind, now);
    match paced {
        Paced::Stopped => tracing::info!(room, call, node = who, path = %link.path, rtt_ms = path.rtt.as_millis() as u64, "a path in a call is behind: no pictures on it until the voice is on time again"),
        Paced::Resumed => tracing::info!(room, call, node = who, path = %link.path, rtt_ms = path.rtt.as_millis() as u64, rate = link.pace.rate(), "pictures go again on a path in a call"),
        Paced::Same | Paced::Moved => {}
    }
    paced
}
