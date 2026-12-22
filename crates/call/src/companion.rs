//! Companions: a second voice and picture a client sends beside its own
//! (`docs/calls.md`, *A companion*).
//!
//! A companion is nobody of its own: it is always some participant's, sent by the client of that
//! participant and gone with it. It has a place in its computer's list of participants, so its
//! voice and its pictures travel as anyone's. In the list that place has an empty name, and
//! `companions` says whose it is: a build before it passes by what comes from a place with no name.

use serde::{Deserialize, Serialize};

/// One sender of voice and pictures: a participant, or the companion of one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Source {
    pub who: String,
    pub companion: bool,
}

/// The place of a companion in a computer's list of participants, and whose it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CompanionPlace {
    pub place: usize,
    #[serde(rename = "email")]
    pub of: String,
}

/// Who sends from `place` of a computer.
pub(super) fn source_at(participants: &[String], companions: &[CompanionPlace], place: u8) -> Option<Source> {
    let place = usize::from(place);
    if let Some(who) = participants.get(place).filter(|who| !who.is_empty()) {
        return Some(Source { who: who.clone(), companion: false });
    }
    companions.iter().find(|companion| companion.place == place).map(|companion| Source { who: companion.of.clone(), companion: true })
}

/// The place `source` sends from on its computer.
pub(super) fn place_of(participants: &[String], companions: &[CompanionPlace], source: &Source) -> Option<u8> {
    let place = if source.companion {
        companions.iter().find(|companion| companion.of == source.who).map(|companion| companion.place)
    } else {
        participants.iter().position(|participant| *participant == source.who)
    };
    place.and_then(|place| u8::try_from(place).ok())
}

/// The companions another computer said beside its checked `participants`: each only of someone
/// who is one of them, one for each, and never at a place that is someone's.
pub(super) fn checked_companions(participants: &[String], companions: Vec<CompanionPlace>) -> Vec<CompanionPlace> {
    let mut checked: Vec<CompanionPlace> = Vec::with_capacity(companions.len().min(participants.len()));
    for companion in companions {
        let named = !companion.of.is_empty() && participants.contains(&companion.of);
        let free = participants.get(companion.place).is_none_or(String::is_empty);
        if named && free && !checked.iter().any(|other| other.of == companion.of || other.place == companion.place) {
            checked.push(companion);
        }
    }
    checked
}
