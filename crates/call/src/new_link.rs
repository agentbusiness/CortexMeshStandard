use std::time::Instant;

use cortex_mesh::live::Connection;

use super::{Link, PICTURES_MOST, PICTURES_START, Pace};

/// The path of a connection that has just come up: nothing known of it yet, small pictures sent.
/// For `None`, a computer the forwarder carries: it has no path of its own, and is shown as
/// reached through a relay.
pub(super) fn new_link(connection: Option<&Connection>) -> Link {
    let stats = connection.map(Connection::stats);
    let now = Instant::now();
    Link {
        path: if connection.is_some() { String::new() } else { "relay".to_string() },
        rtt_ms: 0,
        loss: 0,
        sent_packets: stats.as_ref().map_or(0, |stats| stats.sent_packets),
        lost_packets: stats.as_ref().map_or(0, |stats| stats.lost_packets),
        datagram_room: connection.map_or(0, Connection::datagram_send_buffer_space),
        pace: Pace::new(PICTURES_START, PICTURES_MOST, now),
        voice_held: false,
        video_blocked: false,
        voice_sent: 0,
        voice_skipped: 0,
        voice_refused: 0,
        logged: now,
    }
}
