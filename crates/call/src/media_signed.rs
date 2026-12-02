/// What every forwarded packet's and frame's signature of the app whose software id is
/// `software` is over first: `<software> call media 1\n`. Made once per hub.
pub(crate) fn media_context(software: &str) -> Vec<u8> {
    format!("{software} call media 1\n").into_bytes()
}

/// The bytes a forwarded packet's or frame's signature is over: what it is for (`context`), its
/// header and its sealed body.
pub(crate) fn media_signed(context: &[u8], header: &[u8; 12], sealed: &[u8]) -> Vec<u8> {
    let mut signed = Vec::with_capacity(context.len() + header.len() + sealed.len());
    signed.extend_from_slice(context);
    signed.extend_from_slice(header);
    signed.extend_from_slice(sealed);
    signed
}
