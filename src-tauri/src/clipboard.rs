//! System clipboard access and the in-memory clipboard sharing state.
//!
//! Clipboard text is never persisted. An offer carries a preview (the first
//! 160 characters, unredacted, so a short value is present in full), a
//! size, and a BLAKE3 digest; the full text is transmitted only after the
//! receiver explicitly accepts. Incoming text is verified against the offer
//! digest before it can be written to the OS clipboard.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use fluxy_sensitive::{
    CustomRule, SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport, apply_masks,
    classify_with_options,
};

use crate::clipboard_source::ClipboardSourceMark;
use crate::contract::{
    ClipboardDirection, ClipboardEvent, ClipboardManualMark, ClipboardSensitivity,
    ClipboardSensitivityKind, ClipboardShareState, ClipboardShareView, ClipboardSnapshot, IpcError,
};

#[path = "clipboard_exchange.rs"]
mod clipboard_exchange;
#[path = "clipboard_manual.rs"]
mod clipboard_manual;
#[path = "clipboard_offers.rs"]
mod clipboard_offers;
#[path = "clipboard_self_written.rs"]
mod clipboard_self_written;

use self::clipboard_self_written::{
    SelfWritten, abandon_self_written_in, is_timeout_error, settle_self_written_in,
};

pub use clipboard_manual::ShareProvenance;
pub(crate) use clipboard_manual::mark_unavailable;

const MAX_SHARES: usize = 64;
const MAX_PENDING_OFFERS: usize = 32;
const OFFER_TTL_MS: i64 = 120_000;
const MIN_OFFER_TTL_MS: i64 = 5_000;
const MAX_OFFER_TTL_MS: i64 = 600_000;
const MAX_PREVIEW_CHARS: usize = 160;
const RECENT_DIGEST_CAP: usize = 16;
const RECENT_DIGEST_TTL_MS: i64 = 5 * 60 * 1000;
const SELF_WRITTEN_PENDING_CAP: usize = 128;
const CLIPBOARD_OPERATION_TIMEOUT: Duration = Duration::from_secs(3);
/// Bound the queue so a stalled platform clipboard cannot grow with every
/// received chat message. Saturation is reported, not waited for.
const CLIPBOARD_QUEUE_CAPACITY: usize = 32;

#[derive(Debug, Clone, Copy)]
struct RecentDigest {
    digest: [u8; 32],
    at_ms: i64,
    /// Queued writes that have not reported success or failure yet.
    pending: usize,
    /// At least one write of this digest succeeded while this entry lived.
    applied: bool,
}

/// One clipboard read: the plain text plus any sensitive-source marker the
/// copying application left on the platform clipboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardContent {
    pub text: String,
    pub source_mark: ClipboardSourceMark,
}

/// Policy and custom-rule inputs for building an outgoing offer.
pub struct OutgoingPolicy<'a> {
    pub detect: bool,
    pub redact: bool,
    pub high_entropy: bool,
    pub source_mark: ClipboardSourceMark,
    pub rules: &'a [CustomRule],
}

/// Small abstraction so clipboard state can be unit-tested without an X11,
/// Wayland, Windows, or macOS clipboard server.
pub trait TextClipboard: Send + Sync {
    fn read_text(&self) -> Result<String, String>;

    /// Text plus the platform source marker. Backends that cannot observe a
    /// marker (tests, unsupported platforms) keep the text-only default.
    fn read_content(&self) -> Result<ClipboardContent, String> {
        self.read_text().map(|text| ClipboardContent {
            text,
            source_mark: ClipboardSourceMark::None,
        })
    }

    fn write_text(&self, text: &str) -> Result<(), String>;

    /// Queue a write without waiting for the clipboard owner. Chat receipt uses
    /// this so a slow platform clipboard cannot stall the session event loop.
    fn write_text_nowait(&self, text: &str) -> Result<(), String> {
        self.write_text(text)
    }

    /// Like `write_text_nowait`, but tell the caller when the queued write
    /// finishes so a failed write can release the digest claim it reserved.
    fn write_text_nowait_with_callback(
        &self,
        text: &str,
        complete: Box<dyn FnOnce(Result<(), String>) + Send + 'static>,
    ) -> Result<(), String> {
        let result = self.write_text_nowait(text);
        // On Err the caller settles the claim from this return value. Calling
        // the callback as well would settle the same pending write twice.
        if result.is_ok() {
            complete(Ok(()));
        }
        result
    }
}

enum ClipboardRequest {
    Read(mpsc::Sender<Result<String, String>>),
    ReadContent(mpsc::Sender<Result<ClipboardContent, String>>),
    Write(String, mpsc::Sender<Result<(), String>>),
}

