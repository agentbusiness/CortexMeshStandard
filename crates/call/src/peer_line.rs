use super::{Calls, ControlLine, HubCommand, Source, verify_peer};

/// What the hub is told of one control line of the computer `node`; `None` for a line that says
/// nothing after the hello.
///
/// A line that says who the computer is in the call for now is checked exactly as its hello was
/// (`verify_peer`): every participant it names is a member of the room now and the computer is
/// proven to speak for each, by the statements the line itself carries. `Err` when it fails the
/// check: the way to that computer is then closed, as a failed hello closes it, so the
/// participants a computer speaks for are never more than it has proved. A line that names nobody
/// claims nothing and passes.
pub(super) async fn peer_line(calls: &Calls, room: &str, node: &str, generation: u64, line: ControlLine) -> Result<Option<HubCommand>, ()> {
    let node = node.to_string();
    Ok(Some(match line {
        ControlLine::Participants { participants, proofs, decodes, companions } => {
            let names_someone = participants.iter().any(|who| !who.is_empty());
            if names_someone && !verify_peer(calls, &node, room, &participants, &proofs).await {
                return Err(());
            }
            HubCommand::PeerPeople { node, generation, participants, companions, decodes }
        }
        ControlLine::Keyframe { who, screen, companion } => HubCommand::PeerKeyframe { node, source: Source { who, companion }, screen },
        ControlLine::Key { seal, sign } => HubCommand::PeerKey { node, generation, seal, sign },
        ControlLine::KeyAgain => HubCommand::PeerKeyAgain { node, generation },
        ControlLine::Large { participants } => HubCommand::PeerLarge { node, generation, participants },
        ControlLine::Hello { .. } | ControlLine::Join { .. } => return Ok(None),
        line @ (ControlLine::Control { .. } | ControlLine::ControlState { .. } | ControlLine::Input { .. } | ControlLine::Signal { .. }) => HubCommand::PeerControl { node, generation, line },
    }))
}
