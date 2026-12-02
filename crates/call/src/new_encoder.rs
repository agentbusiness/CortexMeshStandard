use opusic_c::{Application, Bitrate, Channels, Encoder, SampleRate};

use super::{DRED_FRAMES, EXPECTED_LOSS, OPUS_BITRATE};

/// The encoder of one participant's voice: 48 kHz mono speech at 64 kbit/s, every packet carrying a
/// second of Deep Redundancy.
pub(super) fn new_encoder() -> Result<Encoder, String> {
    let mut encoder = Encoder::new(Channels::Mono, SampleRate::Hz48000, Application::Voip).map_err(|error| format!("{error:?}"))?;
    encoder.set_bitrate(Bitrate::Value(OPUS_BITRATE)).map_err(|error| format!("{error:?}"))?;
    encoder.set_packet_loss(EXPECTED_LOSS).map_err(|error| format!("{error:?}"))?;
    encoder.set_dred_duration(DRED_FRAMES).map_err(|error| format!("{error:?}"))?;
    Ok(encoder)
}
