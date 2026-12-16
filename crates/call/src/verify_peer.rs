use serde_json::Value;

use super::Calls;

/// Whether the computer `node` may be in the call of `room` for the participants it names: it
/// names at least one, each is a member of the room now, and `node` proved it speaks for each
/// (its statements, judged by the app now). `node` is the computer the mesh connection
/// authenticated.
pub(super) async fn verify_peer(calls: &Calls, node: &str, room: &str, participants: &[String], proofs: &[Value]) -> bool {
    let named: Vec<&String> = participants.iter().filter(|who| !who.is_empty()).collect();
    let short = &node[..node.len().min(10)];
    if named.is_empty() {
        tracing::info!(node = short, room, "a computer in a call named nobody yet; it is asked again");
        return false;
    }
    let proven = match calls.rooms.proven(room.to_string(), node.to_string(), proofs.to_vec()).await {
        Ok(proven) => proven,
        Err(error) => {
            tracing::warn!(%error, "a computer in a call could not be checked");
            return false;
        }
    };
    let members = match calls.rooms.members(room.to_string()).await {
        Ok(members) => members,
        Err(error) => {
            tracing::warn!(node = short, room, %error, "a computer in a call was refused: the room's members could not be read here");
            return false;
        }
    };
    let not_members = named.iter().filter(|who| !members.contains(**who)).count();
    let not_proven = named.iter().filter(|who| !proven.contains(**who)).count();
    if not_members > 0 || not_proven > 0 {
        tracing::warn!(
            node = short,
            room,
            named = named.len(),
            not_members,
            not_proven,
            "a computer in a call was refused: it names participants who are not members here, or it did not prove it speaks for them"
        );
        return false;
    }
    true
}
