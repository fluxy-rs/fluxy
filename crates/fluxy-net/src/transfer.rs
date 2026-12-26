//! Pull-based chunk transfer over one bidirectional stream per file.
//!
//! The receiver opens the stream and names its transfer in the first sixteen
//! bytes. The sender routes the stream by that name, answers with the manifest,
//! and serves every `CHUNK_REQUEST` on the same stream as an `FCH1` chunk
//! frame. The receiver verifies each chunk and writes it to the sink before
//! acknowledging it.
//!
//! QUIC accepts a stream without saying which transfer opened it, so without
//! the name a sender serving two files at once took the other file's stream and
//! answered its requests with a manifest that carried the wrong transfer id.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use quinn::{Connection, RecvStream, SendStream};
use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use fluxy_core::files::{FileAccessManager, FileError, FileSink, FileSource};
use fluxy_core::transfer::{
    CHUNK_HEADER_LEN, CHUNK_MAGIC, CheckpointError, CheckpointStore, ChunkError, ChunkHeader,
    MAX_CHUNK_BYTES, Manifest, PullScheduler, ResumePlan, SchedulerConfig, StateError,
    StateMachine, TransferCheckpoint, TransferControl, TransferRole, TransferState, covered_ranges,
};
use fluxy_core::{ErrorCode, Identity};
use fluxy_proto::{
    ChunkAck, ChunkRequest, Envelope, MAX_CONTROL_FRAME, MessageKind, ProtoError, TransferManifest,
    decode_frame, decode_payload, encode_payload,
};

use crate::handshake::make_envelope;
use crate::transport::{TransportError, read_envelope, write_envelope};

#[path = "transfer_pull.rs"]
mod transfer_pull;
use transfer_pull::*;

/// Time to wait for one control frame or a transfer stream before failing.
pub const TRANSFER_IO_TIMEOUT: Duration = Duration::from_secs(30);
/// Poll interval for retries and timeout expiry.
pub const TRANSFER_TICK: Duration = Duration::from_millis(100);
/// Chunks received between two durable checkpoint writes.
///
/// A save is an fsync of the data plus a JSON rewrite of the bitmap, so it
/// cannot happen per chunk; 32 blocks bounds the re-download after a crash to
/// 128 MiB at the default 4 MiB block without measurably slowing a transfer.
pub const DEFAULT_CHECKPOINT_INTERVAL: usize = 32;
/// Longest a received block may wait before it is covered by a checkpoint.
///
/// The block budget alone is not enough: a slow link may take minutes to
/// receive 32 blocks, and a crash then loses everything since the last save.
/// Whichever comes first, 32 blocks or this interval, decides.
pub const CHECKPOINT_SAVE_INTERVAL: Duration = Duration::from_secs(2);
/// Bytes a receiver writes before anything else on its transfer stream.
pub const TRANSFER_STREAM_NAME_LEN: usize = 16;
/// Streams a connection may park while they wait for their transfer to register.
///
/// Every file of a batch can name its stream before the matching send task
/// reaches `send_file`, so this has to cover a full batch rather than one or two.
const MAX_PARKED_STREAMS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferConfig {
    pub scheduler: SchedulerConfig,
    pub max_chunk_bytes: usize,
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            scheduler: SchedulerConfig::default(),
            max_chunk_bytes: MAX_CHUNK_BYTES,
        }
    }
}

#[derive(Debug, Error)]
pub enum TransferError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Chunk(#[from] ChunkError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Protocol(#[from] ProtoError),
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("transfer control stream failed: {0}")]
    Control(String),
    /// A structured failure reported by the peer (stable code/message/retryable),
    /// rather than reclassifying every remote failure as a generic 3001.
    #[error("{message}")]
    Remote {
        code: ErrorCode,
        message: String,
        retryable: bool,
    },
    #[error("transfer canceled")]
    Canceled,
    #[error("the peer is already running the maximum number of transfers")]
    PeerBusy,
    #[error("chunks {0:?} are missing after retries")]
    MissingChunks(Vec<u32>),
    #[error("root hash mismatch: expected {expected:02x?}, computed {actual:02x?}")]
    HashMismatch {
        expected: [u8; 32],
        actual: [u8; 32],
    },
    #[error("transfer timed out")]
    Timeout,
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),
    #[error("unexpected control frame {0:?}")]
    Unexpected(i32),
}

