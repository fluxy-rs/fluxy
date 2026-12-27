//! Transfer runtime: the app-layer registry that drives file transfers over an
//! existing control session and publishes throttled UI events.
//!
//! Chunk data and the manifest travel on the transfer data stream; only the
//! offer, the decision, and lifecycle notifications use the control stream. A
//! progress event is coalesced to at most one per PROGRESS_THROTTLE so a fast
//! LAN transfer never floods the WebView.

mod batch;
#[cfg(target_os = "android")]
mod export;
mod queue;
mod receiver;
mod registry;
mod resume;
mod sender;
mod transfer_actions;
mod transfer_completion;
mod transfer_control;

use batch::*;
use queue::*;
use registry::*;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fluxy_app::Engine;
use fluxy_core::files::{
    DesktopFileAccessManager, FileAccessManager, FileHandleId, FileReference, FileSource,
    scan_folder,
};
use fluxy_core::transfer::{
    BatchEntry, BatchPlan, CheckpointStore, Manifest, ManifestCache, ManifestOptions,
    TransferControl, sanitize_root_name, validate_relative_path,
};
use fluxy_core::{AutoAcceptPolicy, ErrorCode, Identity};
use fluxy_net::session::{
    BatchEntryWire, ControlSender, SessionEvent, TransferMessage, TransferOfferDraft,
};
use fluxy_net::transfer::{
    TransferConfig, TransferOptions, prepare_sink_for_attempt, receive_file_resumable, send_file,
};
use fluxy_net::{CheckpointResume, TransferError};
use quinn::Connection;
use tauri::async_runtime;
use uuid::Uuid;

use crate::chat::ChatRuntime;
use crate::contract::{
    AppEvent, EventHub, IpcError, RegisteredFileView, RegisteredFolderEntry, RegisteredFolderView,
    TransferAction, TransferDirection, TransferEvent, TransferState, TransferSummary,
};
use crate::notify::Notifier;

/// UI progress events are coalesced to this interval (M2-07 acceptance).
pub const PROGRESS_THROTTLE: Duration = Duration::from_millis(100);
/// How long an offer waits for the peer's decision before it times out.
const OFFER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the receiver waits to hand a duplicate answer to the control session.
const DUPLICATE_ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the answer to one gesture is remembered, so a file of it that
/// arrives late follows the same answer instead of asking again.
const BATCH_ANSWER_TTL: Duration = Duration::from_secs(300);
/// How many files may be hashed at the same time.
///
/// A manifest pass holds a read window of up to 64 MiB and runs on a blocking
/// worker, so a batch of a hundred files must not start a hundred of them. One
/// at a time keeps the peak at a single window and matches what the queue did
/// before batches; the offers still go out together, because the batch barrier
/// waits for the last hash before anyone offers.
const CONCURRENT_HASHES: usize = 1;
/// How long a sender waits for the control session to come up.
// Ten seconds was tight enough that a chat session which had just dropped its
// idle connection could not be re-established in time, and the send failed with
// a timeout before a single byte moved.
/// How long a queued send waits for the chat session before giving up.
///
/// Measured on a phone-to-desktop send the session took 45 s to come up, past
/// the 30 s this used to allow, so a perfectly healthy transfer failed with
/// "transfer timed out" before it could start. 90 s leaves room for a slow
/// discovery round while still failing a genuinely dead peer.
const SESSION_TIMEOUT: Duration = Duration::from_secs(90);
/// How long a send waits for discovery to report the peer at all.
///
/// A cold-started app can be handed a share before its first probe answers, and
/// failing immediately there is indistinguishable from "the peer is offline".
const PEER_WAIT: Duration = Duration::from_secs(25);
/// Default block size from the protocol limits table.
const BLOCK_SIZE: u32 = 4 * 1024 * 1024;
/// At most this many files can be queued in one send.
pub const MAX_BATCH_FILES: usize = 100;
/// At most this many folders can arrive in one drop.
pub const MAX_DROPPED_FOLDERS: usize = 10;
/// The duplicate-receive shortcut is a cache, not a ledger: cap it so a long
/// running window cannot retain one hash for every file it ever received.
const MAX_RECEIVED_HASHES: usize = 4096;
/// Bound the picked-but-not-yet-started file handles. Entries referenced by a
/// transfer record are never evicted; stale pick handles beyond the cap are.
const MAX_REGISTERED_FILES: usize = 512;
/// Bound folder handles that the picker has registered but not started yet.
const MAX_FOLDER_SELECTIONS: usize = 64;
/// Keep recent terminal history for the UI/reveal actions, but do not let a
/// process that has seen years of transfers retain every record forever.
const MAX_TRANSFER_RECORDS: usize = 1000;
/// Bound the receiver-side per-batch directory/mtime bookkeeping. Batches with
/// any live or retained record are never dropped.
const MAX_BATCH_ROOTS: usize = 256;

/// States that own one of the global active-transfer slots.
fn is_active_state(state: TransferState) -> bool {
    matches!(
        state,
        TransferState::Preparing | TransferState::Transferring | TransferState::Paused
    )
}

/// The control-stream handles a transfer task needs. It is cloned out of the
/// chat session and never holds a lock across an await.
#[derive(Clone)]
pub struct TransferSession {
    pub sender: ControlSender,
    pub connection: Connection,
    pub session_id: Uuid,
    /// The limits negotiated for this connection. `None` for tests or a session
    /// built without a handshake: callers then use the protocol defaults.
    pub capabilities: Option<fluxy_proto::Capabilities>,
}

