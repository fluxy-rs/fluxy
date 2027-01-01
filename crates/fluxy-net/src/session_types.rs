//! Public session constants, configuration and event/error types.

use std::time::Duration;

use fluxy_proto::ProtoError;
use fluxy_sensitive::{SensitivityKind, SensitivityLevel};
use thiserror::Error;
use uuid::Uuid;

use super::session_messages::BatchEntryWire;
use crate::handshake::{HandshakeError, PeerSession};
use crate::transport::TransportError;

/// Default heartbeat interval from the design contract.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);
/// Default half-open detection threshold.
// Six missed heartbeats (10 s interval), not one: a phone that pauses its
// timers for a moment (screen off, WebView throttled) should not lose the
// session over a single late ping.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Maximum UTF-8 bytes in one ChatText message.
pub const MAX_TEXT_BYTES: usize = 32 * 1024;
/// Maximum UTF-8 bytes in one clipboard text message.
pub const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024;
/// An offer may cross at most one forwarder; receivers never relay by default.
pub const MAX_CLIPBOARD_HOP: u32 = 1;
/// Scheduling priority for the session control stream. Bulk chunk data uses its
/// own uni streams at a lower priority, so chat and clipboard frames are not
/// stuck behind a transfer (acceptance T-06).
pub const CONTROL_STREAM_PRIORITY: i32 = 100;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Protocol(#[from] ProtoError),
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error("session is closed")]
    Closed,
    #[error("text is larger than {0} bytes")]
    TextTooLarge(usize),
    #[error("clipboard text is larger than {0} bytes")]
    ClipboardTooLarge(usize),
    #[error("clipboard hop {0} exceeds the maximum")]
    ClipboardHop(u32),
    #[error("peer is not trusted: {0}")]
    Untrusted(String),
    #[error("session timed out")]
    Timeout,
}

impl SessionError {
    pub fn is_retryable(&self) -> bool {
        match self {
            SessionError::Transport(_) | SessionError::Timeout => true,
            SessionError::Handshake(error) => matches!(
                error,
                HandshakeError::Transport(_)
                    | HandshakeError::Timeout
                    | HandshakeError::RateLimited { .. }
            ),
            _ => false,
        }
    }
}

#[derive(Debug)]
pub enum SessionEvent {
    Message {
        message_id: Uuid,
        text: String,
        sequence: u64,
        copy_hint: bool,
    },
    Ack {
        message_id: Uuid,
        delivered: bool,
    },
    ClipboardOffer {
        offer_id: Uuid,
        size_bytes: u64,
        digest: [u8; 32],
        preview: String,
        sequence: u64,
        ttl_ms: u64,
        origin_id: Option<Uuid>,
        hop: u32,
        sensitivity: SensitivityLevel,
        sensitivity_kinds: Vec<SensitivityKind>,
        content_redacted: bool,
        raw_preview: String,
    },
    ClipboardText {
        offer_id: Uuid,
        text: String,
        digest: [u8; 32],
    },
    ClipboardAck {
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: String,
        message: String,
    },
    TransferOffer {
        transfer_id: Uuid,
        file_name: String,
        file_size: u64,
        block_size: u32,
        root_hash: [u8; 32],
        manifest_digest: [u8; 32],
        total_files: u32,
        total_bytes: u64,
        manifest: Vec<u8>,
        batch_id: Option<Uuid>,
        root_name: Option<String>,
        relative_path: Option<String>,
        entries: Vec<BatchEntryWire>,
    },
    TransferAccept {
        transfer_id: Uuid,
    },
    TransferReject {
        transfer_id: Uuid,
        code: String,
        message: String,
    },
    TransferProgress {
        transfer_id: Uuid,
        bytes_done: u64,
        bytes_total: u64,
    },
    TransferComplete {
        transfer_id: Uuid,
    },
    /// The peer already holds this content, so nothing was transferred.
    TransferDuplicate {
        transfer_id: Uuid,
    },
    TransferError {
        transfer_id: Uuid,
        code: String,
        message: String,
        retryable: bool,
    },
    TransferPause {
        transfer_id: Uuid,
    },
    TransferCancel {
        transfer_id: Uuid,
    },
    TransferResume {
        transfer_id: Uuid,
    },
    Disconnected {
        reason: String,
    },
    Reconnected {
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub heartbeat_interval: Duration,
    pub idle_timeout: Duration,
    pub max_control_frame: usize,
    pub max_text_bytes: usize,
    pub max_clipboard_bytes: usize,
    pub seen_limit: usize,
}

impl SessionConfig {
    /// Record the peer's advertised encoded-Envelope limit and clipboard budget.
    /// Text sizes stay semantic limits: the actor checks the encoded frame
    /// against `max_control_frame`, rather than subtracting one guessed
    /// headroom from the payload allowance (a 4096-byte frame limit still fits
    /// a 100-byte message).
    pub fn from_peer(peer: &PeerSession) -> Self {
        let mut config = Self::default();
        let caps = &peer.capabilities;
        if caps.max_control_frame > 0 {
            config.max_control_frame = caps.max_control_frame as usize;
        }
        if caps.clipboard_max_bytes > 0 {
            config.max_clipboard_bytes = config
                .max_clipboard_bytes
                .min(caps.clipboard_max_bytes as usize);
        }
        config
    }
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            heartbeat_interval: HEARTBEAT_INTERVAL,
            idle_timeout: IDLE_TIMEOUT,
            max_control_frame: fluxy_proto::MAX_CONTROL_FRAME,
            max_text_bytes: MAX_TEXT_BYTES,
            max_clipboard_bytes: MAX_CLIPBOARD_BYTES,
            seen_limit: 1024,
        }
    }
}
