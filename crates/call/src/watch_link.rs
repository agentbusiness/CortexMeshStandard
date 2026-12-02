use std::time::{Duration, Instant};

use cortex_mesh::Mesh;
use cortex_mesh::live::Connection;

use super::new_link::FIRST_RECOVER;
use super::{LIMIT_MOST, Link};

/// Packets sent since the last look below which their loss says nothing.
const LOSS_SAMPLE: u64 = 20;
/// Loss, in percent, and a round trip, in milliseconds, at which a path counts as troubled.
const LOSS_TROUBLED: u8 = 8;
const RTT_TROUBLED: u32 = 800;
/// How long after a change before a troubled path is sent less again.
const STEP_DOWN_GAP: Duration = Duration::from_millis(1500);
/// A step up that is undone within this did not hold: the next one waits twice as long.
const HELD_AFTER: Duration = Duration::from_secs(10);
const LONGEST_RECOVER: Duration = Duration::from_secs(120);
/// How often each path is written to the log.
const LOG_EVERY: Duration = Duration::from_secs(30);

/// Looks at one path, to another computer in the call or to the forwarder (`who` names it in the
/// log): what kind it is, its round trip, what it loses, and whether voice or video had to wait
/// for it since the last look. A path that cannot take what it is sent is spared, a step at a
/// time (the base layer alone, then a smaller picture, then the smallest), and keeps the voice
/// and always a picture; one that has been untroubled for a while is spared less again. Each change is logged, and each path
/// every half minute, so a call that went badly can be read afterwards. Says whether anything
/// the clients show moved, and whether the path is sent more again (the cameras then start with a
/// key frame).
pub(super) fn watch_link(link: &mut Link, connection: &Connection, now: Instant, room: &str, call: &str, who: &str) -> (bool, bool) {
    let mut moved = false;
    let mut start_again = false;
    let (path, rtt_ms) = Mesh::path_of(connection);
    if path != link.path {
        tracing::info!(room, call, node = who, from = %link.path, to = %path, rtt_ms, "the path to a computer in a call changed");
        link.path = path;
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
        let smoothed = (u16::from(link.loss) + u16::from(seen)).div_ceil(2);
        link.loss = u8::try_from(smoothed).unwrap_or(100);
    }
    let troubled = link.voice_held > 0 || link.video_blocked || link.loss >= LOSS_TROUBLED || link.rtt_ms >= RTT_TROUBLED;
    link.voice_held = 0;
    link.video_blocked = false;
    let since = now.duration_since(link.limit_changed);
    if troubled {
        link.troubled = Some(now);
        if link.limit < LIMIT_MOST && since >= STEP_DOWN_GAP {
            if link.raised.is_some_and(|at| now.duration_since(at) < HELD_AFTER) {
                link.recover = (link.recover * 2).min(LONGEST_RECOVER);
            }
            link.limit += 1;
            link.limit_changed = now;
            moved = true;
            tracing::info!(room, call, node = who, path = %link.path, rtt_ms = link.rtt_ms, loss = link.loss, limit = link.limit, "a computer in a call is sent less video: its path cannot take more");
        }
    } else if link.limit > 0 && since >= link.recover && link.troubled.is_none_or(|at| now.duration_since(at) >= link.recover) {
        link.limit -= 1;
        link.limit_changed = now;
        link.raised = Some(now);
        moved = true;
        start_again = true;
        tracing::info!(room, call, node = who, path = %link.path, rtt_ms = link.rtt_ms, loss = link.loss, limit = link.limit, "a computer in a call is sent more video again");
    }
    // A path that has taken everything for a long while starts with a short wait again.
    if link.limit == 0 && !troubled && since >= LONGEST_RECOVER {
        link.recover = FIRST_RECOVER;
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
            limit = link.limit,
            voice_sent = link.voice_sent,
            voice_skipped = link.voice_skipped,
            voice_refused = link.voice_refused,
            lost_packets = link.lost_packets,
            sent_packets = link.sent_packets,
            "the path to a computer in a call"
        );
    }
    (moved, start_again)
}