/// Apply the peer's advertised stream cap to a transfer. With no negotiated
/// capabilities (tests, older handmade sessions) the local default is kept.
fn effective_transfer_config(
    mut config: TransferConfig,
    capabilities: Option<&fluxy_proto::Capabilities>,
) -> TransferConfig {
    if let Some(capabilities) = capabilities {
        let advertised = capabilities.max_streams as usize;
        if advertised > 0 {
            config.scheduler.streams = config.scheduler.streams.min(advertised).max(1);
        }
        if capabilities.max_chunk_size > 0 {
            config.max_chunk_bytes = config
                .max_chunk_bytes
                .min(capabilities.max_chunk_size as usize);
        }
    }
    config
}

/// Whether both sides negotiated a capability feature. A session with no
/// capabilities is a legacy/test session: keep the old behavior rather than
/// locking it out because the list is empty.
fn supports_feature(capabilities: Option<&fluxy_proto::Capabilities>, feature: &str) -> bool {
    capabilities.is_none_or(|caps| caps.features.iter().any(|value| value == feature))
}

/// Choose a manifest block size the peer can still accept. A block is exactly
/// one chunk; using the local 4 MiB default against a peer advertising less
/// made its first read reject the chunk after the whole manifest had transferred.
fn negotiated_block_size(capabilities: Option<&fluxy_proto::Capabilities>) -> u32 {
    capabilities
        .map(|cap| cap.max_chunk_size)
        .filter(|size| *size > 0)
        .map(|size| size.clamp(1, BLOCK_SIZE))
        .unwrap_or(BLOCK_SIZE)
}

/// Coalesces progress updates to at most one per interval.
#[derive(Debug)]
struct ProgressThrottle {
    interval: Duration,
    last: Option<Instant>,
}

impl ProgressThrottle {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
        }
    }

    /// Returns true at most once per interval. The first call always fires so
    /// the UI shows activity immediately.
    fn ready(&mut self, now: Instant) -> bool {
        match self.last {
            Some(last) if now.duration_since(last) < self.interval => false,
            _ => {
                self.last = Some(now);
                true
            }
        }
    }
}

/// Shortest interval a rate sample is trusted over. Progress arrives per chunk,
/// which on a fast LAN can be a few milliseconds apart.
const MIN_SAMPLE_SECONDS: f64 = 0.25;

/// Exponentially smoothed transfer rate in bytes per second.
#[derive(Debug)]
struct SpeedMeter {
    last: Option<(u64, Instant)>,
    rate: f64,
    alpha: f64,
}

impl SpeedMeter {
    fn new() -> Self {
        Self {
            last: None,
            rate: 0.0,
            alpha: 0.3,
        }
    }

    fn sample(&mut self, bytes: u64, now: Instant) -> u64 {
        if let Some((previous, at)) = self.last {
            let seconds = now.duration_since(at).as_secs_f64();
            // Progress arrives once per 4 MiB chunk, so two samples can land a
            // couple of milliseconds apart and turn that chunk into a number in
            // the gigabytes. Wait for a real interval before believing it.
            if seconds < MIN_SAMPLE_SECONDS {
                return self.rate.max(0.0) as u64;
            }
            if seconds > 0.0 {
                let instant = bytes.saturating_sub(previous) as f64 / seconds;
                self.rate = if self.rate <= 0.0 {
                    instant
                } else {
                    self.alpha * instant + (1.0 - self.alpha) * self.rate
                };
            }
        }
        self.last = Some((bytes, now));
        if self.rate <= 0.0 {
            0
        } else {
            self.rate as u64
        }
    }
}

#[derive(Clone)]
struct OfferPlan {
    manifest: Manifest,
    file_name: String,
    /// Directory a received file lands in, captured when the offer arrives:
    /// `<received>/<root_name>/<parent of relative_path>` for a batch file and
    /// the then-current receive root for a single file. Freezing it is what
    /// keeps an old record pointing at its actual file after the setting moves.
    sink_dir: Option<PathBuf>,
}

/// A folder the user picked, kept only in this process.
struct FolderSelection {
    plan: BatchPlan,
    path: PathBuf,
}

