//! A member's live connection (`cortex/live/1`): a connection of its own between two apps of the
//! network, admitted like the frame's (members only), whose streams and datagrams are the app's
//! to use as it wants (a call's voice and video, for one). [`crate::Mesh::dial_live`] dials one;
//! [`crate::Host::serve_live`] takes one a member dialed. The types are the connection's own, given
//! their public home here so an app never names the transport library.

pub use iroh::endpoint::{Connection, ReadError, RecvStream, SendStream, WriteError};
