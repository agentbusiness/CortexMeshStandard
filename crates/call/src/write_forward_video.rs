use std::sync::Arc;

use cortex_mesh::live::{Connection, SendStream};

use super::{ForwardPacket, LineNext, VideoLine, line_take, write_fresh};

/// Writes one participant's sealed video (their camera, or their shared screen) to the forwarder:
/// each key frame opens a new stream (the old one is reset), headed `[kind][place]`; each frame
/// follows as `[length u32 BE][layer][key][counter u64 BE][sealed][signature]`. A frame with no
/// stream to go on waits for the next key frame. A key frame put in the line while a write of the
/// old group is still under way ends that write at once (`write_fresh`).
pub(super) async fn write_forward_video(connection: Connection, line: Arc<VideoLine<ForwardPacket>>) {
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
            match write_fresh(&mut opened, &[packet.kind, packet.place], &line, group).await {
                Some(true) => stream = Some(opened),
                Some(false) => continue,
                None => {
                    let _ = opened.reset(0u32.into());
                    continue;
                }
            }
        }
        let Some(open) = stream.as_mut() else { continue };
        match write_fresh(open, &packet.record, &line, group).await {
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