#[derive(Clone)]
struct TransferFailure {
    code: String,
    code_number: u16,
    message: String,
    retryable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeerDecision {
    Accept,
    Reject,
    /// The receiver already holds this content, so there is nothing to send
    /// and the transfer counts as delivered.
    Duplicate,
}

/// One transfer the UI can render and control.
pub struct TransferRecord {
    transfer_id: Uuid,
    device_id: Uuid,
    device_name: String,
    direction: TransferDirection,
    file_name: String,
    bytes_total: u64,
    total_files: u32,
    bytes_done: AtomicU64,
    speed: AtomicU64,
    /// Monotonic creation order, used as the queue tie-breaker.
    queue_seq: u64,
    state: Mutex<TransferState>,
    failure: Mutex<Option<TransferFailure>>,
    control: Mutex<TransferControl>,
    created_at_ms: i64,
    updated_at_ms: AtomicI64,
    throttle: Mutex<ProgressThrottle>,
    wire_throttle: Mutex<ProgressThrottle>,
    speed_meter: Mutex<SpeedMeter>,
    pending_accept: Mutex<Option<tokio::sync::oneshot::Sender<PeerDecision>>>,
    /// The peer's decision, kept on the record: it can arrive before the send
    /// task is waiting for it, and a one-shot with no waiter would drop it and
    /// leave the send to time out.
    decision: Mutex<Option<PeerDecision>>,
    /// Set for a duplicate answer: nothing landed on disk or may be exported.
    deduplicated: std::sync::atomic::AtomicBool,
    source: Mutex<Option<SourcePlan>>,
    offer: Mutex<Option<OfferPlan>>,
    /// The name the file actually ended up with. `finalize()` can pick a free
    /// "name (n).ext" without overwriting an existing file, so the offered name
    /// is not always the path the received file lives at.
    final_path: Mutex<Option<PathBuf>>,
    session: Mutex<Option<TransferSession>>,
    /// Grouping id shared by every file of one user gesture; folder placements
    /// also carry `batch`. It is the receiver's offer slot and prompt group.
    group: Option<Uuid>,
    /// Where the batch's files land. Folders only.
    batch: Option<BatchTag>,
    /// Modification time from the sender's folder entry list, restored after
    /// finalize so photos/backups keep their original ordering.
    mtime_ms: Mutex<Option<i64>>,
    /// Holds this transfer's sender at the batch barrier. Sender side only.
    barrier: Option<Arc<BatchBarrier>>,
    attempt: AtomicU64, // Retry bumps this to invalidate the old verification waiter
    offer_expiry_attempt: AtomicU64,
    offer_lifecycle: Mutex<()>, // gates accept vs expiry
}

impl TransferRecord {
    fn new(
        transfer_id: Uuid,
        device_id: Uuid,
        device_name: String,
        direction: TransferDirection,
        file_name: String,
        bytes_total: u64,
        total_files: u32,
    ) -> Self {
        Self {
            transfer_id,
            device_id,
            device_name,
            direction,
            file_name,
            bytes_total,
            total_files,
            bytes_done: AtomicU64::new(0),
            speed: AtomicU64::new(0),
            queue_seq: next_queue_seq(),
            state: Mutex::new(TransferState::Preparing),
            failure: Mutex::new(None),
            control: Mutex::new(TransferControl::new()),
            created_at_ms: now_ms(),
            updated_at_ms: AtomicI64::new(now_ms()),
            throttle: Mutex::new(ProgressThrottle::new(PROGRESS_THROTTLE)),
            wire_throttle: Mutex::new(ProgressThrottle::new(PROGRESS_THROTTLE)),
            speed_meter: Mutex::new(SpeedMeter::new()),
            pending_accept: Mutex::new(None),
            decision: Mutex::new(None),
            deduplicated: std::sync::atomic::AtomicBool::new(false),
            source: Mutex::new(None),
            offer: Mutex::new(None),
            final_path: Mutex::new(None),
            session: Mutex::new(None),
            group: None,
            batch: None,
            mtime_ms: Mutex::new(None),
            barrier: None,
            attempt: AtomicU64::new(0),
            offer_expiry_attempt: AtomicU64::new(0),
            offer_lifecycle: Mutex::new(()),
        }
    }

    /// A record rebuilt from a checkpoint left by a previous run. Nothing drives
    /// it, so it starts Interrupted; the user retries or drops it.
    fn interrupted(
        transfer_id: Uuid,
        device_id: Uuid,
        device_name: String,
        direction: TransferDirection,
        file_name: String,
        bytes_total: u64,
        bytes_done: u64,
    ) -> Self {
        let record = Self::new(
            transfer_id,
            device_id,
            device_name,
            direction,
            file_name,
            bytes_total,
            1,
        );
        record.bytes_done.store(bytes_done, Ordering::SeqCst);
        record.set_state(TransferState::Interrupted);
        record
    }

    /// Attach this record to one file of a folder batch.
    fn with_batch(mut self, tag: BatchTag) -> Self {
        self.group = Some(tag.batch_id);
        self.batch = Some(tag);
        self
    }

    /// Mark this record as one file of one user gesture.
    fn with_group(mut self, group: Uuid) -> Self {
        self.group = Some(group);
        self
    }

    /// Hold this sender at the batch's offering barrier.
    fn with_barrier(mut self, barrier: Arc<BatchBarrier>) -> Self {
        self.barrier = Some(barrier);
        self
    }

    /// Apply a state transition through the one shared table. Terminal states
    /// never go back; a late progress/pause/cancel frame is ignored here.
    fn set_state(&self, state: TransferState) -> bool {
        let mut current = lock(&self.state);
        let from = *current;
        if from != state && !from.can_transition(state) {
            tracing::warn!(
                transfer_id = %self.transfer_id,
                from = ?from,
                to = ?state,
                "ignoring illegal transfer state transition"
            );
            return false;
        }
        *current = state;
        self.updated_at_ms.store(now_ms(), Ordering::SeqCst);
        true
    }

    fn control(&self) -> TransferControl {
        lock(&self.control).clone()
    }

