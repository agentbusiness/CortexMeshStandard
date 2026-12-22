use super::{Calls, ControlLine};

/// `line` as it leaves for another computer. One that says who this computer is in the call for
/// leaves with this computer's statements that it speaks for them, read at this moment: the other
/// computer checks it as it checked the hello. When they cannot be read the line leaves without
/// them, and the other computer refuses it if it names anyone.
pub(super) async fn with_proofs(calls: &Calls, room: &str, line: ControlLine) -> ControlLine {
    let ControlLine::Participants { participants, decodes, companions, .. } = line else { return line };
    let proofs = match calls.rooms.proofs(room.to_string()).await {
        Ok(proofs) => proofs,
        Err(error) => {
            tracing::warn!(%error, "this computer's participants could not be shown for a call");
            Vec::new()
        }
    };
    ControlLine::Participants { participants, proofs, decodes, companions }
}