/// A dedicated thread owns arboard's platform clipboard. On Linux the
/// clipboard is served by the owning process, so dropping a short-lived
/// arboard handle immediately after writing would make the text disappear.
pub struct SystemClipboard {
    requests: mpsc::SyncSender<ClipboardRequest>,
}

/// Android reads and writes through the mobile plugin, which needs the app
/// handle. It arrives from the setup hook, after the runtime that owns this
/// clipboard already exists, so it is stored once for the whole process.
#[cfg(target_os = "android")]
static MOBILE_APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_app_handle(app: tauri::AppHandle) {
    let _ = MOBILE_APP.set(app);
}

impl SystemClipboard {
    pub fn new() -> Self {
        let (requests, receiver) = mpsc::sync_channel(CLIPBOARD_QUEUE_CAPACITY);
        #[cfg(not(target_os = "android"))]
        let _ = thread::Builder::new()
            .name("fluxy-clipboard".into())
            .spawn(move || run_system_clipboard(receiver));
        #[cfg(target_os = "android")]
        let _ = thread::Builder::new()
            .name("fluxy-clipboard".into())
            .spawn(move || run_mobile_clipboard(receiver));
        Self { requests }
    }

    fn request<T>(
        &self,
        build: impl FnOnce(mpsc::Sender<Result<T, String>>) -> ClipboardRequest,
    ) -> Result<T, String> {
        let (reply, result) = mpsc::channel();
        match self.requests.try_send(build(reply)) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                return Err("the clipboard is busy; try again shortly".into());
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                return Err("clipboard thread is unavailable".to_string());
            }
        }
        result
            .recv_timeout(CLIPBOARD_OPERATION_TIMEOUT)
            .map_err(|_| "clipboard operation timed out".to_string())?
    }
}

impl Default for SystemClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl TextClipboard for SystemClipboard {
    fn read_text(&self) -> Result<String, String> {
        self.request(ClipboardRequest::Read)
    }

    fn read_content(&self) -> Result<ClipboardContent, String> {
        self.request(ClipboardRequest::ReadContent)
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        self.request(|reply| ClipboardRequest::Write(text.to_string(), reply))
    }

    fn write_text_nowait(&self, text: &str) -> Result<(), String> {
        self.write_text_nowait_with_callback(text, Box::new(|_| {}))
    }

    fn write_text_nowait_with_callback(
        &self,
        text: &str,
        complete: Box<dyn FnOnce(Result<(), String>) + Send + 'static>,
    ) -> Result<(), String> {
        let (reply, result) = mpsc::channel();
        match self
            .requests
            .try_send(ClipboardRequest::Write(text.to_string(), reply))
        {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                return Err("the clipboard is busy; try again shortly".into());
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                return Err("clipboard thread is unavailable".to_string());
            }
        }
        // The platform write stays on its dedicated thread; waiting for the
        // reply here would reintroduce the blocking this queue exists to avoid.
        std::thread::spawn(move || {
            let outcome = result
                .recv()
                .unwrap_or_else(|_| Err("clipboard thread is unavailable".into()));
            complete(outcome);
        });
        Ok(())
    }
}

/// Android has no desktop clipboard: the plugin owns it, and this forwards each
/// request there. Until the app handle is installed every request is refused
/// rather than silently succeeding.
#[cfg(target_os = "android")]
fn run_mobile_clipboard(receiver: mpsc::Receiver<ClipboardRequest>) {
    for request in receiver {
        let handle = MOBILE_APP.get().cloned();
        match request {
            ClipboardRequest::Read(reply) => {
                let outcome = match handle {
                    Some(app) => tauri::async_runtime::block_on(read_through_plugin(app))
                        .map(|content| content.text),
                    None => Err(CLIPBOARD_UNAVAILABLE.to_string()),
                };
                let _ = reply.send(outcome);
            }
            ClipboardRequest::ReadContent(reply) => {
                let outcome = match handle {
                    Some(app) => tauri::async_runtime::block_on(read_through_plugin(app)),
                    None => Err(CLIPBOARD_UNAVAILABLE.to_string()),
                };
                let _ = reply.send(outcome);
            }
            ClipboardRequest::Write(text, reply) => {
                let outcome = match handle {
                    Some(app) => tauri::async_runtime::block_on(write_through_plugin(app, text)),
                    None => Err(CLIPBOARD_UNAVAILABLE.to_string()),
                };
                let _ = reply.send(outcome);
            }
        }
    }
}

#[cfg(target_os = "android")]
async fn read_through_plugin(app: tauri::AppHandle) -> Result<ClipboardContent, String> {
    use tauri::Manager;
    let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
    let payload = handle.clipboard_read().await?;
    let source_mark = if payload.sensitive {
        ClipboardSourceMark::AndroidSensitive
    } else {
        ClipboardSourceMark::None
    };
    Ok(ClipboardContent {
        text: payload.text,
        source_mark,
    })
}