    fn summary(&self) -> TransferSummary {
        let failure = lock(&self.failure).clone();
        TransferSummary {
            transfer_id: self.transfer_id.to_string(),
            device_id: self.device_id.to_string(),
            device_name: self.device_name.clone(),
            direction: self.direction,
            state: self.state(),
            file_name: self.file_name.clone(),
            bytes_total: self.bytes_total,
            bytes_done: self.bytes_done.load(Ordering::SeqCst),
            bytes_per_second: self.speed.load(Ordering::SeqCst),
            total_files: self.total_files,
            error_code: failure.as_ref().map(|failure| failure.code.clone()),
            error_code_number: failure.as_ref().map(|failure| failure.code_number),
            error_message: failure.as_ref().map(|failure| failure.message.clone()),
            retryable: failure.as_ref().is_some_and(|failure| failure.retryable),
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms.load(Ordering::SeqCst),
            batch_id: self.group.map(|group| group.to_string()),
            batch_root: self.batch.as_ref().map(|tag| tag.root_name.clone()),
            relative_path: self.batch.as_ref().map(|tag| tag.relative_path.clone()),
        }
    }
}

/// Process-wide transfer registry. It owns registered files, live records, the
/// manifest cache, and the checkpoint store.
pub struct TransferRuntime {
    engine: Arc<Mutex<Engine>>,
    hub: Arc<EventHub>,
    chat: Mutex<Option<Arc<ChatRuntime>>>,
    files: Mutex<HashMap<Uuid, RegisteredFile>>,
    records: Mutex<HashMap<Uuid, Arc<TransferRecord>>>,
    drag_active: std::sync::atomic::AtomicBool,
    notifier: Mutex<Option<Arc<Notifier>>>,
    /// File access is swappable so Android can install its SAF-backed manager
    /// after the plugin has handed it a descriptor.
    manager: std::sync::RwLock<Arc<dyn FileAccessManager>>,
    manifests: ManifestCache,
    checkpoints: CheckpointStore,
    config: TransferConfig,
    /// Root received files land in. It can change at runtime; transfers already
    /// writing keep the sink they opened.
    receive_root: std::sync::RwLock<PathBuf>,
    /// Whether an Android receive folder (a SAF tree) has been chosen. Without
    /// one the file would only reach the app's private directory, which the
    /// user cannot open, so an offer is refused until one is picked.
    #[cfg(target_os = "android")]
    receive_ready: std::sync::atomic::AtomicBool,
    /// The folder as the settings page should show it, e.g. `Downloads/Fluxy`.
    #[cfg(target_os = "android")]
    receive_label: Mutex<String>,
    /// Set once the Tauri app exists; the Android export needs it to reach the
    /// mobile plugin. Desktop builds never look at it.
    app: Mutex<Option<tauri::AppHandle>>,
    /// Transfers currently moving bytes. The Android foreground service is held
    /// while this is non-zero and released when the last one ends.
    active_transfers: std::sync::atomic::AtomicUsize,
    folders: Mutex<HashMap<Uuid, FolderSelection>>,
    batches: Mutex<HashMap<Uuid, BatchRoot>>,
    batch_sends: Mutex<HashMap<Uuid, Arc<BatchSend>>>,
    /// Root hashes of files this process has finished receiving. This is only
    /// a cache: `has_received_content` checks that the recorded file still
    /// exists before treating an offer as a duplicate, because a file deleted
    /// outside the app must not keep claiming to be present.
    received_hashes: Mutex<std::collections::HashSet<[u8; 32]>>,
    /// What the user answered for each gesture, so a file of it that arrives
    /// after the prompt was answered follows that answer instead of raising a
    /// second prompt.
    answers: Mutex<HashMap<Uuid, (bool, Instant)>>,
    /// Serialises manifest passes; see [`CONCURRENT_HASHES`].
    hash_gate: tokio::sync::Semaphore,
    /// Serialises the check-and-claim decision of both pumps, so two concurrent
    /// completions cannot both see a free slot and each claim a transfer.
    pump_lock: Mutex<()>,
}

impl TransferRuntime {
    /// Whether an offer from this peer is accepted without asking.
    ///
    /// Two levels: the per-device policy wins when it has been set, and
    /// `Inherit` - the default for a freshly paired device - falls back to the
    /// global switch. Someone who never opens the device page keeps exactly the
    /// behaviour the settings page describes.
    fn auto_accept(&self, device_id: Uuid) -> bool {
        let engine = lock(&self.engine);
        match engine.auto_accept_policy(&device_id) {
            Some(AutoAcceptPolicy::Auto) => true,
            Some(AutoAcceptPolicy::Ask) => false,
            _ => engine.config().auto_accept_transfers,
        }
    }

    /// Remember what the user answered for one gesture.
    fn remember_answer(&self, group: Uuid, accepted: bool) {
        let mut answers = lock(&self.answers);
        answers.retain(|_, (_, at)| at.elapsed() < BATCH_ANSWER_TTL);
        answers.insert(group, (accepted, Instant::now()));
    }

    /// The answer already given for one gesture, if it is still fresh.
    fn answered(&self, group: Uuid) -> Option<bool> {
        let mut answers = lock(&self.answers);
        answers.retain(|_, (_, at)| at.elapsed() < BATCH_ANSWER_TTL);
        answers.get(&group).map(|(accepted, _)| *accepted)
    }

