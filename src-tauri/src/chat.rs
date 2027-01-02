//! In-memory chat sessions over the trusted QUIC control stream.
//!
//! Chat content is deliberately memory-only. The runtime keeps a bounded
//! transcript for the lifetime of the process, while trust and identity stay in
//! the engine. Nothing in this module writes a message body to disk.

#[path = "chat_clipboard.rs"]
mod chat_clipboard;
#[path = "chat_connection.rs"]
mod chat_connection;
#[path = "chat_runtime_api.rs"]
mod chat_runtime_api;
#[path = "chat_send.rs"]
mod chat_send;
#[path = "chat_state.rs"]
mod chat_state;

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;

/// How many times a dial is retried when the peer's address changes underneath
/// it. Two moves in a row are already unusual; a third means something is flapping.
const REDIAL_ATTEMPTS: u32 = 3;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use fluxy_app::Engine;
use fluxy_core::{Identity, TrustEntry, TrustStore};
use fluxy_net::{
    ClipboardShareOffer, ControlSender, ControlSession, InterfaceBinding, PeerSession,
    SessionError, SessionEvent, connect_trusted_bound,
};
use fluxy_sensitive::{SensitivityKind, SensitivityLevel};
use tokio::sync::mpsc;

use crate::clipboard_source::ClipboardSourceMark;
use uuid::Uuid;

use crate::clipboard::{
    ClipboardAckDraft, ClipboardCandidate, ClipboardContent, ClipboardFollowUp, ClipboardState,
    ClipboardWatchCache, ClipboardWatcher, IncomingOffer, IncomingOfferMeta, OutgoingPolicy,
    ShareProvenance, SystemClipboard, TextClipboard,
};
use crate::contract::{
    AppEvent, ChatConversationView, ChatDirection, ChatEvent, ChatMessageState, ChatMessageView,
    ChatSnapshot, ClipboardEvent, ClipboardManualMark, ClipboardReceivePolicy, ClipboardShareView,
    ClipboardSnapshot, EventHub, IpcError, PeerSummary,
};
use crate::notify::Notifier;
use crate::transfer::{TransferRuntime, TransferSession};

const MAX_MESSAGES: usize = 1000;
const MAX_TEXT_BYTES: usize = 32 * 1024;
const MODEL_PREVIEW_CHARS: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OfferDecision {
    Ask,
    Auto,
    Reject {
        code: &'static str,
        message: &'static str,
    },
}

fn decide_offer(policy: ClipboardReceivePolicy, echo: bool, duplicate: bool) -> OfferDecision {
    if echo {
        OfferDecision::Reject {
            code: "echo_suppressed",
            message: "the offer originated on this device",
        }
    } else if duplicate {
        OfferDecision::Reject {
            code: "duplicate_content",
            message: "the same clipboard content was already applied",
        }
    } else {
        match policy {
            ClipboardReceivePolicy::Ask => OfferDecision::Ask,
            ClipboardReceivePolicy::Auto => OfferDecision::Auto,
            ClipboardReceivePolicy::Reject => OfferDecision::Reject {
                code: "policy_reject",
                message: "the receiver policy rejects clipboard offers from this device",
            },
        }
    }
}

/// One incoming clipboard offer, as carried by a session event.
struct IncomingClipboardOffer {
    offer_id: Uuid,
    size_bytes: u64,
    digest: [u8; 32],
    preview: String,
    ttl_ms: u64,
    origin_id: Option<Uuid>,
    raw_preview: String,
    sensitivity: SensitivityLevel,
    sensitivity_kinds: Vec<SensitivityKind>,
    content_redacted: bool,
}

#[derive(Debug, Clone)]
pub struct ChatPeer {
    pub device_id: Uuid,
    pub name: String,
    pub platform: String,
    pub addr: SocketAddr,
}

struct SessionEntry {
    generation: u64,
    connected: bool,
    sender: mpsc::Sender<ChatCommand>,
    peer: ChatPeer,
    control: Mutex<Option<ControlSender>>,
    connection: Mutex<Option<quinn::Connection>>,
    session_id: Mutex<Option<Uuid>>,
    /// The negotiated intersection from the handshake; None until connected.
    capabilities: Option<fluxy_proto::Capabilities>,
}

#[derive(Debug)]
enum ChatCommand {
    Send {
        message_id: Uuid,
        text: String,
    },
    ClipboardOffer {
        offer_id: Uuid,
        size_bytes: u64,
        digest: [u8; 32],
        preview: String,
        raw_preview: String,
        sensitivity: SensitivityLevel,
        sensitivity_kinds: Vec<SensitivityKind>,
        content_redacted: bool,
        ttl_ms: u64,
        origin_id: Uuid,
        hop: u32,
    },
    ClipboardAck {
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: String,
        message: String,
    },
    Close,
}

pub struct ChatRuntime {
    engine: Arc<Mutex<Engine>>,
    hub: Arc<EventHub>,
    messages: Mutex<VecDeque<ChatMessageView>>,
    sessions: Mutex<HashMap<Uuid, SessionEntry>>,
    clipboard: ClipboardState,
    notifier: Arc<Notifier>,
    transfer: Mutex<Option<Arc<TransferRuntime>>>,
    /// Asks the discovery layer where a peer answers right now. A session entry
    /// outlives the connection it was made for, so without this a recreated
    /// session inherits the address it was first created with and dials a port
    /// the peer left long ago.
    address_book: Mutex<Option<PeerResolver>>,
    /// The interface the listener is bound to; outbound dials are pinned to
    /// the same adapter or a manual Wi-Fi choice never reaches the peer.
    outbound_binding: Mutex<Option<InterfaceBinding>>,
    next_generation: AtomicU64,
}

/// Returns a peer discovery currently knows about.
///
/// It carries the name and platform as well as the address because a cold start
/// has no session to copy them from: sending right after a share used to fail
/// with `peer_offline` purely because the session table was still empty.
pub type PeerResolver = Arc<dyn Fn(Uuid) -> Option<ChatPeer> + Send + Sync>;

fn chat_error(code: &str, code_number: u16, message: &str, retryable: bool) -> IpcError {
    IpcError {
        code: code.into(),
        code_number,
        message: message.into(),
        retryable,
    }
}

fn session_error_code(error: &SessionError) -> &'static str {
    match error {
        SessionError::TextTooLarge(_) => "message_too_large",
        SessionError::Closed => "session_closed",
        SessionError::Timeout => "send_timeout",
        SessionError::Transport(_) => "transport",
        SessionError::Handshake(_) => "handshake",
        _ => "send_failed",
    }
}

fn preview(text: &str) -> String {
    text.chars().take(MODEL_PREVIEW_CHARS).collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