#[cfg(target_os = "android")]
async fn write_through_plugin(app: tauri::AppHandle, text: String) -> Result<(), String> {
    use tauri::Manager;
    let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
    handle.clipboard_write(text).await
}

#[cfg(target_os = "android")]
const CLIPBOARD_UNAVAILABLE: &str = "the system clipboard is not available on this platform";

/// Read the desktop clipboard text and its platform marker as one consistent
/// sample. Windows and macOS expose a change counter; without one the text is
/// read again and must be unchanged. A read that the clipboard changes under
/// is retried once and then refused rather than returning a mixed pair.
#[cfg(not(target_os = "android"))]
fn read_desktop_content(clipboard: &mut arboard::Clipboard) -> Result<ClipboardContent, String> {
    for _ in 0..2 {
        let before = clipboard_change_token();
        // Without a platform counter (Linux X11), sample the marker on both
        // sides of the text read so switching between a marked and an unmarked
        // owner of identical text cannot pair the old text with the new mark.
        let mark_before = before
            .is_none()
            .then(crate::clipboard_source::detect_platform_mark);
        let text = clipboard.get_text().map_err(|error| error.to_string())?;
        let source_mark = crate::clipboard_source::detect_platform_mark();
        let after = clipboard_change_token();
        let recheck = if before.is_none() || after.is_none() {
            Some(clipboard.get_text().map_err(|error| error.to_string())?)
        } else {
            None
        };
        if read_was_stable(
            before,
            after,
            mark_before,
            source_mark,
            &text,
            recheck.as_deref(),
        ) {
            return Ok(ClipboardContent { text, source_mark });
        }
    }
    Err("the clipboard changed while it was read".into())
}

/// Whether the text and marker read in one probe still describe one clipboard
/// version. A platform change counter is authoritative when both samples have
/// it; otherwise the marker is sampled on both sides and the text is read
/// again, and both must match.
#[cfg(not(target_os = "android"))]
fn read_was_stable(
    before: Option<u64>,
    after: Option<u64>,
    mark_before: Option<ClipboardSourceMark>,
    mark_after: ClipboardSourceMark,
    text: &str,
    recheck: Option<&str>,
) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before == after,
        _ => recheck == Some(text) && mark_before.is_none_or(|mark| mark == mark_after),
    }
}

