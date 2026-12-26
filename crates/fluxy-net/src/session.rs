//! Multiplexed control session: chat, application ACKs, heartbeat, and
//! idle detection over one bidirectional QUIC stream.

#[path = "session_retry.rs"]
mod session_retry;
pub use session_retry::{Backoff, client_bind_address};
#[path = "session_messages.rs"]
mod session_messages;
pub use session_messages::{
    BatchEntryWire, ClipboardShareOffer, TransferMessage, TransferOfferDraft,
};
#[path = "session_types.rs"]
mod session_types;
pub use session_types::*;
#[path = "session_transfer.rs"]
mod session_transfer;
use session_transfer::encode_transfer;
#[path = "session_persistent.rs"]
mod session_persistent;
pub use session_persistent::PersistentSession;
#[path = "session_envelope.rs"]
mod session_envelope;
use session_envelope::{StopReason, handle_envelope};
#[path = "session_connect.rs"]
mod session_connect;
pub use session_connect::{
    accept_session, connect_trusted, connect_trusted_bound, connect_trusted_with_retry,
};
#[path = "session_control.rs"]
mod session_control;
#[path = "session_sender.rs"]
mod session_sender;

use std::collections::{HashSet, VecDeque};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use quinn::{Connection, Endpoint, RecvStream, SendStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval_at, timeout};
use uuid::Uuid;

use fluxy_core::{Identity, TrustStore};
use fluxy_proto::{
    ChatText, ClipboardAck, ClipboardOffer, ClipboardText, Envelope, MessageKind, encode_payload,
};

use crate::handshake::{self, PairingLimiter, PeerSession, make_envelope};
use crate::interface::InterfaceBinding;
use crate::transport::{
    TransportError, client_endpoint_bound, connect, read_envelope, write_envelope,
};

#[path = "session_actor.rs"]
mod session_actor;
use session_actor::{Command, actor_loop, read_loop};

pub struct ControlSession {
    peer: PeerSession,
    connection: Connection,
    commands: mpsc::Sender<Command>,
    events: mpsc::Receiver<SessionEvent>,
    task: JoinHandle<()>,
    _endpoint: Option<Endpoint>,
}

/// A cloneable write handle for an open control stream. It lets a caller send
/// while another task owns `ControlSession::next_event`.
#[derive(Clone)]
pub struct ControlSender {
    commands: mpsc::Sender<Command>,
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
