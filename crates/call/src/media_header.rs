/// What stands in the clear in front of a sealed packet or frame, and is sealed and signed with
/// it: `[kind][place][layer][key][counter u64 BE]`. A counter is used once under one key, so the
/// header is also what the sealing is numbered by.
pub(super) fn media_header(kind: u8, place: u8, layer: u8, key: bool, counter: u64) -> [u8; 12] {
    let mut header = [0_u8; 12];
    header[0] = kind;
    header[1] = place;
    header[2] = layer;
    header[3] = u8::from(key);
    header[4..].copy_from_slice(&counter.to_be_bytes());
    header
}