impl TransferError {
    /// Stable error code from the v1 protocol table.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::File(error) => error.code(),
            Self::Chunk(error) => error.code(),
            Self::Checkpoint(error) => error.code(),
            Self::State(error) => error.code(),
            Self::Remote { code, .. } => *code,
            Self::Canceled => ErrorCode::Canceled,
            Self::PeerBusy => ErrorCode::PeerBusy,
            Self::MissingChunks(_) => ErrorCode::MissingChunks,
            Self::HashMismatch { .. } => ErrorCode::HashMismatch,
            Self::Timeout => ErrorCode::Timeout,
            Self::Transport(_)
            | Self::Protocol(_)
            | Self::Control(_)
            | Self::InvalidManifest(_)
            | Self::Unexpected(_) => ErrorCode::Transfer,
        }
    }

    /// Whether a user-triggered retry can plausibly succeed.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Transport(_)
                | Self::Control(_)
                | Self::Timeout
                | Self::MissingChunks(_)
                | Self::PeerBusy
                | Self::HashMismatch { .. }
        ) || matches!(
            self,
            Self::Remote {
                retryable: true,
                ..
            }
        )
    }

    fn from_remote(failure: fluxy_proto::TransferError) -> Self {
        let code = ErrorCode::from_name(&failure.code).unwrap_or(ErrorCode::Transfer);
        Self::Remote {
            code,
            message: failure.message,
            retryable: failure.retryable,
        }
    }
}

impl From<TransferError> for fluxy_core::Error {
    fn from(value: TransferError) -> Self {
        fluxy_core::Error::new(value.code(), value.to_string(), value.is_retryable())
    }
}

/// Convert a local manifest into its wire form.
pub fn manifest_to_proto(transfer_id: Uuid, manifest: &Manifest) -> TransferManifest {
    TransferManifest {
        transfer_id: transfer_id.as_bytes().to_vec(),
        block_size: manifest.block_size,
        file_size: manifest.file_size,
        block_hashes: manifest
            .block_hashes
            .iter()
            .map(|hash| hash.to_vec())
            .collect(),
        root_hash: manifest.root_hash.to_vec(),
        manifest_digest: manifest.manifest_digest.to_vec(),
    }
}

/// Validate and convert a wire manifest.
pub fn manifest_from_proto(message: &TransferManifest) -> Result<(Uuid, Manifest), TransferError> {
    let transfer_id = Uuid::from_slice(&message.transfer_id)
        .map_err(|_| TransferError::InvalidManifest("transfer id is not a UUID".into()))?;
    let mut block_hashes = Vec::with_capacity(message.block_hashes.len());
    for hash in &message.block_hashes {
        if hash.len() != 32 {
            return Err(TransferError::InvalidManifest(
                "a block hash is not 32 bytes".into(),
            ));
        }
        let mut fixed = [0_u8; 32];
        fixed.copy_from_slice(hash);
        block_hashes.push(fixed);
    }
    let root_hash = fixed_hash(&message.root_hash, "root hash")?;
    let manifest_digest = fixed_hash(&message.manifest_digest, "manifest digest")?;
    let expected_blocks = message.file_size.div_ceil(message.block_size.max(1) as u64);
    if block_hashes.len() as u64 != expected_blocks {
        return Err(TransferError::InvalidManifest(format!(
            "expected {expected_blocks} block hashes, got {}",
            block_hashes.len()
        )));
    }
    if Manifest::digest_for_hashes(&block_hashes) != manifest_digest {
        return Err(TransferError::InvalidManifest(
            "manifest digest does not match the block hashes".into(),
        ));
    }
    Ok((
        transfer_id,
        Manifest {
            block_size: message.block_size,
            file_size: message.file_size,
            block_hashes,
            root_hash,
            manifest_digest,
        },
    ))
}

fn fixed_hash(bytes: &[u8], label: &str) -> Result<[u8; 32], TransferError> {
    if bytes.len() != 32 {
        return Err(TransferError::InvalidManifest(format!(
            "{label} is not 32 bytes"
        )));
    }
    let mut fixed = [0_u8; 32];
    fixed.copy_from_slice(bytes);
    Ok(fixed)
}

/// Route incoming transfer streams to the transfer that opened them.
///
/// QUIC hands out a bidirectional stream without saying which transfer the peer
/// opened it for. Two sends in flight at once therefore accepted each other's
/// stream and wrote a manifest with the wrong id into it - the failure a
/// multi-file send showed as "manifest has a different transfer id". The router
/// is the single acceptor per connection: every receiver names its transfer in
/// the first sixteen bytes, and the router hands the stream to the task waiting
/// for that name. Nothing is reset for being unrecognised: a stream that names
/// no registered transfer is parked, because a receiver answers an offer before
/// the matching send task gets as far as `send_file`.
struct StreamRouter {
    connection: Connection,
    state: Mutex<RouterState>,
}

#[derive(Default)]
struct RouterState {
    waiting: HashMap<Uuid, oneshot::Sender<Result<Incoming, String>>>,
    parked: ParkedStreams<Incoming>,
    closed: Option<String>,
}

