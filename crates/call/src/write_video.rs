use std::sync::Arc;

use bytes::{BufMut, BytesMut};
use cortex_mesh::live::{Connection, SendStream};

use super::{LineNext, VideoLine, VideoPacket, line_take, write_fresh};

/// Writes one participant's video (their camera, or their shared screen) to one peer: each key frame
/// opens a new stream (the old one is reset, its frames are of no use any more), headed
/// `[length u16 BE][json {index, config, screen}]`; each
/// frame follows as `[length u32 BE][layer][key][timestamp u64 BE][frame]`. A frame with no stream
/// to go on waits for the next key frame. A key frame put in the line while a write of the old
/// group is still under way ends that write at once (`write_fresh`): a slow path never has the
/// new picture wait behind the old one.
pub(super) async fn write_video(connection: Connection, line: Arc<VideoLine<VideoPacket>>) {
    let mut stream: Option<SendStream> = None;
    let mut group = 0;
    while let Some(next) = line_take(&line).await {
        let LineNext::Frame(packet, at) = next else {
            if let Some(mut old) = stream.take() {
                let _ = old.reset(0u32.into());
            }
            continue;
        };
        if packet.key {
            if let Some(mut old) = stream.take() {
                let _ = old.reset(0u32.into());
            }
            group = at;
            let Ok(mut opened) = connection.open_uni().await else { break };
            let config = packet.config.as_deref().and_then(|config| std::str::from_utf8(config).ok()).unwrap_or("null");
            let header = format!("{{\"index\":{},\"config\":{},\"screen\":{}}}", packet.index, config, packet.screen);
            let mut head = BytesMut::with_capacity(2 + header.len());
            head.put_u16(header.len() as u16);
            head.put_slice(header.as_bytes());
            match write_fresh(&mut opened, &head, &line, group).await {
                Some(true) => stream = Some(opened),
                Some(false) => continue,
                None => {
                    let _ = opened.reset(0u32.into());
                    continue;
                }
            }
        }
        let Some(open) = stream.as_mut() else { continue };
        let mut frame = BytesMut::with_capacity(14 + packet.chunk.len());
        frame.put_u32(packet.chunk.len() as u32);
        frame.put_u8(packet.layer);
        frame.put_u8(u8::from(packet.key));
        frame.put_u64(packet.timestamp);
        frame.put_slice(&packet.chunk);
        match write_fresh(open, &frame, &line, group).await {
            Some(true) => {}
            Some(false) => stream = None,
            None => {
                if let Some(mut old) = stream.take() {
                    let _ = old.reset(0u32.into());
                }
            }
        }
    }
    line.close();
    if let Some(mut open) = stream {
        let _ = open.reset(0u32.into());
    }
}
