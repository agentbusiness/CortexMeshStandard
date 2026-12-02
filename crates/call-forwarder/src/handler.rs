use std::sync::Arc;

use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};

use crate::Forwarder;
use crate::serve_member::serve_member;

/// Takes every connection to the forwarder.
#[derive(Clone)]
pub(crate) struct Handler(pub Arc<Forwarder>);

impl std::fmt::Debug for Handler {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Handler")
    }
}

impl ProtocolHandler for Handler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        serve_member(self.0.clone(), connection).await;
        Ok(())
    }
}
