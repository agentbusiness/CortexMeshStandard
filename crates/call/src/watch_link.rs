use std::time::{Duration, Instant};

use cortex_mesh::Mesh;
use cortex_mesh::live::Connection;

use super::Link;

/// Packets sent since the last look below which their loss says nothing.
const LOSS_SAMPLE: u64 = 20;
/// How often each path is written to the log.
const LOG_EVERY: Duration = Duration::from_secs(30);

/// Looks at one path, to another computer in the call or to the forwarder (`who` names it in the
/// log): what kind it is, its round trip and what it loses. What it is sent follows from
/// `pace_links`. Each path is logged every half minute, so a call that went badly can be read
/// afterwards. Says whether the path is another one now.
pub(super) fn watch_link(link: &mut Link, connection: &Connection, now: Instant, room: &str, call: &str, who: &str) -> bool {
    let mut moved = false;
    let (path, rtt_ms) = Mesh::path_of(connection);
    if path != link.path {
        tracing::info!(room, call, node = who, from = %link.path, to = %path, rtt_ms, "the path to a computer in a call changed");
        link.path = path;
        link.pace.path_changed(now);
        moved = true;
    }
    link.rtt_ms = rtt_ms;
    let stats = connection.stats();
    let sent = stats.sent_packets.saturating_sub(link.sent_packets);
    let lost = stats.lost_packets.saturating_sub(link.lost_packets);
    link.sent_packets = stats.sent_packets;
    link.lost_packets = stats.lost_packets;
    if sent >= LOSS_SAMPLE {
        let seen = u8::try_from((lost * 100 / sent).min(100)).unwrap_or(100);
        link.loss = u8::try_from((u16::from(link.loss) + u16::from(seen)) / 2).unwrap_or(100);
    }
    if now.duration_since(link.logged) >= LOG_EVERY {
        link.logged = now;
        tracing::info!(
            room,
            call,
            node = who,
            path = %link.path,
            rtt_ms = link.rtt_ms,
            loss = link.loss,
            limit = link.pace.spared(),
            pictures = link.pace.rate(),
            voice_sent = link.voice_sent,
            voice_skipped = link.voice_skipped,
            voice_refused = link.voice_refused,
            lost_packets = link.lost_packets,
            sent_packets = link.sent_packets,
            "the path to a computer in a call"
        );
    }
    moved
}