#[cfg(not(target_os = "android"))]
fn run_system_clipboard(receiver: mpsc::Receiver<ClipboardRequest>) {
    let mut clipboard: Option<arboard::Clipboard> = None;
    for request in receiver {
        match request {
            ClipboardRequest::Read(reply) => {
                let value = with_clipboard(&mut clipboard, |clipboard| {
                    clipboard.get_text().map_err(|error| error.to_string())
                });
                let _ = reply.send(value);
            }
            ClipboardRequest::ReadContent(reply) => {
                let value = with_clipboard(&mut clipboard, read_desktop_content);
                let _ = reply.send(value);
            }
            ClipboardRequest::Write(text, reply) => {
                let value = with_clipboard(&mut clipboard, |clipboard| {
                    clipboard.set_text(text).map_err(|error| error.to_string())
                });
                let _ = reply.send(value);
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn with_clipboard<T>(
    slot: &mut Option<arboard::Clipboard>,
    operation: impl FnOnce(&mut arboard::Clipboard) -> Result<T, String>,
) -> Result<T, String> {
    if slot.is_none() {
        *slot = Some(
            arboard::Clipboard::new()
                .map_err(|error| format!("clipboard is unavailable: {error}"))?,
        );
    }
    let clipboard = slot.as_mut().expect("clipboard initialized above");
    let result = operation(clipboard);
    if result.is_err() {
        // A failed platform context can remain wedged; recreate it on the next
        // request instead of failing every later clipboard operation.
        *slot = None;
    }
    result
}

#[derive(Debug, Clone)]
pub struct ClipboardOfferDraft {
    pub offer_id: Uuid,
    pub size_bytes: u64,
    pub digest: [u8; 32],
    /// The default, display-safe preview (masked when sensitive).
    pub preview: String,
    /// Raw preview for explicit reveal, when the payload is not redacted and
    /// the preview differs from the masked one.
    pub raw_preview: Option<String>,
    pub sensitivity: SensitivityLevel,
    pub sensitivity_kinds: Vec<SensitivityKind>,
    pub content_redacted: bool,
    pub ttl_ms: u64,
    pub view: ClipboardShareView,
}

/// Sensitivity metadata attached to an incoming offer. The legacy wrapper in
/// clipboard_offers.rs creates the same shape from an old sender's raw preview.
#[derive(Debug, Clone)]
pub struct IncomingOfferMeta {
    pub sensitivity: SensitivityLevel,
    pub sensitivity_kinds: Vec<SensitivityKind>,
    pub raw_preview: Option<String>,
    pub content_redacted: bool,
}

impl Default for IncomingOfferMeta {
    fn default() -> Self {
        Self {
            sensitivity: SensitivityLevel::Unspecified,
            sensitivity_kinds: Vec::new(),
            raw_preview: None,
            content_redacted: false,
        }
    }
}

impl IncomingOfferMeta {
    /// Treat a preview from an older sender (which carries no sensitivity
    /// metadata) as raw input: classify it locally, mask the display preview,
    /// and keep the raw preview for explicit reveal when it differs.
    pub fn classify_legacy_preview(
        preview: &str,
        rules: &[CustomRule],
        high_entropy: bool,
    ) -> (String, Self) {
        let report = classify_with_options(preview, rules, false, high_entropy);
        let masked = apply_masks(preview, &report);
        let sensitive = report.is_sensitive();
        let raw_preview = if sensitive && masked != preview {
            Some(preview.to_string())
        } else {
            None
        };
        (
            masked,
            Self {
                sensitivity: report.level,
                sensitivity_kinds: report.kinds,
                raw_preview,
                content_redacted: false,
            },
        )
    }
}

/// One offer as handed to [`ClipboardState::receive_offer_with_meta`]: the
/// wire fields plus the sender's (or fallback's) sensitivity metadata.
#[derive(Debug, Clone)]
pub struct IncomingOffer {
    pub offer_id: Uuid,
    pub size_bytes: u64,
    pub digest: [u8; 32],
    pub preview: String,
    pub ttl_ms: u64,
    pub meta: IncomingOfferMeta,
}

#[derive(Debug, Clone)]
pub struct ClipboardAckDraft {
    pub offer_id: Uuid,
    pub accepted: bool,
    pub applied: bool,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub enum ClipboardFollowUp {
    SendText {
        offer_id: Uuid,
        text: String,
        digest: [u8; 32],
    },
    SendAck(ClipboardAckDraft),
}

struct PendingIncoming {
    device_id: Uuid,
    digest: [u8; 32],
    size_bytes: u64,
    expires_at_ms: i64,
    accepted: bool,
}

struct PendingOutgoing {
    device_id: Uuid,
    digest: [u8; 32],
    text: String,
}

pub struct ClipboardState {
    backend: Arc<dyn TextClipboard>,
    shares: Mutex<VecDeque<ClipboardShareView>>,
    incoming: Mutex<HashMap<Uuid, PendingIncoming>>,
    outgoing: Mutex<HashMap<Uuid, PendingOutgoing>>,
    recent_applied: Arc<Mutex<VecDeque<RecentDigest>>>,
    /// Digests of text this app wrote (or is attempting to write) to the
    /// clipboard. The auto-send watcher ignores the current digest and any
    /// pending write; the current digest clears when the clipboard moves on,
    /// while pending writes survive mismatches until they settle or land. Kept
    /// apart from `recent_applied` so suppression does not expire while the text
    /// remains, and does not block a deliberate manual share of the same text as
    /// a duplicate.
    self_written: Arc<Mutex<SelfWritten>>,
    /// Serializes marking a self-written digest with enqueueing the platform
    /// write, so sequence order matches the clipboard worker's order.
    write_gate: Mutex<()>,
    /// Where each retained share's sensitivity came from: a platform source
    /// marker on the sending side and/or a local manual mark. Kept beside the
    /// share so the interface does not need new wire fields.
    provenance: Mutex<HashMap<Uuid, ShareProvenance>>,
    /// Session-local manual marks for clipboard values, keyed by digest. A mark
    /// applies to sends of the same text and disappears on restart.
    manual_marks: Mutex<HashMap<[u8; 32], ClipboardManualMark>>,
}

impl ClipboardState {
    pub fn new(backend: Arc<dyn TextClipboard>) -> Self {
        Self {
            backend,
            shares: Mutex::new(VecDeque::new()),
            incoming: Mutex::new(HashMap::new()),
            outgoing: Mutex::new(HashMap::new()),
            recent_applied: Arc::new(Mutex::new(VecDeque::new())),
            self_written: Arc::new(Mutex::new(SelfWritten::default())),
            write_gate: Mutex::new(()),
            provenance: Mutex::new(HashMap::new()),
            manual_marks: Mutex::new(HashMap::new()),
        }
    }

    /// Put text on the local clipboard. Used when a chat message arrives: the
    /// point of sending text between devices is to paste it on the far side.
    pub fn write_local(&self, text: &str) -> Result<(), IpcError> {
        // Remember this digest before the watcher can observe it. Chat text was
        // previously written without recent_applied, so auto-clipboard saw it as
        // a fresh local copy and offered the private message to every trusted
        // device. The claim is released if the write fails.
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        let _gate = self.lock_write_gate();
        let seq = self.begin_self_written(digest);
        self.claim_applied(digest);
        if let Err(error) = self.backend.write_text(text) {
            self.complete_applied(digest, false);
            self.handle_self_written_error(seq, &error);
            return Err(clipboard_error(error));
        }
        self.settle_self_written(seq, digest);
        self.complete_applied(digest, true);
        Ok(())
    }

    /// Put app-generated text on the local clipboard without treating it as
    /// received or recently applied content.
    ///
    /// The rule-export Copy action uses this: the auto-send watcher ignores the
    /// text while it remains on the clipboard, but a deliberate manual share of
    /// the same text is not rejected as a duplicate and the copy does not expire
    /// with the recent-digest cache.
    pub fn write_local_suppressed(&self, text: &str) -> Result<(), IpcError> {
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        let _gate = self.lock_write_gate();
        let seq = self.begin_self_written(digest);
        if let Err(error) = self.backend.write_text(text) {
            self.handle_self_written_error(seq, &error);
            return Err(clipboard_error(error));
        }
        self.settle_self_written(seq, digest);
        Ok(())
    }

    /// Queue the write for the dedicated clipboard thread and return. The
    /// digest is claimed first so the auto-send watcher cannot echo it back.
    pub fn write_local_nowait(&self, text: &str) -> Result<(), IpcError> {
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        let _gate = self.lock_write_gate();
        let seq = self.begin_self_written(digest);
        self.claim_applied(digest);
        let recent = Arc::clone(&self.recent_applied);
        let self_written = Arc::clone(&self.self_written);
        let settled = Arc::new(AtomicBool::new(false));
        let callback_settled = Arc::clone(&settled);
        let complete = Box::new(move |outcome: Result<(), String>| {
            if callback_settled.swap(true, Ordering::SeqCst) {
                return;
            }
            match outcome {
                Ok(()) => {
                    if let Ok(mut recent) = recent.lock() {
                        settle_applied(&mut recent, digest, true);
                    }
                    if let Ok(mut written) = self_written.lock() {
                        settle_self_written_in(&mut written, seq, digest);
                    }
                }
                Err(error) => {
                    if let Ok(mut recent) = recent.lock() {
                        settle_applied(&mut recent, digest, false);
                    }
                    if !is_timeout_error(&error)
                        && let Ok(mut written) = self_written.lock()
                    {
                        abandon_self_written_in(&mut written, seq);
                    }
                }
            }
        });
        if let Err(error) = self.backend.write_text_nowait_with_callback(text, complete) {
            if !settled.swap(true, Ordering::SeqCst) {
                self.complete_applied(digest, false);
            }
            self.handle_self_written_error(seq, &error);
            return Err(clipboard_error(error));
        }
        Ok(())
    }

    pub fn read_local_text(&self) -> Result<String, IpcError> {
        self.backend.read_text().map_err(clipboard_error)
    }

    pub fn read_local_content(&self) -> Result<ClipboardContent, IpcError> {
        self.backend.read_content().map_err(clipboard_error)
    }

    pub fn share(&self, offer_id: Uuid) -> Option<ClipboardShareView> {
        self.find_share(offer_id)
    }

    /// Whether this text was already written to the local clipboard recently.
    /// Used to stop echoes and to prevent re-sending received content.
    pub fn is_recent_applied(&self, digest: &[u8; 32]) -> bool {
        let Ok(mut recent) = self.recent_applied.lock() else {
            return false;
        };
        prune_recent(&mut recent);
        recent.iter().any(|entry| entry.digest == *digest)
    }

    /// Reserve a digest before writing. Identical concurrent writes share one
    /// entry; each one is a pending claim until its own completion settles it.
    fn claim_applied(&self, digest: [u8; 32]) {
        let Ok(mut recent) = self.recent_applied.lock() else {
            return;
        };
        prune_recent(&mut recent);
        if let Some(index) = recent.iter().position(|entry| entry.digest == digest) {
            let mut entry = recent.remove(index).expect("index came from this deque");
            entry.pending += 1;
            entry.at_ms = now_ms();
            recent.push_back(entry);
            return;
        }
        recent.push_back(RecentDigest {
            digest,
            at_ms: now_ms(),
            pending: 1,
            applied: false,
        });
        while recent.len() > RECENT_DIGEST_CAP {
            recent.pop_front();
        }
    }

    fn complete_applied(&self, digest: [u8; 32], success: bool) {
        if let Ok(mut recent) = self.recent_applied.lock() {
            settle_applied(&mut recent, digest, success);
        }
    }

    /// Atomically reserve a digest only when it is not already claimed. Used
    /// by inbound apply, where a repeat is a duplicate rather than another
    /// valid queue of the same text.
    fn try_claim_new_applied(&self, digest: [u8; 32]) -> bool {
        let Ok(mut recent) = self.recent_applied.lock() else {
            return false;
        };
        prune_recent(&mut recent);
        if recent.iter().any(|entry| entry.digest == digest) {
            return false;
        }
        recent.push_back(RecentDigest {
            digest,
            at_ms: now_ms(),
            pending: 1,
            applied: false,
        });
        while recent.len() > RECENT_DIGEST_CAP {
            recent.pop_front();
        }
        true
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        self.expire_stale();
        ClipboardSnapshot {
            shares: self
                .shares
                .lock()
                .map(|shares| shares.iter().cloned().collect())
                .unwrap_or_default(),
        }
    }

    pub fn mark_failed(&self, offer_id: Uuid, code: &str, message: &str) -> ClipboardEvent {
        self.remove_outgoing(offer_id);
        self.mark_share_failed(offer_id, code, message);
        ClipboardEvent::ApplyFailed {
            offer_id: offer_id.to_string(),
            device_id: self
                .find_share(offer_id)
                .map(|share| share.device_id)
                .unwrap_or_default(),
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn revoke(&self, device_id: Uuid) {
        if let Ok(mut shares) = self.shares.lock() {
            let removed: Vec<Uuid> = shares
                .iter()
                .filter(|share| share.device_id == device_id.to_string())
                .filter_map(|share| Uuid::parse_str(&share.offer_id).ok())
                .collect();
            shares.retain(|share| share.device_id != device_id.to_string());
            if let Ok(mut provenance) = self.provenance.lock() {
                for id in removed {
                    provenance.remove(&id);
                }
            }
        }
        if let Ok(mut incoming) = self.incoming.lock() {
            incoming.retain(|_, pending| pending.device_id != device_id);
        }
        if let Ok(mut outgoing) = self.outgoing.lock() {
            outgoing.retain(|_, pending| pending.device_id != device_id);
        }
    }

    /// Clear transient clipboard state for a listener rebind or address-family
    /// change. Manual sensitivity marks belong to the app session and survive.
    pub fn reset_connections(&self) {
        self.reset_clipboard_state();
    }

    /// End the session: clear transient clipboard state and manual marks.
    pub fn reset(&self) {
        self.reset_clipboard_state();
        if let Ok(mut manual) = self.manual_marks.lock() {
            manual.clear();
        }
    }

    fn reset_clipboard_state(&self) {
        if let Ok(mut shares) = self.shares.lock() {
            shares.clear();
        }
        if let Ok(mut incoming) = self.incoming.lock() {
            incoming.clear();
        }
        if let Ok(mut outgoing) = self.outgoing.lock() {
            outgoing.clear();
        }
        if let Ok(mut recent) = self.recent_applied.lock() {
            recent.clear();
        }
        // self_written is deliberately not cleared: a listener rebind must not
        // make auto-send offer app-written text that is still on the clipboard.
        if let Ok(mut provenance) = self.provenance.lock() {
            provenance.clear();
        }
    }

    fn expire_stale(&self) {
        let now = now_ms();
        let expired = self
            .shares
            .lock()
            .map(|shares| {
                shares
                    .iter()
                    .filter(|share| {
                        share.expires_at_ms <= now
                            && matches!(
                                share.state,
                                ClipboardShareState::Offered
                                    | ClipboardShareState::Accepted
                                    | ClipboardShareState::Sending
                            )
                    })
                    .map(|share| share.offer_id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for offer_id in expired {
            let Ok(id) = Uuid::parse_str(&offer_id) else {
                continue;
            };
            if let Ok(mut incoming) = self.incoming.lock() {
                incoming.remove(&id);
            }
            if let Ok(mut outgoing) = self.outgoing.lock() {
                outgoing.remove(&id);
            }
            self.update_share(id, |share| {
                share.state = ClipboardShareState::Expired;
            });
        }
    }

    fn shares_contains(&self, offer_id: Uuid) -> bool {
        self.shares
            .lock()
            .map(|shares| {
                shares
                    .iter()
                    .any(|share| share.offer_id == offer_id.to_string())
            })
            .unwrap_or(false)
    }

    fn find_share(&self, offer_id: Uuid) -> Option<ClipboardShareView> {
        self.shares.lock().ok().and_then(|shares| {
            shares
                .iter()
                .find(|share| share.offer_id == offer_id.to_string())
                .cloned()
        })
    }

    fn push_share(&self, share: ClipboardShareView) {
        if let Ok(mut shares) = self.shares.lock() {
            shares.push_back(share);
            while shares.len() > MAX_SHARES {
                if let Some(removed) = shares.pop_front()
                    && let Ok(id) = Uuid::parse_str(&removed.offer_id)
                    && let Ok(mut provenance) = self.provenance.lock()
                {
                    provenance.remove(&id);
                }
            }
        }
    }

    fn update_share(&self, offer_id: Uuid, update: impl FnOnce(&mut ClipboardShareView)) {
        if let Ok(mut shares) = self.shares.lock()
            && let Some(share) = shares
                .iter_mut()
                .find(|share| share.offer_id == offer_id.to_string())
        {
            update(share);
        }
    }

    fn remove_outgoing(&self, offer_id: Uuid) {
        if let Ok(mut outgoing) = self.outgoing.lock() {
            outgoing.remove(&offer_id);
        }
    }

    fn mark_share_failed(&self, offer_id: Uuid, code: &str, message: &str) {
        self.update_share(offer_id, |share| {
            share.state = ClipboardShareState::Failed;
            share.error_code = Some(code.into());
            share.error_message = Some(message.into());
        });
    }

    fn trim_pending(&self) {
        let removed = if let Ok(mut outgoing) = self.outgoing.lock()
            && outgoing.len() > MAX_PENDING_OFFERS
            && let Some(oldest) = outgoing.keys().min().copied()
        {
            outgoing.remove(&oldest);
            Some(oldest)
        } else {
            None
        };
        if let Some(offer_id) = removed {
            self.update_share(offer_id, |share| {
                share.state = ClipboardShareState::Expired;
            });
        }
    }
}

fn settle_applied(recent: &mut VecDeque<RecentDigest>, digest: [u8; 32], success: bool) {
    let mut remove = false;
    if let Some(entry) = recent.iter_mut().find(|entry| entry.digest == digest) {
        entry.pending = entry.pending.saturating_sub(1);
        if success {
            entry.applied = true;
        }
        remove = entry.pending == 0 && !entry.applied;
    }
    if remove {
        recent.retain(|entry| entry.digest != digest);
    }
}

fn prune_recent(recent: &mut VecDeque<RecentDigest>) {
    let cutoff = now_ms() - RECENT_DIGEST_TTL_MS;
    recent.retain(|entry| entry.at_ms >= cutoff);
}

fn failure_ack(offer_id: Uuid, code: &str, message: &str) -> ClipboardAckDraft {
    ClipboardAckDraft {
        offer_id,
        accepted: true,
        applied: false,
        code: code.into(),
        message: message.into(),
    }
}

/// How often the desktop watcher reads the system clipboard. The plan asks for
/// a 300 ms debounced read.
pub const CLIPBOARD_POLL_INTERVAL: Duration = Duration::from_millis(300);
/// A clipboard value is only sent once it has looked the same for this long, so
/// a value that is still being written (or a burst of copies) is never sent
/// half-way.
pub const CLIPBOARD_DEBOUNCE: Duration = Duration::from_millis(300);

/// A platform counter that changes when the clipboard's content changes.
///
/// Windows publishes a sequence number and macOS a pasteboard change count,
/// both incremented on every write, so a tick that sees the same value can skip
/// the read and the hash; reading a megabyte and hashing it every 300 ms was
/// most of the watcher's cost. Zero is "unknown" (the pasteboard is not open
/// yet), which falls back to reading.
#[cfg(windows)]
pub fn clipboard_change_token() -> Option<u64> {
    // The call has no preconditions and only reports a counter.
    let sequence =
        unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (sequence != 0).then_some(u64::from(sequence))
}

#[cfg(target_os = "macos")]
pub fn clipboard_change_token() -> Option<u64> {
    let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
    let count = pasteboard.changeCount();
    (count > 0).then_some(count as u64)
}

/// No portable counter exists here: X11 would need a live selection owner and
/// Wayland a compositor protocol, so the watcher reads and compares instead.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn clipboard_change_token() -> Option<u64> {
    None
}

/// One clipboard value the watcher decided to offer, together with the
/// source marker captured when it read the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardCandidate {
    pub text: String,
    pub source_mark: ClipboardSourceMark,
}

/// What the last tick read, so an unchanged clipboard is not read again.
///
/// The token is recorded with the text rather than before the read: if the
/// read fails, the old token stays and the next tick tries again instead of
/// answering with text the clipboard no longer holds. The source marker is
/// cached with the text so a token-only tick keeps it too.
#[derive(Debug, Default)]
pub struct ClipboardWatchCache {
    token: Option<u64>,
    seen: Option<([u8; 32], String, ClipboardSourceMark)>,
}

impl ClipboardWatchCache {
    /// The last value, when the platform counter says nothing has changed.
    pub(crate) fn reusable(
        &self,
        token: Option<u64>,
    ) -> Option<([u8; 32], &str, ClipboardSourceMark)> {
        let current = token?;
        if self.token != Some(current) {
            return None;
        }
        self.seen
            .as_ref()
            .map(|(digest, text, mark)| (*digest, text.as_str(), *mark))
    }

    pub(crate) fn record(
        &mut self,
        token: Option<u64>,
        digest: [u8; 32],
        text: &str,
        source_mark: ClipboardSourceMark,
    ) {
        self.token = token;
        self.seen = Some((digest, text.to_string(), source_mark));
    }

    /// The digest of the last read, when the text has not changed.
    ///
    /// Platforms without a counter still read every tick; comparing the text
    /// costs a memcmp, while hashing a megabyte costs orders of magnitude more.
    pub(crate) fn digest_if_unchanged(&self, text: &str) -> Option<[u8; 32]> {
        match &self.seen {
            Some((digest, cached, _)) if cached == text => Some(*digest),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.token = None;
        self.seen = None;
    }
}

/// The automatic clipboard-send watcher. It owns no state that outlives the
/// process and never talks to the network: it answers one question per tick -
/// "should this text be sent now?" - which keeps the loop-prevention rules
/// testable without a live peer.
#[derive(Debug, Default)]
pub struct ClipboardWatcher {
    /// The digest seen last and when it first appeared.
    candidate: Option<([u8; 32], Instant)>,
    /// The digest that was already handed to the sender. The same content is
    /// never auto-sent twice.
    sent: Option<[u8; 32]>,
}

impl ClipboardWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget the pending candidate. Used when the switch is turned off so a
    /// later enable starts from a fresh observation.
    pub fn reset(&mut self) {
        self.candidate = None;
    }

    /// Record the value that is already on the clipboard without sending it.
    ///
    /// Turning the switch on must not immediately broadcast whatever happens to
    /// be on the clipboard - it may be a password copied before the user made
    /// that decision - so enabling only syncs what is copied from now on. The
    /// manual share button still sends the current value on demand.
    pub fn prime(&mut self, text: &str) {
        self.candidate = None;
        if text.is_empty() || text.len() > fluxy_net::MAX_CLIPBOARD_BYTES {
            return;
        }
        self.sent = Some(*blake3::hash(text.as_bytes()).as_bytes());
    }

    /// Decide whether `text` should be auto-sent at `now`.
    ///
    /// `recent_applied` answers whether a digest was written to the local
    /// clipboard by an incoming share. Received content is never sent back,
    /// which is the rule that makes an A -> B -> A loop impossible even when
    /// both sides watch their clipboard.
    pub fn poll(
        &mut self,
        text: &str,
        now: Instant,
        recent_applied: &dyn Fn(&[u8; 32]) -> bool,
    ) -> Option<String> {
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        self.poll_known(digest, text, now, recent_applied)
    }

    /// Like poll, for a value whose digest is already known.
    ///
    /// The platform counter lets most ticks reuse the last read, and rehashing
    /// the same text every 300 ms was the cost the token exists to remove.
    ///
    /// The closure is evaluated for every observed digest, including empty and
    /// oversized values, before the size guard returns: callers combine their
    /// echo guard with self-written observation, which must clear settled state
    /// when the clipboard moves to empty or oversized content.
    pub fn poll_known(
        &mut self,
        digest: [u8; 32],
        text: &str,
        now: Instant,
        recent_applied: &dyn Fn(&[u8; 32]) -> bool,
    ) -> Option<String> {
        if recent_applied(&digest) {
            // The user just received this text (or this app wrote it); sending
            // it back would echo or expose an app-generated clipboard value.
            self.candidate = None;
            return None;
        }
        if text.is_empty() || text.len() > fluxy_net::MAX_CLIPBOARD_BYTES {
            self.candidate = None;
            return None;
        }
        if self.sent == Some(digest) {
            self.candidate = None;
            return None;
        }
        match self.candidate {
            Some((seen, first_at)) if seen == digest => {
                if now.duration_since(first_at) >= CLIPBOARD_DEBOUNCE {
                    self.sent = Some(digest);
                    self.candidate = None;
                    return Some(text.to_string());
                }
                None
            }
            _ => {
                self.candidate = Some((digest, now));
                None
            }
        }
    }
}

fn clipboard_error(message: String) -> IpcError {
    IpcError {
        code: "clipboard_unavailable".into(),
        code_number: 4301,
        message,
        retryable: true,
    }
}

fn offer_expired() -> IpcError {
    IpcError {
        code: "offer_expired".into(),
        code_number: 4304,
        message: "the clipboard offer is no longer pending".into(),
        retryable: false,
    }
}

fn preview(text: &str) -> String {
    let mut value: String = text.chars().take(MAX_PREVIEW_CHARS).collect();
    if text.chars().count() > MAX_PREVIEW_CHARS {
        value.push('…');
    }
    value
}

/// Bound a preview received from the wire or another module. The sender's
/// preview can carry one trailing ellipsis in addition to the 160 characters,
/// so keeping 161 characters preserves it instead of silently dropping it.
fn clamp_preview(text: &str) -> String {
    text.chars().take(MAX_PREVIEW_CHARS + 1).collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