    pub fn new(engine: Arc<Mutex<Engine>>, hub: Arc<EventHub>) -> Arc<Self> {
        let (received, checkpoints, manifests) = {
            let guard = lock(&engine);
            let root = guard.paths().data_dir.clone();
            (
                guard.receive_dir(),
                root.join("checkpoints"),
                root.join("manifests"),
            )
        };
        for dir in [&received, &checkpoints, &manifests] {
            let _ = std::fs::create_dir_all(dir);
        }
        Arc::new(Self {
            engine,
            hub,
            chat: Mutex::new(None),
            files: Mutex::new(HashMap::new()),
            records: Mutex::new(HashMap::new()),
            drag_active: std::sync::atomic::AtomicBool::new(false),
            notifier: Mutex::new(None),
            manager: std::sync::RwLock::new(Arc::new(DesktopFileAccessManager::new(
                received.clone(),
            ))),
            manifests: ManifestCache::new(manifests),
            checkpoints: CheckpointStore::new(checkpoints),
            config: TransferConfig::default(),
            receive_root: std::sync::RwLock::new(received),
            #[cfg(target_os = "android")]
            receive_ready: std::sync::atomic::AtomicBool::new(false),
            #[cfg(target_os = "android")]
            receive_label: Mutex::new(String::new()),
            app: Mutex::new(None),
            active_transfers: std::sync::atomic::AtomicUsize::new(0),
            folders: Mutex::new(HashMap::new()),
            batches: Mutex::new(HashMap::new()),
            batch_sends: Mutex::new(HashMap::new()),
            received_hashes: Mutex::new(std::collections::HashSet::new()),
            answers: Mutex::new(HashMap::new()),
            hash_gate: tokio::sync::Semaphore::new(CONCURRENT_HASHES),
            pump_lock: Mutex::new(()),
        })
    }

    /// Replace the file access manager. Android injects one backed by SAF
    /// descriptors; the desktop default is the std::fs implementation.
    pub fn set_manager(&self, manager: Arc<dyn FileAccessManager>) {
        match self.manager.write() {
            Ok(mut current) => *current = manager,
            Err(error) => tracing::warn!(%error, "the file manager lock is poisoned"),
        }
    }

    /// The manager in use right now.
    pub fn manager(&self) -> Arc<dyn FileAccessManager> {
        match self.manager.read() {
            Ok(current) => Arc::clone(&current),
            Err(_) => Arc::new(DesktopFileAccessManager::new(self.receive_root())),
        }
    }

    /// The directory new transfers write into.
    pub fn receive_root(&self) -> PathBuf {
        self.receive_root
            .read()
            .map(|root| root.clone())
            .unwrap_or_else(|_| PathBuf::from("received"))
    }

    /// Whether a receive folder has been chosen on Android. Always true on
    /// desktop, where the directory is a settings value rather than a grant.
    pub fn receive_dir_ready(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            return self.receive_ready.load(std::sync::atomic::Ordering::SeqCst);
        }
        #[cfg(not(target_os = "android"))]
        true
    }

    /// The receive folder as the settings page should read it. Android shows the
    /// SAF destination; desktop shows the path it already has.
    #[cfg(target_os = "android")]
    pub fn receive_dir_label(&self) -> String {
        lock(&self.receive_label).clone()
    }

    /// Apply a destination the user picked. The Kotlin side has already stored
    /// the grant; this mirrors it for the offer gate and the settings page.
    #[cfg(target_os = "android")]
    pub fn set_receive_dir_state(&self, ready: bool, label: &str) {
        self.receive_ready
            .store(ready, std::sync::atomic::Ordering::SeqCst);
        *lock(&self.receive_label) = label.to_string();
    }

    /// Give the runtime a handle to the app, so a finished receive can be
    /// exported through the platform bridge on Android.
    pub fn set_app_handle(&self, app: tauri::AppHandle) {
        if let Ok(mut slot) = self.app.lock() {
            *slot = Some(app);
        }
    }

    /// Move the receive directory for the next transfer. Transfers already
    /// writing keep their open sink, and nothing is moved on disk.
    pub fn set_receive_root(&self, root: PathBuf) {
        if let Err(error) = std::fs::create_dir_all(&root) {
            tracing::warn!(path = %root.display(), %error, "unable to create the receive directory");
            return;
        }
        match self.receive_root.write() {
            Ok(mut current) => *current = root,
            Err(error) => tracing::warn!(%error, "the receive directory lock is poisoned"),
        }
    }

    /// Connect the chat runtime after both have been constructed.
    pub fn attach_chat(&self, chat: Arc<ChatRuntime>) {
        *lock(&self.chat) = Some(chat);
    }

    /// Connect the desktop notifier after both have been constructed. Before
    /// this runs (unit tests and early startup) every notification is a no-op.
    pub fn attach_notifier(&self, notifier: Arc<Notifier>) {
        *lock(&self.notifier) = Some(notifier);
    }

    /// Tell the user a transfer finished or failed while the window was not in
    /// front. The notification carries the file name and the peer name only.
    fn notify_outcome(&self, record: &TransferRecord, completed: bool) {
        let notifier = lock(&self.notifier).clone();
        let Some(notifier) = notifier else {
            return;
        };
        let device_id = record.device_id.to_string();
        if completed {
            notifier.notify_transfer_completed(&device_id, &record.device_name, &record.file_name);
        } else {
            notifier.notify_transfer_failed(&device_id, &record.device_name, &record.file_name);
        }
    }

    fn chat(&self) -> Result<Arc<ChatRuntime>, IpcError> {
        lock(&self.chat)
            .clone()
            .ok_or_else(|| IpcError::internal("transfer runtime has no chat session"))
    }

    fn identity(&self) -> Result<Identity, IpcError> {
        Ok(lock(&self.engine).identity().clone())
    }

