use std::time::{Duration, Instant};

use super::{ForwardOut, ForwardPacket, HubState, KEY_ASK_FIRST, KeyAsk, LineHandle, LinePut, SCREEN, Source, VIDEO, VideoPacket, ask_client_key, line_put, new_line, seal_media, write_forward_video};
use bytes::{BufMut, BytesMut};

/// How long the forwarder must take every frame before it is sent one more temporal layer.
const RAISE_AFTER: Duration = Duration::from_secs(4);

/// One video frame of a participant here for the computers reached through the forwarder, on that
/// participant's stream to it: sealed and signed as `[length u32 BE][layer][key][counter u64
/// BE][sealed][signature]`, where what is sealed is `[timestamp u64 BE][config length u16
/// BE][config][frame]`. While much waits on the way to the forwarder no picture is sent (`pace_links`); after a base-layer frame that could not be sent, nothing
/// more of that group, and the client that sends it is asked for a key frame (`ask_client_key`), which
/// always goes in ahead of what is left of the old group (`line_put`). `small`: no computer
/// reached through the forwarder shows this camera large, so its base layer alone goes.
pub(super) fn video_to_forwarder(state: &mut HubState, source: &Source, stream: &str, packet: &VideoPacket, small: bool) {
    let Some(forward) = state.forward.as_mut().filter(|forward| !forward.to.is_empty()) else { return };
    if forward.link.pace.stopped() {
        return;
    }
    let top = if small { 0 } else { u8::MAX };
    let connection = forward.connection.clone();
    let out = forward.videos.entry(stream.to_string()).or_insert_with(|| {
        let line = new_line();
        tokio::spawn(write_forward_video(connection, line.clone()));
        ForwardOut { line: LineHandle(line), key_ask: KeyAsk { at: None, wait: KEY_ASK_FIRST }, max_layer: u8::MAX, last_drop: None, broken: false }
    });
    if packet.layer > out.max_layer.min(top) {
        return;
    }
    if out.broken {
        if !packet.key {
            return;
        }
        out.broken = false;
    }
    let config = packet.config.as_deref().unwrap_or_default();
    let Ok(config_len) = u16::try_from(config.len()) else { return };
    let mut plain = Vec::with_capacity(10 + config.len() + packet.chunk.len());
    plain.extend_from_slice(&packet.timestamp.to_be_bytes());
    plain.extend_from_slice(&config_len.to_be_bytes());
    plain.extend_from_slice(config);
    plain.extend_from_slice(&packet.chunk);
    let kind = if packet.screen { SCREEN } else { VIDEO };
    let Some((counter, sealed, signature)) = seal_media(&mut state.sealer, &state.signed, kind, packet.index, packet.layer, packet.key, &plain) else { return };
    let mut record = BytesMut::with_capacity(14 + sealed.len() + signature.len());
    record.put_u32(sealed.len() as u32);
    record.put_u8(packet.layer);
    record.put_u8(u8::from(packet.key));
    record.put_u64(counter);
    record.put_slice(&sealed);
    record.put_slice(&signature);
    let now = Instant::now();
    match line_put(&out.line.0, ForwardPacket { kind, place: packet.index, key: packet.key, record: record.freeze() }, packet.key) {
        LinePut::Taken => {
            if out.max_layer != u8::MAX && out.last_drop.is_some_and(|dropped| now.duration_since(dropped) >= RAISE_AFTER) {
                out.max_layer = if out.max_layer >= 2 { u8::MAX } else { out.max_layer + 1 };
                out.last_drop = Some(now);
            }
        }
        LinePut::Full => {
            out.last_drop = Some(now);
            forward.link.video_blocked = true;
            if packet.layer > 0 {
                out.max_layer = packet.layer - 1;
            } else {
                out.broken = true;
                ask_client_key(&state.seats, source, packet.screen, &mut out.key_ask, now);
            }
        }
        LinePut::Closed => {
            forward.videos.remove(stream);
        }
    }
}