/// How long a stream may wait for the transfer that names it.
///
/// The receiver opens the stream and then waits at most `TRANSFER_IO_TIMEOUT`
/// for the manifest, so a stream the sender has not claimed within that window
/// is already dead on the other end. The deadline is a backstop for exactly
/// that case - a transfer cancelled on the sending side - and a little above
/// the receiver's own limit so a live transfer is never cut first.
const PARKED_STREAM_TTL: Duration = Duration::from_secs(60);

/// How often the router frees expired parked streams.
///
/// It cannot only run on parking and claiming: the failure this guards against
/// is every stream slot being parked, and then neither event happens again.
const PARKED_SWEEP: Duration = Duration::from_secs(10);

/// Streams parked by transfer id, oldest first.
///
/// Ordered so eviction has a defined victim: the stream that has waited
/// longest. The previous map evicted an arbitrary transfer's stream, which
/// could drop a live transfer's connection while a dead one stayed.
struct ParkedStreams<T> {
    entries: VecDeque<(Uuid, Instant, T)>,
}

impl<T> Default for ParkedStreams<T> {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }
}

impl<T> ParkedStreams<T> {
    fn push(&mut self, transfer_id: Uuid, incoming: T, now: Instant) {
        self.expire(now);
        // The transport advertises sixteen streams, so this bound is defensive
        // rather than reachable; oldest-first because a dead stream is usually
        // the one that has waited longest.
        while self.entries.len() >= MAX_PARKED_STREAMS {
            self.entries.pop_front();
        }
        self.entries.push_back((transfer_id, now, incoming));
    }

    /// The most recently parked stream for this transfer, if any.
    fn take(&mut self, transfer_id: Uuid, now: Instant) -> Option<T> {
        self.expire(now);
        let index = self
            .entries
            .iter()
            .rposition(|(id, _, _)| *id == transfer_id)?;
        self.entries.remove(index).map(|(_, _, incoming)| incoming)
    }

    fn expire(&mut self, now: Instant) {
        while let Some((_, parked_at, _)) = self.entries.front() {
            if now.saturating_duration_since(*parked_at) < PARKED_STREAM_TTL {
                break;
            }
            self.entries.pop_front();
        }
    }

    /// Drop every parked stream, closing each one's connection slot.
    fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

impl RouterState {
    /// Hold a stream until the transfer that names it registers.
    ///
    /// The cap is a guard against a peer that names streams nothing will ever
    /// claim, not a queue size: a real batch has one stream per file.
    fn park(&mut self, transfer_id: Uuid, incoming: Incoming) {
        self.parked.push(transfer_id, incoming, Instant::now());
    }

