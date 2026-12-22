use std::collections::BTreeMap;

use super::{SeatState, Source, ask_key};

/// Every client here is asked for a key frame of all it sends: its camera, its shared screen and
/// its companion.
pub(super) fn ask_every_key(seats: &BTreeMap<String, SeatState>) {
    for (who, seat) in seats {
        let own = Source { who: who.clone(), companion: false };
        ask_key(seats, &own, false);
        ask_key(seats, &own, true);
        if seat.companion.is_some() {
            ask_key(seats, &Source { companion: true, ..own }, false);
        }
    }
}
