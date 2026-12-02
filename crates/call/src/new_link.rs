use std::time::{Duration, Instant};

use cortex_mesh::live::Connection;

use super::Link;

/// How long a path that was sent less must stay untroubled before it is sent more again, to
/// begin with.
pub(super) const FIRST_RECOVER: Duration = Duration::from_secs(8);

/// The path of a connection that has just come up: nothing known of it yet, everything sent.
pub(super) fn new_link(connection: &Connection) -> Link {
    let stats = connection.stats();
    let now = Instant::now();
    Link {
        path: String::new(),
        rtt_ms: 0,
        loss: 0,
        sent_packets: stats.sent_packets,
        lost_packets: stats.lost_packets,
        datagram_room: connection.datagram_send_buffer_space(),
        limit: 0,
        limit_changed: now,
        raised: None,
        troubled: None,
        recover: FIRST_RECOVER,
        voice_held: 0,
        video_blocked: false,
        voice_sent: 0,
        voice_skipped: 0,
        voice_refused: 0,
        logged: now,
    }
}