    pub fn snapshot(&self) -> Vec<TransferSummary> {
        let records: Vec<Arc<TransferRecord>> = lock(&self.records).values().cloned().collect();
        let mut summaries: Vec<TransferSummary> =
            records.iter().map(|record| record.summary()).collect();
        summaries.sort_by_key(|summary| std::cmp::Reverse(summary.created_at_ms));
        summaries
    }

    fn record(&self, transfer_id: Uuid) -> Result<Arc<TransferRecord>, IpcError> {
        lock(&self.records)
            .get(&transfer_id)
            .cloned()
            .ok_or_else(|| IpcError {
                code: "protocol".into(),
                code_number: 1001,
                message: "unknown transfer id".into(),
                retryable: false,
            })
    }

    fn insert(&self, record: Arc<TransferRecord>) {
        let id = record.transfer_id;
        let mut records = lock(&self.records);
        records.insert(id, record);
        while records.len() > MAX_TRANSFER_RECORDS {
            let oldest = records
                .values()
                .filter(|candidate| candidate.state().is_terminal() && candidate.transfer_id != id)
                .min_by_key(|candidate| candidate.created_at_ms)
                .map(|candidate| candidate.transfer_id);
            let Some(oldest) = oldest else { break };
            records.remove(&oldest);
        }
    }

    /// Forget everything this runtime holds for a device.
    ///
    /// Removing trust used to revoke the chat session and stop there, so the
    /// device's transfer records survived with no peer to belong to. They were
    /// then restored again on the next start - the checkpoint outlives the
    /// pairing - and the result was a badge counting a transfer the user could
    /// not reach: no device row, no conversation, nowhere to resume or cancel
    /// it. Anything already moving is stopped first, because a task writing
    /// into a peer that is no longer trusted must not keep going.
    ///
    /// Returns how many records were dropped, for the diagnostics log.
    pub fn forget_device(self: &Arc<Self>, device_id: Uuid) -> usize {
        let doomed: Vec<Arc<TransferRecord>> = lock(&self.records)
            .values()
            .filter(|record| record.device_id == device_id)
            .cloned()
            .collect();

        for record in &doomed {
            record.control().cancel();
            let session = lock(&record.session).clone();
            send_control(
                session,
                TransferMessage::Cancel {
                    transfer_id: record.transfer_id,
                },
            );
            // The checkpoint is what resurrects the transfer on the next start.
            if let Err(error) = self.checkpoints.remove(record.transfer_id) {
                tracing::warn!(%error, transfer = %record.transfer_id, "could not remove the checkpoint");
            }
        }

        if !doomed.is_empty() {
            let ids: Vec<Uuid> = doomed.iter().map(|record| record.transfer_id).collect();
            let mut records = lock(&self.records);
            for id in ids {
                records.remove(&id);
            }
            drop(records);
            self.hub.bump_snapshot();
            self.pump_queue();
            self.pump_receives();
        }

        doomed.len()
    }

    fn get(&self, transfer_id: Uuid) -> Option<Arc<TransferRecord>> {
        lock(&self.records).get(&transfer_id).cloned()
    }

