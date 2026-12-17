use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use cortex_call::Joined;

use crate::serve_member::serve_joined;
use crate::{Forwarder, LONGEST_ROOM};

/// The forwarder inside an app: a member of the mesh that hands on the calls of the others, with no
/// program, port or key of its own. The mesh lets in its members only.
#[derive(Clone)]
pub struct Forwarding(Arc<Forwarder>);

impl Default for Forwarding {
    fn default() -> Self {
        Self(Arc::new(Forwarder { allow: None, rooms: Mutex::new(HashMap::new()) }))
    }
}

impl Forwarding {
    /// Serves one computer that joined a call's forwarding here (`cortex_call::Rooms::forward`) until
    /// its connection ends.
    pub async fn serve(&self, joined: Joined) {
        if joined.room.is_empty() || joined.room.len() > LONGEST_ROOM {
            joined.connection.close(5u32.into(), b"no room");
            return;
        }
        serve_joined(&self.0, joined).await;
    }
}