    /// Take the parked stream for a transfer, if one arrived early.
    fn take_parked(&mut self, transfer_id: Uuid) -> Option<Incoming> {
        self.parked.take(transfer_id, Instant::now())
    }
}

/// A transfer stream that has been accepted and named.
struct Incoming {
    send: SendStream,
    recv: RecvStream,
}

/// Routers by connection, so a stream is never handed to another connection's
/// transfer. The map holds weak handles: the accept loop owns the strong one,
/// and it ends when the connection does.
static ROUTERS: OnceLock<Mutex<HashMap<usize, Weak<StreamRouter>>>> = OnceLock::new();

fn router_for(connection: &Connection) -> Arc<StreamRouter> {
    let routers = ROUTERS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = routers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.retain(|_, weak| weak.strong_count() > 0);
    if let Some(router) = guard.get(&connection.stable_id()).and_then(Weak::upgrade) {
        return router;
    }
    let router = Arc::new(StreamRouter {
        connection: connection.clone(),
        state: Mutex::new(RouterState::default()),
    });
    guard.insert(connection.stable_id(), Arc::downgrade(&router));
    drop(guard);
    let accepting = router.clone();
    tokio::spawn(async move { accepting.accept_loop().await });
    router
}

impl StreamRouter {
    fn lock(&self) -> std::sync::MutexGuard<'_, RouterState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn accept_loop(self: Arc<Self>) {
        let mut sweep = tokio::time::interval(PARKED_SWEEP);
        sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let (send, recv) = tokio::select! {
                accepted = self.connection.accept_bi() => match accepted {
                    Ok(pair) => pair,
                    Err(error) => {
                        // Every sender still waiting has to learn the connection
                        // is gone now, not after its own timeout.
                        self.close(&format!(
                            "the connection closed while waiting for a transfer stream: {error}"
                        ));
                        break;
                    }
                },
                _ = sweep.tick() => {
                    // Freeing a stream the peer never claimed returns its slot
                    // to the connection. Parking and claiming alone cannot do
                    // it: when every slot is parked, neither event happens.
                    self.lock().parked.expire(Instant::now());
                    continue;
                }
            };
            let router = self.clone();
            tokio::spawn(async move { router.dispatch(send, recv).await });
        }
    }

    async fn dispatch(&self, send: SendStream, mut recv: RecvStream) {
        let mut name = [0_u8; TRANSFER_STREAM_NAME_LEN];
        if recv.read_exact(&mut name).await.is_err() {
            // A peer that opens and closes a stream without naming anything has
            // nothing for us to serve.
            return;
        }
        let Ok(transfer_id) = Uuid::from_slice(&name) else {
            tracing::warn!("a transfer stream did not name a transfer");
            return;
        };
        let incoming = Incoming { send, recv };
        let mut state = self.lock();
        if let Some(waiter) = state.waiting.remove(&transfer_id) {
            drop(state);
            let _ = waiter.send(Ok(incoming));
            return;
        }
        if state.closed.is_some() {
            return;
        }
        state.park(transfer_id, incoming);
        tracing::info!(%transfer_id, "a transfer stream arrived before its send registered");
    }

    /// Wait for the stream that names `transfer_id`.
    ///
    /// No deadline: a receiver may hold the pull behind its own concurrency cap
    /// while an earlier file of the same batch finishes, and that can take far
    /// longer than any timeout worth picking. A closed connection wakes the
    /// wait, and a cancelled transfer leaves it; only then does the sender give
    /// up.
    async fn claim(
        &self,
        transfer_id: Uuid,
        control: Option<&TransferControl>,
    ) -> Result<Incoming, TransferError> {
        let (waiter, waiting) = oneshot::channel();
        tokio::pin!(waiting);
        {
            let mut state = self.lock();
            if let Some(reason) = &state.closed {
                return Err(TransferError::Control(reason.clone()));
            }
            if let Some(incoming) = state.take_parked(transfer_id) {
                return Ok(incoming);
            }
            state.waiting.insert(transfer_id, waiter);
        }
        let mut ticker = tokio::time::interval(TRANSFER_TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                result = &mut waiting => {
                    return match result {
                        Ok(Ok(incoming)) => Ok(incoming),
                        Ok(Err(reason)) => Err(TransferError::Control(reason)),
                        Err(_) => Err(TransferError::Control(
                            "the transfer stream router stopped".into(),
                        )),
                    };
                }
                _ = ticker.tick() => {
                    if control.is_some_and(TransferControl::is_cancelled) {
                        self.lock().waiting.remove(&transfer_id);
                        return Err(TransferError::Canceled);
                    }
                }
            }
        }
    }

    fn close(&self, reason: &str) {
        let mut state = self.lock();
        if state.closed.is_some() {
            return;
        }
        state.closed = Some(reason.to_string());
        let waiting: Vec<_> = state.waiting.drain().map(|(_, waiter)| waiter).collect();
        state.parked.clear();
        drop(state);
        for waiter in waiting {
            let _ = waiter.send(Err(reason.to_string()));
        }
    }
}