    fn emit_transfer(&self, event: TransferEvent) {
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Transfer { data: event });
    }

    /// Publish an event that is not part of the snapshot (drag state, a drop).
    fn emit_transient(&self, event: TransferEvent) {
        self.hub.emit(AppEvent::Transfer { data: event });
    }

    /// Queue one registered file per transfer for a device. Every file becomes
    /// an independent transfer, so one failure never blocks the batch. Sends
    /// start only while a global active slot is free; the rest wait in `queued`
    /// and are promoted by [`Self::pump_queue`].
    pub async fn start_transfers(
        self: &Arc<Self>,
        device_id: &str,
        file_ids: &[String],
    ) -> Result<Vec<TransferSummary>, IpcError> {
        if file_ids.is_empty() {
            return Err(IpcError {
                code: "transfer".into(),
                code_number: 3001,
                message: "select at least one file".into(),
                retryable: false,
            });
        }
        if file_ids.len() > MAX_BATCH_FILES {
            return Err(IpcError {
                code: "transfer".into(),
                code_number: 3001,
                message: format!("at most {MAX_BATCH_FILES} files can be sent at once"),
                retryable: false,
            });
        }
        tracing::debug!(device = %device_id, files = file_ids.len(), "start_transfers entered");
        let device = parse_uuid(device_id, "device")?;
        let chat = self.chat()?;
        // A share into a freshly started app arrives before discovery has seen
        // anything, and rejecting there loses the send the user just triggered.
        // Give discovery a few seconds to produce the peer instead.
        let peer = match chat.known_peer(device) {
            Some(peer) => peer,
            None => {
                let deadline = tokio::time::Instant::now() + PEER_WAIT;
                tracing::info!(
                    device = %device,
                    wait_ms = PEER_WAIT.as_millis() as u64,
                    "start_transfers: peer not known yet, waiting for discovery"
                );
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    if let Some(peer) = chat.known_peer(device) {
                        break peer;
                    }
                    if tokio::time::Instant::now() >= deadline {
                        tracing::warn!(device = %device, "start_transfers: discovery never produced the peer");
                        return Err(peer_offline());
                    }
                }
            }
        };
        tracing::debug!(peer = %peer.name, "start_transfers: peer known, opening");
        chat.open(peer.clone())?;
        tracing::debug!("start_transfers: session requested");

        // Resolve every file before creating a record: a batch must not leave
        // half of its records queued behind a barrier that will never fill, and
        // the barrier has to know how many members to wait for.
        let mut files = Vec::with_capacity(file_ids.len());
        // The same file can be registered twice under different ids. Sending it
        // twice in one batch would queue two transfers for one file, and the
        // receiver can only reject the second after the first has landed.
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for file_id in file_ids {
            let key = parse_uuid(file_id, "file")?;
            tracing::debug!(%file_id, "start_transfers: resolving file");
            let file = lock(&self.files)
                .get(&key)
                .cloned()
                .ok_or_else(|| IpcError {
                    code: "file_access".into(),
                    code_number: 3003,
                    message: "the file handle is no longer registered".into(),
                    retryable: false,
                })?;
            if !seen.insert(file.source_key.clone()) {
                tracing::debug!(file = %file.name, "start_transfers: the batch names this file twice; skipping");
                continue;
            }
            files.push(file);
        }
        // One id for the whole call. It is what the receiver shows one
        // confirmation for and counts as one offer slot, and what holds the
        // senders at the barrier so every offer of the gesture goes out
        // together. A single file needs neither.
        let group =
            (files.len() > 1).then(|| (Uuid::now_v7(), Arc::new(BatchBarrier::new(files.len()))));

        let mut ids = Vec::with_capacity(files.len());
        for file in files {
            let size = file.size;
            // Reuse the id of a cancelled or failed send of the same file to the
            // same peer. A fresh id would leave the old row in the list (two
            // entries for one file) and orphan whatever checkpoint exists, so
            // the retry would silently start from zero.
            tracing::debug!(
                file = %file.name,
                size,
                device = %device,
                "start_transfers: looking for an interrupted send to reuse"
            );
            let transfer_id = self
                .records
                .lock()
                .ok()
                .and_then(|records| {
                    records
                        .values()
                        .find(|record| {
                            record.direction == TransferDirection::Send
                                && record.device_id == device
                                && record.file_name == file.name
                                && record.bytes_total == size
                                // Interrupted covers the case the user named: the
                                // process died, restore_interrupted rebuilt the row
                                // from the on-disk checkpoint, and sending the same
                                // file again must land on that same id - otherwise
                                // the checkpoint stays orphaned across restarts.
                                && matches!(
                                    record.state(),
                                    TransferState::Cancelled
                                        | TransferState::Failed
                                        | TransferState::Interrupted
                                )
                        })
                        .map(|record| record.transfer_id)
                })
                .unwrap_or_else(Uuid::now_v7);
            let mut record = TransferRecord::new(
                transfer_id,
                device,
                peer.name.clone(),
                TransferDirection::Send,
                file.name.clone(),
                size,
                1,
            );
            if let Some((group_id, barrier)) = &group {
                record = record.with_group(*group_id).with_barrier(barrier.clone());
            }
            let record = Arc::new(record);
            record.set_state(TransferState::Queued);
            *lock(&record.source) = Some(SourcePlan {
                handle: file.handle,
                source_key: file.source_key.clone(),
            });
            self.insert(record.clone());
            self.emit_transfer(TransferEvent::Queued {
                transfer_id: transfer_id.to_string(),
                direction: TransferDirection::Send,
                device_id: device.to_string(),
                device_name: record.device_name.clone(),
                file_name: record.file_name.clone(),
                total_files: 1,
                total_bytes: size,
            });
            ids.push(transfer_id);
        }
        tracing::debug!(count = ids.len(), "start_transfers: queued, pumping");
        self.pump_queue();
        tracing::debug!("start_transfers: pumped");
        ids.iter()
            .map(|id| self.record(*id).map(|record| record.summary()))
            .collect()
    }

    /// Offer one registered file to a device.
    pub async fn start_transfer(
        self: &Arc<Self>,
        device_id: &str,
        file_id: &str,
    ) -> Result<TransferSummary, IpcError> {
        let mut summaries = self
            .start_transfers(device_id, &[file_id.to_string()])
            .await?;
        summaries
            .pop()
            .ok_or_else(|| IpcError::internal("the transfer was not created"))
    }

    /// Register a folder the user picked and describe it for the confirmation.
    pub fn register_folder(&self, path: &str) -> Result<RegisteredFolderView, IpcError> {
        let root = PathBuf::from(path);
        let batch_id = Uuid::now_v7();
        let plan = scan_folder(&root, batch_id).map_err(|error| IpcError {
            code: code_name(error.code()).into(),
            code_number: error.code().as_u16(),
            message: error.to_string(),
            retryable: false,
        })?;
        let view = RegisteredFolderView {
            folder_id: batch_id.to_string(),
            root_name: plan.root_name.clone(),
            total_files: plan.file_count() as u32,
            total_bytes: plan.total_bytes(),
            empty_directories: plan.directory_count() as u32,
            sample: plan
                .entries
                .iter()
                .take(8)
                .map(|entry| RegisteredFolderEntry {
                    relative_path: entry.relative_path.clone(),
                    size: entry.size,
                    is_dir: entry.is_dir,
                })
                .collect(),
        };
        lock(&self.folders).insert(batch_id, FolderSelection { plan, path: root });
        self.prune_folder_selections();
        Ok(view)
    }

    /// Send a registered folder. Every file becomes an independent transfer that
    /// carries the batch id and its own relative path, so resume, pause, and
    /// cancel keep working per file.
    pub fn start_folder(
        self: &Arc<Self>,
        device_id: &str,
        folder_id: &str,
    ) -> Result<Vec<TransferSummary>, IpcError> {
        let batch_id = parse_uuid(folder_id, "folder")?;
        let (plan, root) = {
            let folders = lock(&self.folders);
            let selection = folders.get(&batch_id).ok_or_else(|| IpcError {
                code: "file_access".into(),
                code_number: 3003,
                message: "the folder handle is no longer registered".into(),
                retryable: false,
            })?;
            (selection.plan.clone(), selection.path.clone())
        };
        let files = plan.files().cloned().collect::<Vec<_>>();
        if files.is_empty() {
            return Err(IpcError {
                code: "transfer".into(),
                code_number: 3001,
                message: "the folder has no files to send; empty folders travel with the files around them"
                    .into(),
                retryable: false,
            });
        }
        let device = parse_uuid(device_id, "device")?;
        let chat = self.chat()?;
        let peer = chat.known_peer(device).ok_or_else(peer_offline)?;
        chat.open(peer.clone())?;

        lock(&self.batch_sends).insert(
            batch_id,
            Arc::new(BatchSend {
                plan: plan.clone(),
                entries_taken: std::sync::atomic::AtomicBool::new(false),
            }),
        );

        // Resolve and register every source before creating a record, for the
        // same reason as a file selection: the barrier must know its members,
        // and a failure halfway through must not leave a half batch queued.
        let mut resolved = Vec::with_capacity(files.len());
        for entry in &files {
            let path =
                BatchPlan::resolve(&root, &entry.relative_path).map_err(|error| IpcError {
                    code: "file_access".into(),
                    code_number: 3003,
                    message: error.to_string(),
                    retryable: false,
                })?;
            let handle = self
                .manager()
                .register_source(FileReference::Path(path.clone()))
                .map_err(|error| IpcError {
                    code: "file_access".into(),
                    code_number: 3003,
                    message: error.to_string(),
                    retryable: false,
                })?;
            resolved.push((entry, path, handle));
        }

        let barrier = Arc::new(BatchBarrier::new(resolved.len()));
        let mut ids = Vec::with_capacity(resolved.len());
        for (entry, path, handle) in resolved {
            let transfer_id = Uuid::now_v7();
            let record = Arc::new(
                TransferRecord::new(
                    transfer_id,
                    device,
                    peer.name.clone(),
                    TransferDirection::Send,
                    entry.relative_path.clone(),
                    entry.size,
                    1,
                )
                .with_batch(BatchTag {
                    batch_id,
                    root_name: plan.root_name.clone(),
                    relative_path: entry.relative_path.clone(),
                })
                .with_barrier(barrier.clone()),
            );
            record.set_state(TransferState::Queued);
            *lock(&record.source) = Some(SourcePlan {
                handle,
                source_key: path.to_string_lossy().to_string(),
            });
            self.insert(record.clone());
            self.emit_transfer(TransferEvent::Queued {
                transfer_id: transfer_id.to_string(),
                direction: TransferDirection::Send,
                device_id: device.to_string(),
                device_name: record.device_name.clone(),
                file_name: record.file_name.clone(),
                total_files: 1,
                total_bytes: entry.size,
            });
            ids.push(transfer_id);
        }
        self.pump_queue();
        // The selection has become records plus the per-batch plan; the
        // folder_id is a one-shot handle and need not stay in the registry.
        lock(&self.folders).remove(&batch_id);
        ids.iter()
            .map(|id| self.record(*id).map(|record| record.summary()))
            .collect()
    }
}

