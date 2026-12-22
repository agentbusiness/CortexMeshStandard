use std::time::{Duration, Instant};

use super::{
    HubState, KEY_ASK_FIRST, KeyAsk, LineHandle, LinePut, SCREEN, SenderKey, Source, VIDEO, VideoOut, VideoPacket, ask_client_key, client_video, line_put, new_line, place_of, sender_index,
    video_to_forwarder, write_video,
};
use bytes::Bytes;

/// How long a peer must take every frame before it is sent one more temporal layer.
const RAISE_AFTER: Duration = Duration::from_secs(4);

/// One encoded video frame of a client, `[layer][key][timestamp u64 LE][config length u16
/// LE][config json][frame]`, of its camera, of its shared screen or of its companion: to the other clients here, and to
/// every other computer in the call on that participant's stream of it. A computer that is behind is
/// sent fewer temporal layers; one where much waits is sent no picture until the voice is on time
/// again (`pace_links`). After a base-layer frame that could not be sent, nothing more
/// of that group is (it could not be decoded) and the client is asked for a key frame
/// (`ask_client_key`); a key frame always goes in, ahead of whatever of the old group still waits
/// (`line_put`). A camera that
/// a computer shows on none of its clients large goes to it in its base layer alone, at a fraction
/// of the frame rate and the bits, once that computer said what it shows large
/// (`ControlLine::Large`). A companion goes whole to everyone, as a shared screen does. The computers reached through the forwarder get it from there, sealed
/// (`video_to_forwarder`), whole when any of them shows it large.
pub(super) fn seat_video(state: &mut HubState, source: &Source, frame: Bytes, screen: bool) {
    if frame.len() < 12 || state.seats.get(&source.who).is_none_or(|seat| source.companion && seat.companion.is_none()) {
        return;
    }
    let layer = frame[0];
    let key = frame[1] != 0;
    let timestamp = u64::from_le_bytes(frame[2..10].try_into().unwrap_or_default());
    let config_len = usize::from(u16::from_le_bytes([frame[10], frame[11]]));
    if frame.len() < 12 + config_len {
        return;
    }
    let config = (config_len > 0).then(|| frame.slice(12..12 + config_len));
    let chunk = frame.slice(12 + config_len..);

    if let Some(index) = sender_index(state, SenderKey::Here(source.clone())) {
        let message = client_video(if screen { SCREEN } else { VIDEO }, index, key, timestamp, config.as_deref(), &chunk);
        for (other, seat) in &state.seats {
            if *other != source.who {
                let _ = seat.out.try_send(message.clone());
            }
        }
    }
    let Some(place) = place_of(&state.participants, &state.companions, source) else { return };
    let packet = VideoPacket { index: place, key, layer, timestamp, config, chunk, screen };
    let who = source.who.as_str();
    let stream = match (screen, source.companion) {
        (true, _) => format!("{who}|screen"),
        (false, true) => format!("{who}|companion"),
        (false, false) => who.to_string(),
    };
    let whole = screen || source.companion;
    let now = Instant::now();
    for peer in state.peers.values_mut().filter(|peer| !peer.forwarded) {
        // One the forwarder carries has no path of its own: it is reached once its keys came.
        let Some(connection) = peer.way.direct().cloned() else { continue };
        if peer.link.pace.stopped() {
            continue;
        }
        let small = !whole && peer.large_wanted.as_ref().is_some_and(|large| !large.contains(who));
        let top = if small { 0 } else { u8::MAX };
        let out = peer.videos.entry(stream.clone()).or_insert_with(|| {
            let line = new_line();
            tokio::spawn(write_video(connection, line.clone()));
            VideoOut { line: LineHandle(line), key_ask: KeyAsk { at: None, wait: KEY_ASK_FIRST }, max_layer: u8::MAX, last_drop: None, broken: false }
        });
        if layer > out.max_layer.min(top) {
            continue;
        }
        if out.broken {
            if !key {
                continue;
            }
            out.broken = false;
        }
        match line_put(&out.line.0, packet.clone(), key) {
            LinePut::Taken => {
                if out.max_layer != u8::MAX && out.last_drop.is_some_and(|dropped| now.duration_since(dropped) >= RAISE_AFTER) {
                    out.max_layer = if out.max_layer >= 2 { u8::MAX } else { out.max_layer + 1 };
                    out.last_drop = Some(now);
                }
            }
            LinePut::Full => {
                out.last_drop = Some(now);
                peer.link.video_blocked = true;
                if layer > 0 {
                    out.max_layer = layer - 1;
                } else {
                    out.broken = true;
                    ask_client_key(&state.seats, source, screen, &mut out.key_ask, now);
                }
            }
            LinePut::Closed => {
                peer.videos.remove(&stream);
            }
        }
    }
    let forwarded_small = !whole && state.peers.values().filter(|peer| peer.forwarded).all(|peer| peer.large_wanted.as_ref().is_some_and(|large| !large.contains(who)));
    video_to_forwarder(state, source, &stream, &packet, forwarded_small);
}
