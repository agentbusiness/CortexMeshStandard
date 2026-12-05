//! Measurements of camera delivery, grouped by the profile that produced them within a closed
//! reporting window. Only aggregate counters and profile dimensions travel to a collector.

use serde::{Deserialize, Serialize};

/// Which end measured the camera.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The sending end.
    Send,
    /// The viewing end.
    Receive,
}

/// What set the sender's target.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Constraint {
    /// Camera capture.
    Source,
    /// Delivery reported by the viewer.
    Viewer,
    /// Transport capacity.
    Mesh,
    /// The configured maximum.
    Ceiling,
}

/// The observed network path.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    /// A direct connection.
    Direct,
    /// A relayed connection.
    Relay,
}

/// The camera codec.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    /// AV1.
    Av1,
    /// HEVC.
    Hevc,
    /// H.264.
    H264,
    /// An unrecognised codec.
    Unknown,
}

/// Samples with the same profile can be summed. An absent measurement stays absent.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct Profile {
    /// End that counted the frames.
    pub direction: Direction,
    /// Whether the room was a one-to-one conversation, when known.
    pub direct_chat: Option<bool>,
    /// Encoded width in pixels.
    pub width: Option<u16>,
    /// Encoded height in pixels.
    pub height: Option<u16>,
    /// Limit reported by the sender.
    pub constraint: Option<Constraint>,
    /// Codec in use.
    pub codec: Option<Codec>,
    /// Observed network path.
    pub path: Option<PathKind>,
    /// Whether the call forwarder was in use.
    pub forwarded: Option<bool>,
    /// Whether the viewer displayed the camera large.
    pub large: Option<bool>,
}

/// One profile in a five-minute window. The standard sender envelope identifies the computer.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CameraRecord {
    /// Identity of this summary for delivery and retry.
    pub event_id: String,
    /// UTC start of the reporting bucket.
    pub bucket_ms: i64,
    /// End of the earliest observation assigned to the bucket.
    pub first_at_ms: i64,
    /// End of the latest observation assigned to the bucket.
    pub last_at_ms: i64,
    /// The dimensions shared by the observations.
    #[serde(flatten)]
    pub profile: Profile,
    /// Additive measurements.
    #[serde(flatten)]
    pub totals: Totals,
}

/// Denominators travel with their numerators so a collector can combine windows and computers.
/// A counter missing from a row decodes to zero.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Totals {
    /// Number of observations.
    pub count: u64,
    /// Total observed stream milliseconds.
    pub sample_ms: u64,
    /// Total encoded payload bytes.
    pub payload_bytes: u64,
    /// Sum of target bitrate multiplied by observed milliseconds.
    pub target_bps_ms: u64,
    /// Observed milliseconds with a known target bitrate.
    pub target_ms: u64,
    /// Frames captured.
    pub captured: u64,
    /// Frames submitted to the encoder.
    pub submitted: u64,
    /// Encoded frames sent or received, according to direction.
    pub frames: u64,
    /// Frames decoded.
    pub decoded: u64,
    /// Frames skipped while the encoder was busy.
    pub encoder_busy_drops: u64,
    /// Other encoder skips.
    pub encoder_other_drops: u64,
    /// Decoder skips.
    pub decoder_skips: u64,
    /// Observed quality increases.
    pub up: u64,
    /// Observed quality decreases.
    pub down: u64,
    /// Sum of reported round-trip times in milliseconds.
    pub rtt_sum_ms: u64,
    /// Observations with measured latency.
    pub rtt_count: u64,
    /// Sum of reported packet loss percentages.
    pub loss_sum_pct: u64,
    /// Observations with measured loss.
    pub loss_count: u64,
}