enum SendFailure {
    Canceled,
    Rejected { code: String, message: String },
    Transfer(TransferError),
}

fn send_control(session: Option<TransferSession>, message: TransferMessage) {
    let Some(session) = session else {
        return;
    };
    async_runtime::spawn(async move {
        let _ = session.sender.send_transfer(message).await;
    });
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Pick a batch root that does not collide with what is already received.
fn unique_batch_root(received: &std::path::Path, root_name: &str) -> PathBuf {
    let base = sanitize_root_name(root_name);
    let mut candidate = received.join(&base);
    let mut index = 1;
    while candidate.exists() {
        candidate = received.join(format!("{base} ({index})"));
        index += 1;
    }
    candidate
}

fn parse_uuid(value: &str, what: &str) -> Result<Uuid, IpcError> {
    Uuid::parse_str(value).map_err(|_| IpcError {
        code: "protocol".into(),
        code_number: 1001,
        message: format!("invalid {what} id"),
        retryable: false,
    })
}

fn peer_offline() -> IpcError {
    IpcError {
        code: "peer_offline".into(),
        code_number: 4201,
        message: "device is not currently reachable on the LAN".into(),
        retryable: true,
    }
}

/// The core table is the single source of wire names; a second match here
/// could silently format newly added ErrorCode values as "transfer".
fn code_name(code: ErrorCode) -> &'static str {
    code.as_str()
}

/// Recover the numeric code for a wire code name from a peer. Unknown names
/// fall back to the generic transfer code.
fn code_number_for(name: &str) -> u16 {
    ErrorCode::from_name(name).map_or(ErrorCode::Transfer.as_u16(), ErrorCode::as_u16)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