/// Serve one file until the receiver closes its stream.
///
/// Returns the number of payload bytes written. `control` cancels an outgoing
/// transfer. The stream is the one the receiver opened and named; the manifest
/// and every chunk answer travel back on it.
///
/// `config` sizes the receiver's request window and retry budget; a sender only
/// answers what it is asked for, so nothing here is tunable and the argument is
/// kept for the callers that share one config with both ends.
#[allow(clippy::too_many_arguments)]
pub async fn send_file(
    connection: &Connection,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    source: Arc<dyn FileSource>,
    _config: TransferConfig,
    control: Option<&TransferControl>,
) -> Result<u64, TransferError> {
    let path = connection.stats().path;
    tracing::debug!(
        rtt_ms = path.rtt.as_millis() as u64,
        cwnd = path.cwnd,
        lost_packets = path.lost_packets,
        sent_packets = path.sent_packets,
        congestion_events = path.congestion_events,
        "transfer path state"
    );
    let Incoming { mut send, recv } = router_for(connection).claim(transfer_id, control).await?;
    tracing::info!(%transfer_id, "sender: the receiver named this transfer");
    serve_on_stream(
        &mut send,
        recv,
        identity,
        session_id,
        transfer_id,
        manifest,
        source,
        control,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn serve_on_stream(
    send: &mut SendStream,
    recv: RecvStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    source: Arc<dyn FileSource>,
    control: Option<&TransferControl>,
) -> Result<u64, TransferError> {
    let result = serve_on_stream_inner(
        &mut *send,
        recv,
        identity,
        session_id,
        transfer_id,
        manifest,
        source,
        control,
    )
    .await;
    if let Err(error) = &result
        && !matches!(
            error,
            TransferError::Remote { .. } | TransferError::Canceled
        )
    {
        // The receiver otherwise waits for its next chunk until the 30s
        // timeout after a local source error such as verify_unchanged (3002).
        let payload = encode_payload(&fluxy_proto::TransferError {
            transfer_id: transfer_id.as_bytes().to_vec(),
            code: error.code().as_str().to_string(),
            message: error.to_string(),
            retryable: error.is_retryable(),
        });
        let envelope = make_envelope(
            MessageKind::TransferError,
            identity,
            Some(session_id),
            payload,
        );
        let _ = write_envelope(send, &envelope).await;
        let _ = send.shutdown().await;
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn serve_on_stream_inner(
    send: &mut SendStream,
    recv: RecvStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    source: Arc<dyn FileSource>,
    control: Option<&TransferControl>,
) -> Result<u64, TransferError> {
    send_manifest(send, identity, session_id, transfer_id, &manifest).await?;
    // One task owns the receive half: a dropped frame read loses the bytes it
    // had already consumed, and a 4 MiB chunk would be cut in half by the next
    // tick. The serving loop only ever awaits a whole envelope.
    let (envelopes, mut incoming) = mpsc::channel::<Result<Envelope, TransportError>>(4);
    let _reader = AbortOnDrop(tokio::spawn(async move {
        let mut recv = recv;
        loop {
            let next = read_envelope(&mut recv).await;
            let stop = next.is_err();
            if envelopes.send(next).await.is_err() || stop {
                break;
            }
        }
    }));
    let mut ticker = tokio::time::interval(TRANSFER_TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut served: u64 = 0;

    loop {
        if control.is_some_and(TransferControl::is_cancelled) {
            return Err(TransferError::Canceled);
        }
        // 3002: refuse to serve a source that changed after it was opened.
        if let Err(error) = source.verify_unchanged() {
            return Err(TransferError::File(error));
        }
        tokio::select! {
            _ = ticker.tick() => {}
            envelope = incoming.recv() => {
                let envelope = match envelope {
                    Some(Ok(envelope)) => envelope,
                    Some(Err(TransportError::Stream(error))) => {
                        tracing::warn!(%transfer_id, %error, "the transfer stream closed without a chunk request");
                        break;
                    }
                    Some(Err(error)) => return Err(TransferError::Transport(error)),
                    None => break,
                };
                if envelope.kind == MessageKind::ChunkAck as i32 {
                    continue;
                }
                // The receiver already holds this content. Nothing to send, and
                // the transfer counts as delivered rather than failed.
                if envelope.kind == MessageKind::TransferDuplicate as i32 {
                    tracing::info!(%transfer_id, "the receiver already has this content");
                    return Ok(manifest.file_size);
                }
                // The receiver reports its own failure here rather than on the
                // control session, so the row stops instead of sitting in
                // transferring until the transfer times out.
                if envelope.kind == MessageKind::TransferError as i32 {
                    let failure: fluxy_proto::TransferError =
                        decode_payload(&envelope.payload)?;
                    tracing::warn!(%transfer_id, code = %failure.code, "the receiver gave up");
                    return Err(TransferError::from_remote(failure));
                }
                if envelope.kind != MessageKind::ChunkRequest as i32 {
                    return Err(TransferError::Unexpected(envelope.kind));
                }
                let request: ChunkRequest = decode_payload(&envelope.payload)?;
                if request.transfer_id != transfer_id.as_bytes() {
                    return Err(TransferError::InvalidManifest(
                        "chunk request has a different transfer id".into(),
                    ));
                }
                let index = request.chunk_index as usize;
                let Some(length) = manifest.block_len(index) else {
                    continue;
                };
                let offset = index as u64 * manifest.block_size as u64;
                let read_started = std::time::Instant::now();
                let data = source.read_at(offset, length)?;
                let read_ms = read_started.elapsed().as_millis() as u64;
                if data.len() != length {
                    return Err(TransferError::Chunk(ChunkError::LengthMismatch {
                        expected: length,
                        actual: data.len(),
                    }));
                }
                let header = ChunkHeader::for_block(transfer_id, &manifest, index, data.as_ref())?;
                // Header and payload are written separately so a 4 MiB chunk is
                // not copied into a second 4 MiB frame buffer first.
                send.write_all(&header.header_bytes())
                    .await
                    .map_err(|error| TransportError::Stream(error.to_string()))?;
                send.write_all(data.as_ref())
                    .await
                    .map_err(|error| TransportError::Stream(error.to_string()))?;
                served += length as u64;
                // One line per 4 MiB chunk is a quarter of a million lines for a
                // 1 TiB transfer; it is a measurement, not an event.
                tracing::debug!(
                    %transfer_id,
                    index,
                    bytes = length,
                    read_ms,
                    "chunk streamed"
                );
            }
        }
    }

    let _ = send.shutdown().await;
    Ok(served)
}

/// Pull and write every chunk of a file.
///
/// Returns the number of payload bytes written. The caller finalizes the sink
/// after the root-hash check in M2-06.
pub async fn receive_file(
    connection: &Connection,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    sink: &mut dyn FileSink,
    config: TransferConfig,
) -> Result<u64, TransferError> {
    receive_file_resumable(
        connection,
        identity,
        session_id,
        transfer_id,
        manifest,
        sink,
        config,
        TransferOptions::default(),
    )
    .await
}

/// Durable receiver-side resume settings.
pub struct CheckpointResume<'a> {
    pub store: &'a CheckpointStore,
    /// A checkpoint already matched against the manifest, if any.
    pub checkpoint: Option<TransferCheckpoint>,
    pub file_name: String,
    /// Peer on the other end, persisted so a restart can rebuild the record.
    pub device_id: Option<Uuid>,
    /// Persist progress after every N received chunks.
    ///
    /// Every save is an fsync plus a rewrite of the whole bitmap, and the
    /// receiver pays it inline before it can acknowledge the chunk. One meant a
    /// save per 4 MiB chunk - 25 fsyncs a second at 100 MB/s, several
    /// milliseconds each on flash - so the default trades a little resume
    /// granularity (at most 32 blocks, 128 MiB at the default block size) for
    /// an uninterrupted receive loop.
    pub interval: usize,
}

impl<'a> CheckpointResume<'a> {
    pub fn new(store: &'a CheckpointStore, file_name: impl Into<String>) -> Self {
        Self {
            store,
            checkpoint: None,
            file_name: file_name.into(),
            device_id: None,
            interval: DEFAULT_CHECKPOINT_INTERVAL,
        }
    }

    /// Remember which peer this transfer belongs to.
    pub fn for_device(mut self, device_id: Uuid) -> Self {
        self.device_id = Some(device_id);
        self
    }

    pub fn from_plan(
        store: &'a CheckpointStore,
        file_name: impl Into<String>,
        plan: Option<ResumePlan>,
    ) -> Self {
        Self {
            store,
            checkpoint: plan.map(|plan| plan.checkpoint),
            file_name: file_name.into(),
            device_id: None,
            interval: DEFAULT_CHECKPOINT_INTERVAL,
        }
    }

    pub fn with_interval(mut self, interval: usize) -> Self {
        self.interval = interval.max(1);
        self
    }
}

/// Optional resume, pause/cancel, and cleanup settings for a receive.
#[derive(Default)]
pub struct TransferOptions<'a> {
    /// Durable checkpoint settings; `None` keeps no resume state.
    pub resume: Option<&'a CheckpointResume<'a>>,
    /// Pause/cancel handle shared with the UI.
    pub control: Option<&'a TransferControl>,
    /// Keep the checkpoint when the user cancels. The partial file is always
    /// discarded on cancel, so a cancelled transfer leaves no temp file.
    pub keep_checkpoint_on_cancel: bool,
    /// Live progress observer called after every durable block with
    /// (bytes_done, bytes_total). It must be cheap and non-blocking: the
    /// transfer runtime uses it to coalesce UI events at 100 ms.
    pub progress: Option<&'a (dyn Fn(u64, u64) + Send + Sync)>,
}

impl<'a> TransferOptions<'a> {
    pub fn with_resume(resume: &'a CheckpointResume<'a>) -> Self {
        Self {
            resume: Some(resume),
            ..Self::default()
        }
    }

    pub fn with_control(control: &'a TransferControl) -> Self {
        Self {
            control: Some(control),
            ..Self::default()
        }
    }

    pub fn with_progress(progress: &'a (dyn Fn(u64, u64) + Send + Sync)) -> Self {
        Self {
            progress: Some(progress),
            ..Self::default()
        }
    }
}

/// Open a fresh sink or resume the partial file recorded by a plan.
pub fn prepare_sink_for_attempt(
    manager: &dyn FileAccessManager,
    transfer_id: Uuid,
    file_name: &str,
    manifest: &Manifest,
    plan: Option<&ResumePlan>,
) -> Result<(Box<dyn FileSink>, bool), TransferError> {
    match plan {
        Some(plan) => {
            let mut restarted = false;
            let covered = covered_ranges(manifest, &plan.checkpoint.received);
            // The partial file is named after the id that created it. A resumed
            // send arrives with a fresh id, so reopening by that id finds nothing
            // and fails with NotFound; the checkpoint's own id is the one that
            // owns the bytes already on disk.
            let owner = plan.checkpoint.transfer_id;
            tracing::debug!(
                %transfer_id,
                owner = %owner,
                file = %file_name,
                ranges = covered.len(),
                "prepare_sink: resuming into the existing file"
            );
            tracing::debug!(%transfer_id, "prepare_sink: asking the manager to resume");
            // A checkpoint can outlive the partial file it describes: the
            // file is cleaned up when a transfer fails, but the checkpoint is
            // kept so a retry can resume. Reopening it then fails with
            // NotFound, and refusing the whole transfer over that trades a
            // lost head start for a lost file. Start over instead.
            let sink = match manager.resume_sink(owner, file_name, manifest.file_size, &covered) {
                Ok(sink) => sink,
                Err(FileError::NotFound(_)) => {
                    tracing::debug!(target: "fluxy", %transfer_id, %owner, "prepare_sink: the partial file is gone; starting over");
                    restarted = true;
                    manager.create_sink_with_id(transfer_id, file_name, manifest.file_size)?
                }
                Err(error) => return Err(error.into()),
            };
            tracing::debug!(%transfer_id, "prepare_sink: the manager returned a sink");
            Ok((sink, restarted))
        }
        None => {
            tracing::debug!(%transfer_id, file = %file_name, "prepare_sink: creating a new file");
            let sink = manager.create_sink_with_id(transfer_id, file_name, manifest.file_size)?;
            tracing::debug!(%transfer_id, "prepare_sink: the manager returned a sink");
            Ok((sink, false))
        }
    }
}

/// The original entry point, for callers that only need the sink.
pub fn prepare_sink(
    manager: &dyn FileAccessManager,
    transfer_id: Uuid,
    file_name: &str,
    manifest: &Manifest,
    plan: Option<&ResumePlan>,
) -> Result<Box<dyn FileSink>, TransferError> {
    prepare_sink_for_attempt(manager, transfer_id, file_name, manifest, plan).map(|(sink, _)| sink)
}

/// Pull a file while persisting an atomic checkpoint and honoring pause and
/// cancel requests from `options.control`.
#[allow(clippy::too_many_arguments)]
pub async fn receive_file_resumable(
    connection: &Connection,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    sink: &mut dyn FileSink,
    config: TransferConfig,
    options: TransferOptions<'_>,
) -> Result<u64, TransferError> {
    let resume = options.resume;
    let file_name = resume
        .map(|resume| resume.file_name.clone())
        .unwrap_or_else(|| "received.bin".into());
    let stored = resume.and_then(|resume| resume.checkpoint.clone());
    // The last unknown in the resume chain: what actually arrives here.
    tracing::debug!(
        %transfer_id,
        present = stored.is_some(),
        blocks_done = stored.as_ref().map(|checkpoint| checkpoint.blocks_done()),
        matches = stored
            .as_ref()
            .map(|checkpoint| checkpoint.matches_manifest(&manifest)),
        "checkpoint at receive time"
    );
    let mut checkpoint = match stored {
        Some(checkpoint) if checkpoint.matches_manifest(&manifest) => {
            // The whole point of a checkpoint: say how much is being kept.
            tracing::debug!(
                %transfer_id,
                blocks_done = checkpoint.blocks_done(),
                "resuming from a stored checkpoint"
            );
            checkpoint
        }
        Some(checkpoint) => {
            tracing::warn!(
                %transfer_id,
                blocks_done = checkpoint.blocks_done(),
                "stored checkpoint does not match this manifest; starting from zero"
            );
            TransferCheckpoint::new(
                transfer_id,
                TransferRole::Receiver,
                file_name.clone(),
                &manifest,
            )
        }
        None => {
            tracing::debug!(
                %transfer_id,
                "no stored checkpoint for this transfer; starting from zero"
            );
            TransferCheckpoint::new(
                transfer_id,
                TransferRole::Receiver,
                file_name.clone(),
                &manifest,
            )
        }
    };
    let mut state = StateMachine::new(checkpoint.state);
    match state.state() {
        // A checkpoint that survived a crash or pause resumes in place.
        TransferState::Interrupted => {
            state.begin_resume()?;
            state.transition(TransferState::Transferring)?;
        }
        // A process killed mid-transfer leaves the last persisted state.
        TransferState::Transferring => {}
        // All blocks arrived and the root hash was checked, but the caller
        // had not yet finalized the .part. Continue to verification again.
        TransferState::Verifying => {}
        TransferState::Preparing | TransferState::Resuming | TransferState::Paused => {
            state.transition(TransferState::Transferring)?;
        }
        // A finished or failed entry cannot be continued; restart from scratch.
        _ => {
            checkpoint =
                TransferCheckpoint::new(transfer_id, TransferRole::Receiver, file_name, &manifest);
            state = StateMachine::new(TransferState::Preparing);
            state.transition(TransferState::Transferring)?;
        }
    }
    checkpoint.set_state(state.state());
    if let Some(resume) = resume {
        // Which of the two is None decides whether a restart can rebuild this
        // transfer, so record both instead of inferring it afterwards.
        tracing::debug!(
            resume_device = ?resume.device_id,
            checkpoint_before = ?checkpoint.device_id,
            "saving a checkpoint"
        );
        if let Some(device_id) = resume.device_id {
            checkpoint.device_id = Some(device_id);
        }
        tracing::debug!(checkpoint_after = ?checkpoint.device_id, "checkpoint device resolved");
        resume.store.save(&manifest, &checkpoint)?;
    }

    let mut result = pull_file(
        connection,
        identity,
        session_id,
        transfer_id,
        manifest.clone(),
        sink,
        config,
        &options,
        &mut checkpoint,
        &mut state,
    )
    .await;

    // 3005: the final root hash is checked before the transfer may complete.
    //
    // A failed state move must not skip the checkpoint update and the partial
    // file cleanup below. A pause that lands after the last block leaves the
    // machine in Paused, which refuses Verifying, and a `?` here returned with
    // a checkpoint still claiming progress. The root hash is the completion
    // criterion, so it is checked even when the bookkeeping refuses the move.
    let mut unverifiable = false;
    if result.is_ok() {
        if state.state() == TransferState::Paused {
            // A pause that lands after the last block leaves the machine here,
            // and Paused cannot move to Verifying. The file is complete, so
            // resume first rather than persisting a paused checkpoint for a
            // file that is about to be finalized.
            if let Err(error) = state.resume() {
                tracing::warn!(%error, "a paused transfer could not resume to verify");
            }
        }
        if let Err(error) = state.begin_verify() {
            tracing::warn!(%error, "verification state refused; checking the root hash anyway");
        }
        match sink.root_hash() {
            Ok(computed) if computed == manifest.root_hash => {
                if let Err(error) = state.complete() {
                    tracing::warn!(%error, "the file is complete but the state machine refused it");
                }
            }
            Ok(computed) => {
                let _ = state.fail();
                // Corruption, not a race: the bytes arrived and did not match.
                tracing::error!(
                    %transfer_id,
                    expected = ?manifest.root_hash,
                    actual = ?computed,
                    "the received file does not match the root hash"
                );
                result = Err(TransferError::HashMismatch {
                    expected: manifest.root_hash,
                    actual: computed,
                });
            }
            Err(error) => {
                // Verifying -> Failed is the only move available here; the
                // transfer did not produce a file that can be verified.
                let _ = state.fail();
                unverifiable = true;
                result = Err(error.into());
            }
        }
    } else if matches!(&result, Err(TransferError::Canceled)) {
        if let Err(error) = state.cancel() {
            tracing::warn!(%error, "a cancelled transfer could not mark itself cancelled");
        }
    } else if let Err(error) = state.interrupt() {
        tracing::warn!(%error, "a failed transfer could not mark itself interrupted");
    }

    let cancelled = matches!(&result, Err(TransferError::Canceled));
    // An unreadable sink is as unusable as a wrong hash: the caller cannot
    // finalize it, and a retry that resumed from the bitmap would fail the
    // same way, so it is discarded like a corrupt one instead of leaving a
    // Failed checkpoint that a retry resets to zero.
    let corrupt = matches!(&result, Err(TransferError::HashMismatch { .. })) || unverifiable;
    // A successful verify is not yet a completed receive: the caller still
    // has to rename the .part into its final name. Persist Verifying (plus the
    // full bitmap) instead of Completed, so a crash in that window resumes
    // into the existing .part instead of startup deleting the checkpoint.
    // The caller removes the checkpoint after finalize succeeds.
    if result.is_ok() {
        checkpoint.set_state(TransferState::Verifying);
    } else {
        checkpoint.set_state(state.state());
    }
    if let Some(resume) = resume {
        if let Err(error) = resume.store.save_progress(&checkpoint) {
            tracing::error!(
                %error,
                "the checkpoint could not be saved; a crash would restart this transfer from zero"
            );
        }
        // A cancelled or corrupt transfer is not resumable: drop the checkpoint
        // unless the caller explicitly keeps it on cancel. A successful one is
        // removed by the caller after finalize (receiver.rs).
        if corrupt || (cancelled && !options.keep_checkpoint_on_cancel) {
            let _ = resume.store.remove(transfer_id);
            // A content-based resume adopted a checkpoint owned by an older id;
            // removing only the new attempt id left the old bitmap behind.
            if checkpoint.transfer_id != transfer_id {
                let _ = resume.store.remove(checkpoint.transfer_id);
            }
        }
    }
    if cancelled || corrupt || (resume.is_none() && result.is_err()) {
        // Cancellation, a failed root hash, and any failed one-shot receive
        // clean the partial file; without resume there is no way to reopen it.
        let _ = sink.discard();
    }
    result
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
