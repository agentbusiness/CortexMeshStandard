/// The bytes a carried session's signatures and keys are made over, for the app whose software id
/// is `software`: each part behind its length, so no two lists of parts read the same.
pub(super) fn carry_statement(software: &str, parts: &[&str]) -> Vec<u8> {
    let mut bytes = format!("{software} call carry 1\n").into_bytes();
    for part in parts {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    bytes
}
