/// The nonce of line `number` of one direction of a carried session. Each direction has its own
/// key, so a number is never used twice under one.
pub(super) fn carry_nonce(number: u64) -> [u8; 12] {
    let mut nonce = [0_u8; 12];
    nonce[4..].copy_from_slice(&number.to_be_bytes());
    nonce
}
