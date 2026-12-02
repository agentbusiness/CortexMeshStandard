// libopus is reached through its C interface; each unsafe use below states why it holds.
#![allow(unsafe_code)]

use opusic_c::sys;

use super::FRAME_SAMPLES;

/// One participant's voice arriving from another computer: an Opus decoder, a decoder of the Deep
/// Redundancy each packet carries, and the last redundancy read. A gap is
/// rebuilt oldest frame first from the next packet's redundancy, and concealed where the redundancy does not reach back.
pub(super) struct Voice {
    decoder: *mut sys::OpusDecoder,
    redundancy: *mut sys::OpusDREDDecoder,
    parsed: *mut sys::OpusDRED,
}

// The three states belong to this value alone and are only used through `&mut self`.
unsafe impl Send for Voice {}

impl Voice {
    /// A new voice; `None` when libopus cannot make one.
    pub(super) fn new() -> Option<Voice> {
        let mut error = 0;
        // SAFETY: plain constructors of libopus; each result is checked before it is kept.
        unsafe {
            let decoder = sys::opus_decoder_create(48_000, 1, &mut error);
            if decoder.is_null() || error != 0 {
                return None;
            }
            let redundancy = sys::opus_dred_decoder_create(&mut error);
            if redundancy.is_null() || error != 0 {
                sys::opus_decoder_destroy(decoder);
                return None;
            }
            let parsed = sys::opus_dred_alloc(&mut error);
            if parsed.is_null() || error != 0 {
                sys::opus_dred_decoder_destroy(redundancy);
                sys::opus_decoder_destroy(decoder);
                return None;
            }
            Some(Voice { decoder, redundancy, parsed })
        }
    }

    /// One packet as 20 ms of PCM; `None` for a packet libopus refuses.
    pub(super) fn decode(&mut self, packet: &[u8]) -> Option<Vec<i16>> {
        let mut pcm = vec![0i16; FRAME_SAMPLES];
        // SAFETY: the decoder is alive, `pcm` holds `FRAME_SAMPLES` samples.
        let decoded = unsafe { sys::opus_decode(self.decoder, packet.as_ptr(), packet.len() as i32, pcm.as_mut_ptr(), FRAME_SAMPLES as i32, 0) };
        (decoded > 0).then_some(pcm)
    }

    /// 20 ms in place of a packet that never came, from what the decoder heard last.
    fn conceal(&mut self) -> Vec<i16> {
        let mut pcm = vec![0i16; FRAME_SAMPLES];
        // SAFETY: a null packet asks libopus to conceal one frame.
        unsafe { sys::opus_decode(self.decoder, std::ptr::null(), 0, pcm.as_mut_ptr(), FRAME_SAMPLES as i32, 0) };
        pcm
    }

    /// The `missing` frames before `packet`, oldest first: from its redundancy where it reaches
    /// back that far, concealed where it does not.
    pub(super) fn recover(&mut self, missing: usize, packet: &[u8]) -> Vec<Vec<i16>> {
        let mut end = 0;
        // SAFETY: the redundancy decoder and the parsed state are alive; the packet is read only.
        let available = unsafe { sys::opus_dred_parse(self.redundancy, self.parsed, packet.as_ptr(), packet.len() as i32, 48_000, 48_000, &mut end, 0) };
        let mut frames = Vec::with_capacity(missing);
        for back in (1..=missing).rev() {
            let offset = (back * FRAME_SAMPLES) as i32;
            if available > 0 && offset <= available - end {
                let mut pcm = vec![0i16; FRAME_SAMPLES];
                // SAFETY: `parsed` was filled from `packet` just above; `pcm` holds one frame.
                let decoded = unsafe { sys::opus_decoder_dred_decode(self.decoder, self.parsed, offset, pcm.as_mut_ptr(), FRAME_SAMPLES as i32) };
                if decoded > 0 {
                    frames.push(pcm);
                    continue;
                }
            }
            frames.push(self.conceal());
        }
        frames
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: each was made in `new` and is freed once, here.
        unsafe {
            sys::opus_dred_free(self.parsed);
            sys::opus_dred_decoder_destroy(self.redundancy);
            sys::opus_decoder_destroy(self.decoder);
        }
    }
}
