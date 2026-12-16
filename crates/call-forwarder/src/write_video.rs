use std::sync::Arc;

use bytes::{BufMut, BytesMut};
use iroh::endpoint::{Connection, SendStream};

use cortex_call::{LineNext, VideoLine, line_take, write_fresh};

use crate::Frame;

/// Writes one sender's video to one computer: each key frame opens a new stream (the old one is
/// reset, its frames are of no use any more), headed `[kind][sender u16][place]`; each frame
/// follows as it came. A frame with no stream to go on waits for the next key frame. A key frame
/// put in the line while a write of the old group is still under way ends that write at once
/// (`write_fresh`): a slow computer never has the new picture wait behind the old one.
pub(crate) async fn write_video(connection: Connection, kind: u8, slot: u16, place: u8, line: Arc<VideoLine<Frame>>) {
    let mut stream: Option<SendStream> = None;
    let mut group = 0;
    while let Some(next) = line_take(&line).await {
        let LineNext::Frame(frame, at) = next else {
            if let Some(mut old) = stream.take() {
                let _ = old.reset(0u32.into());
            }
            continue;
        };
        if frame.key {
            if let Some(mut old) = stream.take() {
                let _ = old.reset(0u32.into());
            }
            group = at;
            let Ok(mut opened) = connection.open_uni().await else { break };
            let mut head = BytesMut::with_capacity(4);
            head.put_u8(kind);
            head.put_u16(slot);
            head.put_u8(place);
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
        match write_fresh(open, &frame.record, &line, group).await {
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
