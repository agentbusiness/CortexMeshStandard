//! Who is signed in on the app now, as the app says (`set`): every error grouped while they are
//! carries them (`ErrorRecord::people`), and every delivery names the first as its sender's
//! person (`Sender::person`). Empty until the app says, and for an app nobody signs in to.

use cortex_protocol::contracts::chat::PersonRef;
use std::sync::RwLock;

static SIGNED_IN: RwLock<Vec<PersonRef>> = RwLock::new(Vec::new());

/// The people signed in on the app now; replaces what was said before.
pub fn set(people: Vec<PersonRef>) {
    if let Ok(mut held) = SIGNED_IN.write() {
        *held = people;
    }
}

/// The people signed in now.
pub fn now() -> Vec<PersonRef> {
    SIGNED_IN.read().map(|held| held.clone()).unwrap_or_default()
}

/// Add the emails of the people signed in now to `into`, each once.
pub(crate) fn merge_into(into: &mut Vec<String>) {
    let Ok(held) = SIGNED_IN.read() else { return };
    for person in held.iter() {
        if !into.contains(&person.email) {
            into.push(person.email.clone());
        }
    }
}
