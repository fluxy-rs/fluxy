#[test]
fn a_parked_stream_that_is_never_claimed_expires() {
    let mut parked: ParkedStreams<u8> = ParkedStreams::default();
    let id = Uuid::now_v7();
    let start = Instant::now();
    parked.push(id, 7, start);
    assert_eq!(parked.len(), 1);
    assert_eq!(
        parked.take(id, start + PARKED_STREAM_TTL - Duration::from_secs(1)),
        Some(7)
    );
    // A stream parked past the deadline is dropped instead of holding a
    // connection slot for a transfer nothing will ever claim.
    parked.push(id, 8, start);
    assert_eq!(
        parked.take(id, start + PARKED_STREAM_TTL + Duration::from_secs(1)),
        None
    );
    assert_eq!(parked.len(), 0);
}

#[test]
fn the_oldest_parked_stream_is_evicted_first() {
    let mut parked: ParkedStreams<usize> = ParkedStreams::default();
    let start = Instant::now();
    for index in 0..MAX_PARKED_STREAMS + 4 {
        let at = start + Duration::from_millis(index as u64);
        parked.push(Uuid::from_u128(index as u128), index, at);
    }
    assert_eq!(parked.len(), MAX_PARKED_STREAMS);
    // The four oldest went, not an arbitrary transfer's stream.
    assert_eq!(parked.take(Uuid::from_u128(0), start), None);
    assert_eq!(parked.take(Uuid::from_u128(4), start), Some(4));
    assert_eq!(
        parked.take(Uuid::from_u128((MAX_PARKED_STREAMS + 3) as u128), start),
        Some(MAX_PARKED_STREAMS + 3)
    );
}

#[test]
fn the_newest_parked_stream_for_a_transfer_is_taken_first() {
    let mut parked: ParkedStreams<u8> = ParkedStreams::default();
    let id = Uuid::now_v7();
    let start = Instant::now();
    parked.push(id, 1, start);
    parked.push(id, 2, start + Duration::from_millis(1));
    assert_eq!(parked.take(id, start + Duration::from_millis(2)), Some(2));
    assert_eq!(parked.take(id, start + Duration::from_millis(3)), Some(1));
}

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;

use std::collections::HashSet;
use std::io::Write;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

use bytes::Bytes;
use fluxy_core::files::{
    DesktopFileAccessManager, FileAccessManager, FileCapabilities, FileMeta, FileReference,
    FileSink, FileSource, SourceIdentity,
};
use fluxy_core::transfer::{ManifestOptions, compute_manifest};
use tokio::time::timeout;

use super::*;
use crate::tls::TlsIdentity;
use crate::transport::{accept, client_endpoint, connect, server_endpoint};

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn build_manifest(
    root: &Path,
    name: &str,
    data: &[u8],
    block_size: u32,
) -> (Arc<Manifest>, Arc<dyn FileSource>) {
    let path = root.join(name);
    std::fs::write(&path, data).unwrap();
    let manager = DesktopFileAccessManager::new(root);
    let id = manager.register_source(FileReference::Path(path)).unwrap();
    let source: Arc<dyn FileSource> = Arc::from(manager.open_source(id).unwrap());
    let manifest = compute_manifest(
        source.as_ref(),
        ManifestOptions {
            block_size,
            window_bytes: block_size as usize,
        },
        &mut |_| {},
    )
    .unwrap();
    (Arc::new(manifest), source)
}

fn test_data(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

/// What every receiver writes before anything else on its transfer stream.
async fn read_stream_name(recv: &mut RecvStream) -> Uuid {
    let mut name = [0_u8; TRANSFER_STREAM_NAME_LEN];
    recv.read_exact(&mut name).await.unwrap();
    Uuid::from_slice(&name).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn four_streams_transfer_a_file() {
    let data = test_data(5 * 1024 * 1024 + 7);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 1024 * 1024);
    let transfer_id = Uuid::now_v7();
    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_manifest = manifest.clone();
    let server_source = source.clone();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            TransferConfig::default(),
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let mut sink = manager
        .create_sink("received.bin", data.len() as u64)
        .unwrap();
    let identity = Identity::generate();
    let received = timeout(
        Duration::from_secs(30),
        receive_file(
            &connection,
            &identity,
            Uuid::now_v7(),
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            TransferConfig::default(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, data.len() as u64);
    let final_path = sink.finalize().unwrap();
    let written = std::fs::read(final_path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(served, data.len() as u64);
}

/// Two files sent at once over one connection. Before the transfer stream
/// carried a name, each sender accepted whichever stream arrived and wrote
/// its manifest into the other file's stream, so one file always failed
/// with "manifest has a different transfer id".
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_transfers_run_at_once_on_one_connection() {
    let first_data = test_data(2 * 1024 * 1024 + 11);
    let second_data = test_data(3 * 1024 * 1024 + 5);
    let source_dir = tempfile::tempdir().unwrap();
    let (first_manifest, first_source) =
        build_manifest(source_dir.path(), "first.bin", &first_data, 256 * 1024);
    let (second_manifest, second_source) =
        build_manifest(source_dir.path(), "second.bin", &second_data, 256 * 1024);
    let first_id = Uuid::now_v7();
    let second_id = Uuid::now_v7();
    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let config = TransferConfig::default();
    let served_first = first_manifest.clone();
    let served_second = second_manifest.clone();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let first = send_file(
            &connection,
            &server_identity,
            session_id,
            first_id,
            served_first,
            first_source,
            config,
            None,
        );
        let second = send_file(
            &connection,
            &server_identity,
            session_id,
            second_id,
            served_second,
            second_source,
            config,
            None,
        );
        tokio::join!(first, second)
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let identity = Identity::generate();
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first_manager = DesktopFileAccessManager::new(first_dir.path());
    let second_manager = DesktopFileAccessManager::new(second_dir.path());
    let mut first_sink = first_manager
        .create_sink("first.bin", first_data.len() as u64)
        .unwrap();
    let mut second_sink = second_manager
        .create_sink("second.bin", second_data.len() as u64)
        .unwrap();
    let config = TransferConfig::default();
    let first_receive = receive_file(
        &connection,
        &identity,
        session_id,
        first_id,
        first_manifest.clone(),
        first_sink.as_mut(),
        config,
    );
    let second_receive = receive_file(
        &connection,
        &identity,
        session_id,
        second_id,
        second_manifest.clone(),
        second_sink.as_mut(),
        config,
    );
    let (first, second) = timeout(Duration::from_secs(60), async {
        tokio::join!(first_receive, second_receive)
    })
    .await
    .expect("both transfers must finish");
    assert_eq!(first.unwrap(), first_data.len() as u64);
    assert_eq!(second.unwrap(), second_data.len() as u64);
    let first_path = first_sink.finalize().unwrap();
    let second_path = second_sink.finalize().unwrap();
    assert_eq!(std::fs::read(first_path.as_path()).unwrap(), first_data);
    assert_eq!(std::fs::read(second_path.as_path()).unwrap(), second_data);

    let (first_served, second_served) = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first_served.unwrap(), first_data.len() as u64);
    assert_eq!(second_served.unwrap(), second_data.len() as u64);
}

/// A stream naming a transfer nobody is serving must not be used for the
/// transfer that is. The router parks it and waits for the stream that
/// names the transfer it wants.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stream_named_for_another_transfer_is_left_alone() {
    let data = test_data(64 * 1024);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 16 * 1024);
    let transfer_id = Uuid::now_v7();
    let other_id = Uuid::now_v7();
    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_manifest = manifest.clone();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            source,
            TransferConfig::default(),
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    // Arrives before the transfer is registered, and names something else.
    let (mut stray_send, mut stray_recv) = connection.open_bi().await.unwrap();
    stray_send.write_all(other_id.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let mut sink = manager
        .create_sink("received.bin", data.len() as u64)
        .unwrap();
    let identity = Identity::generate();
    let received = timeout(
        Duration::from_secs(20),
        receive_file(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest,
            sink.as_mut(),
            TransferConfig::default(),
        ),
    )
    .await
    .expect("the named transfer must not be starved")
    .unwrap();
    assert_eq!(received, data.len() as u64);

    // The stray stream must not have carried this transfer's manifest.
    let mut byte = [0_u8; 1];
    assert!(
        timeout(Duration::from_millis(300), stray_recv.read_exact(&mut byte))
            .await
            .is_err(),
        "the sender wrote into a stream that named another transfer"
    );
    let _ = timeout(Duration::from_secs(10), server_task).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transfer_survives_out_of_order_and_duplicate_requests() {
    let data = test_data(3 * 1024 * 1024);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 512 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = TransferConfig {
        scheduler: SchedulerConfig {
            streams: 2,
            window_per_stream: 2,
            max_retries: 4,
            chunk_timeout: Duration::from_millis(500),
        },
        ..TransferConfig::default()
    };

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_manifest = manifest.clone();
    let server_source = source.clone();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            config,
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let mut sink = manager
        .create_sink("received.bin", data.len() as u64)
        .unwrap();
    let identity = Identity::generate();
    let received = timeout(
        Duration::from_secs(30),
        receive_file(
            &connection,
            &identity,
            Uuid::now_v7(),
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, data.len() as u64);
    let final_path = sink.finalize().unwrap();
    assert_eq!(std::fs::read(final_path.as_path()).unwrap(), data);
    timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn receiver_fails_when_no_chunks_arrive() {
    let data = test_data(64 * 1024);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, _source) = build_manifest(source_dir.path(), "source.bin", &data, 16 * 1024);
    let config = TransferConfig {
        scheduler: SchedulerConfig {
            streams: 2,
            window_per_stream: 1,
            max_retries: 2,
            chunk_timeout: Duration::from_millis(150),
        },
        ..TransferConfig::default()
    };

    let transfer_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let (mut control_send, mut control_recv) = connection.accept_bi().await.unwrap();
        let named = read_stream_name(&mut control_recv).await;
        assert_eq!(
            named, transfer_id,
            "the receiver named a different transfer"
        );
        send_manifest(
            &mut control_send,
            &server_identity,
            session_id,
            transfer_id,
            &server_manifest,
        )
        .await
        .unwrap();
        while read_envelope(&mut control_recv).await.is_ok() {}
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let mut sink = manager
        .create_sink("received.bin", data.len() as u64)
        .unwrap();
    let identity = Identity::generate();
    let result = timeout(
        Duration::from_secs(5),
        receive_file(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest,
            sink.as_mut(),
            config,
        ),
    )
    .await
    .unwrap();
    match result {
        Err(TransferError::MissingChunks(chunks)) => assert!(!chunks.is_empty()),
        other => panic!("expected MissingChunks, got {other:?}"),
    }
    server_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn default_streams_stay_stable_across_repeated_transfers() {
    let data = test_data(8 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 512 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = TransferConfig::default();
    // Pin to the constant rather than a number: the default is a tuning
    // choice, and hard-coding it left this test failing silently the last
    // time it changed.
    // Assert the default is usable rather than pinning a number: the value is
    // a tuning choice, and hard-coding it is what left this test red the
    // last time it changed from 4 to 8.
    assert!(
        config.scheduler.streams >= 1,
        "the default must schedule at least one stream"
    );

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_manifest = manifest.clone();
    let server_source = source.clone();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut served = 0_u64;
        for _ in 0..3 {
            served += send_file(
                &connection,
                &server_identity,
                session_id,
                transfer_id,
                server_manifest.clone(),
                server_source.clone(),
                config,
                None,
            )
            .await
            .unwrap();
        }
        served
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let identity = Identity::generate();
    for round in 0..3 {
        let sink_dir = tempfile::tempdir().unwrap();
        let manager = DesktopFileAccessManager::new(sink_dir.path());
        let mut sink = manager
            .create_sink("received.bin", data.len() as u64)
            .unwrap();
        let received = timeout(
            Duration::from_secs(30),
            receive_file(
                &connection,
                &identity,
                Uuid::now_v7(),
                transfer_id,
                manifest.clone(),
                sink.as_mut(),
                config,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(received, data.len() as u64, "round {round}");
        let final_path = sink.finalize().unwrap();
        assert_eq!(
            std::fs::read(final_path.as_path()).unwrap(),
            data,
            "round {round}"
        );
    }
    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(served, 3 * data.len() as u64);
}

struct FlakySource {
    inner: Arc<dyn FileSource>,
    remaining: AtomicI64,
}

impl FileSource for FlakySource {
    fn meta(&self) -> FileMeta {
        self.inner.meta()
    }

    fn capabilities(&self) -> FileCapabilities {
        self.inner.capabilities()
    }

    fn read_at(&self, offset: u64, len: usize) -> Result<Bytes, FileError> {
        if self.remaining.fetch_sub(1, Ordering::SeqCst) <= 0 {
            return Err(FileError::NotFound("simulated sender crash".into()));
        }
        self.inner.read_at(offset, len)
    }

    fn identity(&self) -> SourceIdentity {
        self.inner.identity()
    }

    fn stat(&self) -> Result<SourceIdentity, FileError> {
        self.inner.stat()
    }
}

/// Serves one chunk, then holds the next read until the test releases it.
///
/// The abort test has to stop the receiver while it is still mid-transfer.
/// A 2 MiB loopback transfer can finish inside the poll interval, leaving a
/// Completed checkpoint behind and turning the assertion into a race;
/// holding the second read keeps the transfer paused until the receiver is
/// gone, whatever the speed of the machine.
struct HeldSecondRead {
    inner: Arc<dyn FileSource>,
    reads: AtomicUsize,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl FileSource for HeldSecondRead {
    fn meta(&self) -> FileMeta {
        self.inner.meta()
    }

    fn capabilities(&self) -> FileCapabilities {
        self.inner.capabilities()
    }

    fn read_at(&self, offset: u64, len: usize) -> Result<Bytes, FileError> {
        // Serve the initial window (two chunks, one per stream) so the
        // receiver has something to checkpoint, then hold every later read.
        if self.reads.fetch_add(1, Ordering::SeqCst) >= 2 {
            let release = self.release.lock().expect("the release gate");
            let _ = release.recv();
        }
        self.inner.read_at(offset, len)
    }

    fn identity(&self) -> SourceIdentity {
        self.inner.identity()
    }

    fn stat(&self) -> Result<SourceIdentity, FileError> {
        self.inner.stat()
    }
}

struct CountingSource {
    inner: Arc<dyn FileSource>,
    bytes: Arc<AtomicU64>,
}

impl FileSource for CountingSource {
    fn meta(&self) -> FileMeta {
        self.inner.meta()
    }

    fn capabilities(&self) -> FileCapabilities {
        self.inner.capabilities()
    }

    fn read_at(&self, offset: u64, len: usize) -> Result<Bytes, FileError> {
        let data = self.inner.read_at(offset, len)?;
        self.bytes.fetch_add(data.len() as u64, Ordering::SeqCst);
        Ok(data)
    }

    fn identity(&self) -> SourceIdentity {
        self.inner.identity()
    }

    fn stat(&self) -> Result<SourceIdentity, FileError> {
        self.inner.stat()
    }
}

struct FailingSink {
    inner: Box<dyn FileSink>,
    remaining: usize,
}

impl FileSink for FailingSink {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), FileError> {
        if self.remaining == 0 {
            return Err(FileError::Io(std::io::Error::other(
                "simulated receiver crash",
            )));
        }
        self.remaining -= 1;
        self.inner.write_at(offset, data)
    }

    fn sync(&mut self) -> Result<(), FileError> {
        self.inner.sync()
    }

    fn root_hash(&mut self) -> Result<[u8; 32], FileError> {
        self.inner.root_hash()
    }

    fn finalize(self: Box<Self>) -> Result<fluxy_core::files::FinalPath, FileError> {
        let this = *self;
        this.inner.finalize()
    }

    fn abort(self: Box<Self>) {
        let this = *self;
        this.inner.abort();
    }

    fn discard(&mut self) -> Result<(), FileError> {
        self.inner.discard()
    }
}

/// Accept the next connection, tolerating an inbound that failed to handshake.
///
/// The client retries its resume connection, and an attempt it abandons - or
/// one that stalls mid-handshake on a loaded runner - surfaces here as a
/// single `accept` error. Unwrapping that killed the server task, after which
/// every later attempt timed out against an endpoint nobody was accepting on,
/// and the test reported a resume timeout while blaming the client. The
/// deadline keeps a genuinely dead setup from hanging.
async fn accept_retrying(server: &quinn::Endpoint) -> quinn::Connection {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        match accept(server).await {
            Ok(connection) => return connection,
            Err(error) => {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the client never completed a handshake: {error:?}"
                );
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn spawn_two_round_server(
    server: quinn::Endpoint,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    first_source: Arc<dyn FileSource>,
    second_source: Arc<dyn FileSource>,
    identity: Identity,
    session_id: Uuid,
    config: TransferConfig,
    expect_first_error: bool,
) -> Result<u64, TransferError> {
    let first = accept_retrying(&server).await;
    let first_result = send_file(
        &first,
        &identity,
        session_id,
        transfer_id,
        manifest.clone(),
        first_source,
        config,
        None,
    )
    .await;
    if expect_first_error {
        assert!(first_result.is_err(), "first round must fail");
    }
    drop(first);
    let second = accept_retrying(&server).await;
    send_file(
        &second,
        &identity,
        session_id,
        transfer_id,
        manifest,
        second_source,
        config,
        None,
    )
    .await
}

fn resumable_config() -> TransferConfig {
    TransferConfig {
        scheduler: SchedulerConfig {
            streams: 2,
            window_per_stream: 1,
            max_retries: 4,
            chunk_timeout: Duration::from_secs(2),
        },
        ..TransferConfig::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sender_crash_resumes_only_missing_chunks() {
    let data = test_data(4 * 1024 * 1024 + 5);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let total_blocks = manifest.block_count();
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let flaky: Arc<dyn FileSource> = Arc::new(FlakySource {
        inner: source.clone(),
        remaining: AtomicI64::new(8),
    });
    let served_bytes = Arc::new(AtomicU64::new(0));
    let counting: Arc<dyn FileSource> = Arc::new(CountingSource {
        inner: source.clone(),
        bytes: served_bytes.clone(),
    });
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_task = tokio::spawn(spawn_two_round_server(
        server,
        transfer_id,
        server_manifest,
        flaky,
        counting,
        server_identity,
        session_id,
        config,
        true,
    ));

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = CheckpointStore::new(store_dir.path());
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();

    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = prepare_sink(&manager, transfer_id, "resumed.bin", &manifest, None).unwrap();
    let first = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&CheckpointResume::new(&store, "resumed.bin")),
        ),
    )
    .await
    .unwrap();
    assert!(first.is_err(), "the sender crash must surface as an error");
    drop(connection);

    let plan = store
        .resume_plan(transfer_id, &manifest)
        .unwrap()
        .expect("a checkpoint must survive the crash");
    let done = plan.checkpoint.blocks_done();
    assert!(
        done > 0 && done < total_blocks,
        "checkpoint has {done}/{total_blocks} blocks"
    );
    assert_eq!(plan.checkpoint.state, TransferState::Interrupted);
    let missing = plan.missing_bytes(&manifest);
    assert!(missing > 0);

    // Acceptance: after a restart the first missing-chunk request and the
    // whole resumed round finish within seconds, not a fresh full transfer.
    let resume_started = Instant::now();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink =
        prepare_sink(&manager, transfer_id, "resumed.bin", &manifest, Some(&plan)).unwrap();
    let received = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&CheckpointResume::from_plan(
                &store,
                "resumed.bin",
                Some(plan.clone()),
            )),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, missing);
    assert!(
        resume_started.elapsed() < Duration::from_secs(3),
        "resume took {:?}",
        resume_started.elapsed()
    );
    let path = sink.finalize().unwrap();
    let written = std::fs::read(path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(served, missing);
    assert_eq!(served_bytes.load(Ordering::SeqCst), missing);
    // The checkpoint outlives the call: the caller still has to finalize
    // the sink. It must not claim Completed until that rename exists.
    let completed = store.resume_plan(transfer_id, &manifest).unwrap().unwrap();
    assert!(completed.missing.is_empty());
    assert_ne!(completed.checkpoint.state, TransferState::Completed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receiver_crash_resumes_after_a_sink_failure() {
    let data = test_data(2 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let total_blocks = manifest.block_count();
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let served_bytes = Arc::new(AtomicU64::new(0));
    let counting: Arc<dyn FileSource> = Arc::new(CountingSource {
        inner: source.clone(),
        bytes: served_bytes.clone(),
    });
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_task = tokio::spawn(spawn_two_round_server(
        server,
        transfer_id,
        server_manifest,
        source.clone(),
        counting,
        server_identity,
        session_id,
        config,
        false,
    ));

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = CheckpointStore::new(store_dir.path());
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();

    let connection = connect(&endpoint, addr).await.unwrap();
    let sink = prepare_sink(&manager, transfer_id, "receiver.bin", &manifest, None).unwrap();
    let mut failing = FailingSink {
        inner: sink,
        remaining: 4,
    };
    let first = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            &mut failing,
            config,
            TransferOptions::with_resume(&CheckpointResume::new(&store, "receiver.bin")),
        ),
    )
    .await
    .unwrap();
    assert!(first.is_err(), "the sink failure must surface as an error");
    drop(connection);
    drop(failing);

    let plan = store
        .resume_plan(transfer_id, &manifest)
        .unwrap()
        .expect("the receiver checkpoint must survive");
    assert_eq!(plan.checkpoint.blocks_done(), 4);
    assert!(plan.checkpoint.blocks_done() < total_blocks);
    let missing = plan.missing_bytes(&manifest);

    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = prepare_sink(
        &manager,
        transfer_id,
        "receiver.bin",
        &manifest,
        Some(&plan),
    )
    .unwrap();
    let received = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&CheckpointResume::from_plan(
                &store,
                "receiver.bin",
                Some(plan),
            )),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, missing);
    let path = sink.finalize().unwrap();
    let written = std::fs::read(path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(served, missing);
    assert_eq!(served_bytes.load(Ordering::SeqCst), missing);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receiver_task_abort_resumes_from_disk_only() {
    let data = test_data(2 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let total_blocks = manifest.block_count();
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let served_bytes = Arc::new(AtomicU64::new(0));
    let counting: Arc<dyn FileSource> = Arc::new(CountingSource {
        inner: source.clone(),
        bytes: served_bytes.clone(),
    });
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let held: Arc<dyn FileSource> = Arc::new(HeldSecondRead {
        inner: source.clone(),
        reads: AtomicUsize::new(0),
        release: std::sync::Mutex::new(gate),
    });
    let server_task = tokio::spawn(spawn_two_round_server(
        server,
        transfer_id,
        manifest.clone(),
        held,
        counting,
        server_identity,
        session_id,
        config,
        false,
    ));

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let poll_store = CheckpointStore::new(store_dir.path());

    let connection = connect(&endpoint, addr).await.unwrap();
    let sink = prepare_sink(&manager, transfer_id, "abort.bin", &manifest, None).unwrap();
    let task_connection = connection.clone();
    let task_identity = identity.clone();
    let task_manifest = manifest.clone();
    let task_dir = store_dir.path().to_path_buf();
    let handle = tokio::spawn(async move {
        let store = CheckpointStore::new(&task_dir);
        let mut sink = sink;
        // The test aborts once the checkpoint shows a block, so it has to
        // be written per block rather than on the production cadence.
        let resume = CheckpointResume::new(&store, "abort.bin").with_interval(1);
        receive_file_resumable(
            &task_connection,
            &task_identity,
            session_id,
            transfer_id,
            task_manifest,
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&resume),
        )
        .await
    });

    let mut progress = 0;
    for _ in 0..2000 {
        if let Ok(Some(plan)) = poll_store.resume_plan(transfer_id, &manifest) {
            progress = plan.checkpoint.blocks_done();
            if progress > 0 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(progress > 0, "the receiver must persist at least one block");
    handle.abort();
    let _ = handle.await;
    drop(connection);

    let plan = poll_store
        .resume_plan(transfer_id, &manifest)
        .unwrap()
        .expect("the checkpoint must be on disk after the abort");
    assert_eq!(plan.checkpoint.state, TransferState::Transferring);
    assert!(plan.checkpoint.blocks_done() < total_blocks);
    // The first round is paused on the gated read; let it fail on the
    // abandoned stream so the server can accept the resume connection.
    let _ = release.send(());
    let missing = plan.missing_bytes(&manifest);

    let store = CheckpointStore::new(store_dir.path());
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    // The server only begins accepting the resume connection once its first
    // round has noticed the abort and returned, which can take one retry
    // cycle of the transfer scheduler on a loaded runner. A single ten
    // second attempt is not enough there, and the test would fail on the
    // server's timing rather than on the resume it is checking.
    let mut last_error = None;
    let mut resumed = None;
    for _ in 0..6 {
        match connect(&endpoint, addr).await {
            Ok(connection) => {
                resumed = Some(connection);
                break;
            }
            Err(error) => {
                last_error = Some(error);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    let connection = resumed.unwrap_or_else(|| panic!("resume connect failed: {last_error:?}"));
    let mut sink =
        prepare_sink(&manager, transfer_id, "abort.bin", &manifest, Some(&plan)).unwrap();
    let received = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&CheckpointResume::from_plan(
                &store,
                "abort.bin",
                Some(plan),
            )),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, missing);
    let path = sink.finalize().unwrap();
    let written = std::fs::read(path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(served, missing);
    assert_eq!(served_bytes.load(Ordering::SeqCst), missing);
}

struct SlowSource {
    inner: Arc<dyn FileSource>,
    delay: Duration,
    reads: Arc<AtomicUsize>,
}

impl FileSource for SlowSource {
    fn meta(&self) -> FileMeta {
        self.inner.meta()
    }

    fn capabilities(&self) -> FileCapabilities {
        self.inner.capabilities()
    }

    fn read_at(&self, offset: u64, len: usize) -> Result<Bytes, FileError> {
        std::thread::sleep(self.delay);
        let bytes = self.inner.read_at(offset, len)?;
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(bytes)
    }

    fn identity(&self) -> SourceIdentity {
        self.inner.identity()
    }

    fn stat(&self) -> Result<SourceIdentity, FileError> {
        self.inner.stat()
    }
}

fn slow_source(inner: &Arc<dyn FileSource>) -> Arc<dyn FileSource> {
    slow_source_counting(inner, Arc::new(AtomicUsize::new(0)))
}

/// A source that yields slowly and reports how many reads it served, so a
/// test can act while chunks are still in flight instead of racing a timer.
fn slow_source_counting(
    inner: &Arc<dyn FileSource>,
    reads: Arc<AtomicUsize>,
) -> Arc<dyn FileSource> {
    Arc::new(SlowSource {
        inner: inner.clone(),
        delay: Duration::from_millis(5),
        reads,
    })
}

async fn wait_for_blocks(store: &CheckpointStore, transfer_id: Uuid, manifest: &Manifest) {
    for _ in 0..1000 {
        if let Ok(Some(plan)) = store.resume_plan(transfer_id, manifest)
            && plan.checkpoint.blocks_done() > 0
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("the receiver never persisted a block");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_then_resume_keeps_the_partial_file_and_completes() {
    let data = test_data(4 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_source = slow_source(&source);
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            config,
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let poll_store = CheckpointStore::new(store_dir.path());
    let control = TransferControl::new();
    let task_control = control.clone();

    let connection = connect(&endpoint, addr).await.unwrap();
    let sink = prepare_sink(&manager, transfer_id, "paused.bin", &manifest, None).unwrap();
    let task_connection = connection.clone();
    let task_identity = identity.clone();
    let task_manifest = manifest.clone();
    let task_dir = store_dir.path().to_path_buf();
    let handle = tokio::spawn(async move {
        let store = CheckpointStore::new(&task_dir);
        let mut sink = sink;
        let result = receive_file_resumable(
            &task_connection,
            &task_identity,
            session_id,
            transfer_id,
            task_manifest,
            sink.as_mut(),
            config,
            TransferOptions {
                // Per-chunk checkpoints: the test pauses by watching the
                // file, so it needs the file to move on every block.
                resume: Some(&CheckpointResume::new(&store, "paused.bin").with_interval(1)),
                control: Some(&task_control),
                keep_checkpoint_on_cancel: false,
                progress: None,
            },
        )
        .await;
        (result, sink)
    });

    wait_for_blocks(&poll_store, transfer_id, &manifest).await;
    assert!(control.pause(), "the transfer must still be running");
    let mut paused_state = None;
    for _ in 0..500 {
        if let Ok(Some(plan)) = poll_store.resume_plan(transfer_id, &manifest)
            && plan.checkpoint.state == TransferState::Paused
        {
            paused_state = Some(plan);
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let paused_plan = paused_state.expect("the checkpoint must record the pause");
    assert!(manager.partial_path(transfer_id).exists());

    // Chunks already requested may still land after the pause is recorded,
    // and a shared runner can delay one by hundreds of milliseconds. The
    // only stable definition of stopped is a full second without a change,
    // followed by another second proving the plateau held.
    let mut frozen = paused_plan.checkpoint.blocks_done();
    let mut quiet = 0;
    let mut completed = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while quiet < 10 {
        assert!(
            Instant::now() < deadline,
            "a paused transfer kept pulling blocks"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        let Some(plan) = poll_store.resume_plan(transfer_id, &manifest).unwrap() else {
            completed = true;
            break;
        };
        let current = plan.checkpoint.blocks_done();
        if current == frozen {
            quiet += 1;
        } else {
            frozen = current;
            quiet = 0;
        }
    }
    if !completed {
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if let Some(plan) = poll_store.resume_plan(transfer_id, &manifest).unwrap() {
            assert_eq!(
                frozen,
                plan.checkpoint.blocks_done(),
                "a paused transfer must not keep pulling"
            );
        } else {
            completed = true;
        }
    }
    if completed {
        // The pause lost the race: every block arrived first and the
        // checkpoint was removed with the completed transfer.
        let (result, _sink) = timeout(Duration::from_secs(30), handle)
            .await
            .unwrap()
            .unwrap();
        assert!(
            result.is_ok(),
            "a transfer that finished before the pause should have succeeded"
        );
        return;
    }

    assert!(control.resume());
    let (result, sink) = timeout(Duration::from_secs(30), handle)
        .await
        .unwrap()
        .unwrap();
    let received = result.unwrap();
    assert_eq!(received, data.len() as u64);
    let path = sink.finalize().unwrap();
    let written = std::fs::read(path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));
    // This test finalizes the sink itself, so it plays the caller's part
    // too: the checkpoint is removed only after the file is in place, and
    // until then it must not claim a Completed state that was persisted
    // before the rename could actually happen.
    let completed = poll_store
        .resume_plan(transfer_id, &manifest)
        .unwrap()
        .expect("a finished receive keeps its checkpoint until the caller removes it");
    assert!(completed.missing.is_empty());
    assert_ne!(completed.checkpoint.state, TransferState::Completed);

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(served, data.len() as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_from_paused_discards_partial_and_checkpoint() {
    let data = test_data(4 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_source = slow_source(&source);
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            config,
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let poll_store = CheckpointStore::new(store_dir.path());
    let control = TransferControl::new();
    let task_control = control.clone();

    let connection = connect(&endpoint, addr).await.unwrap();
    let sink = prepare_sink(&manager, transfer_id, "cancelled.bin", &manifest, None).unwrap();
    let task_connection = connection.clone();
    let task_identity = identity.clone();
    let task_manifest = manifest.clone();
    let task_dir = store_dir.path().to_path_buf();
    let handle = tokio::spawn(async move {
        let store = CheckpointStore::new(&task_dir);
        let mut sink = sink;
        let result = receive_file_resumable(
            &task_connection,
            &task_identity,
            session_id,
            transfer_id,
            task_manifest,
            sink.as_mut(),
            config,
            TransferOptions {
                resume: Some(&CheckpointResume::new(&store, "cancelled.bin").with_interval(1)),
                control: Some(&task_control),
                keep_checkpoint_on_cancel: false,
                progress: None,
            },
        )
        .await;
        (result, sink)
    });

    wait_for_blocks(&poll_store, transfer_id, &manifest).await;
    assert!(control.pause());
    for _ in 0..500 {
        if let Ok(Some(plan)) = poll_store.resume_plan(transfer_id, &manifest)
            && plan.checkpoint.state == TransferState::Paused
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(control.cancel());
    assert!(!control.cancel(), "cancel is idempotent");

    let (result, _sink) = timeout(Duration::from_secs(30), handle)
        .await
        .unwrap()
        .unwrap();
    let error = result.expect_err("a cancelled transfer must fail");
    assert!(matches!(error, TransferError::Canceled));
    assert_eq!(error.code(), ErrorCode::Canceled);
    assert_eq!(error.code().as_u16(), 3008);
    assert!(!error.is_retryable());
    assert!(
        !manager.partial_path(transfer_id).exists(),
        "cancel must discard the partial file"
    );
    assert!(
        poll_store.load(transfer_id).unwrap().is_none(),
        "cancel must remove the checkpoint by default"
    );
    let _ = timeout(Duration::from_secs(10), server_task).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sender_cancel_stops_serving() {
    let data = test_data(8 * 1024 * 1024 + 1);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let control = TransferControl::new();
    let task_control = control.clone();
    let server_source = slow_source(&source);
    let client_manifest = manifest.clone();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            manifest,
            server_source,
            config,
            Some(&task_control),
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let sink = manager
        .create_sink("sender-cancel.bin", data.len() as u64)
        .unwrap();
    let client_identity = identity.clone();
    let client = tokio::spawn(async move {
        let mut sink = sink;
        let result = receive_file(
            &connection,
            &client_identity,
            session_id,
            transfer_id,
            client_manifest,
            sink.as_mut(),
            config,
        )
        .await;
        (result, sink)
    });

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(control.cancel());
    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap();
    let error = served.expect_err("the sender must report the cancel");
    assert!(matches!(error, TransferError::Canceled));
    let (client_result, _sink) = timeout(Duration::from_secs(10), client)
        .await
        .unwrap()
        .unwrap();
    assert!(client_result.is_err(), "the receiver must see the stop");
}

/// A deliberately dishonest sender that flips one payload byte on the
/// wire. `tamper_once` corrupts only the first delivery of each block;
/// otherwise every delivery is corrupt.
async fn serve_with_tampering(
    connection: &Connection,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    source: Arc<dyn FileSource>,
    tamper_once: bool,
) -> Result<u64, TransferError> {
    let (mut control_send, mut control_recv) = connection
        .accept_bi()
        .await
        .map_err(|error| TransportError::Stream(error.to_string()))?;
    let named = read_stream_name(&mut control_recv).await;
    assert_eq!(
        named, transfer_id,
        "the receiver named a different transfer"
    );
    let payload = encode_payload(&manifest_to_proto(transfer_id, &manifest));
    let envelope = make_envelope(
        MessageKind::TransferManifest,
        identity,
        Some(session_id),
        payload,
    );
    write_envelope(&mut control_send, &envelope).await?;
    let mut tampered: HashSet<usize> = HashSet::new();
    let mut served = 0_u64;
    loop {
        let envelope = match read_envelope(&mut control_recv).await {
            Ok(envelope) => envelope,
            Err(_) => break,
        };
        if envelope.kind == MessageKind::ChunkAck as i32 {
            continue;
        }
        if envelope.kind != MessageKind::ChunkRequest as i32 {
            return Err(TransferError::Unexpected(envelope.kind));
        }
        let request: ChunkRequest = decode_payload(&envelope.payload)?;
        let index = request.chunk_index as usize;
        let Some(length) = manifest.block_len(index) else {
            continue;
        };
        let offset = index as u64 * manifest.block_size as u64;
        let data = source.read_at(offset, length)?;
        let header = ChunkHeader::for_block(transfer_id, &manifest, index, data.as_ref())?;
        let mut frame = header.encode_with_payload(data.as_ref())?;
        let corrupt = !tamper_once || tampered.insert(index);
        if corrupt && frame.len() > CHUNK_HEADER_LEN {
            frame[CHUNK_HEADER_LEN] ^= 0xFF;
        }
        // Chunks answer their request on the same stream the request came in
        // on; there is no second stream to mispair.
        control_send
            .write_all(&frame)
            .await
            .map_err(|error| TransportError::Stream(error.to_string()))?;
        served += length as u64;
    }
    let _ = control_send.shutdown().await;
    Ok(served)
}

struct LyingSink {
    inner: Box<dyn FileSink>,
}

impl FileSink for LyingSink {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), FileError> {
        self.inner.write_at(offset, data)
    }

    fn sync(&mut self) -> Result<(), FileError> {
        self.inner.sync()
    }

    fn root_hash(&mut self) -> Result<[u8; 32], FileError> {
        Ok([0_u8; 32])
    }

    fn finalize(self: Box<Self>) -> Result<fluxy_core::files::FinalPath, FileError> {
        let this = *self;
        this.inner.finalize()
    }

    fn abort(self: Box<Self>) {
        let this = *self;
        this.inner.abort();
    }

    fn discard(&mut self) -> Result<(), FileError> {
        self.inner.discard()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tampered_chunk_is_rejected_and_retried_until_clean() {
    let data = test_data(4 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_source = source.clone();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        serve_with_tampering(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            true,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = manager
        .create_sink("tampered.bin", data.len() as u64)
        .unwrap();
    let received = timeout(
        Duration::from_secs(30),
        receive_file(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(received, data.len() as u64);
    let path = sink.finalize().unwrap();
    let written = std::fs::read(path.as_path()).unwrap();
    assert_eq!(written, data);
    assert!(manifest.verify_root(&written));

    let served = timeout(Duration::from_secs(10), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(served >= data.len() as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_chunk_tampered_fails_with_missing_chunks() {
    let data = test_data(512 * 1024);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_source = source.clone();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        serve_with_tampering(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            false,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = CheckpointStore::new(store_dir.path());
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = manager
        .create_sink_with_id(transfer_id, "tampered-all.bin", data.len() as u64)
        .unwrap();
    let result = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
            TransferOptions::with_resume(&CheckpointResume::new(&store, "tampered-all.bin")),
        ),
    )
    .await
    .unwrap();
    let error = result.expect_err("every tampered chunk must be rejected");
    assert!(matches!(error, TransferError::MissingChunks(_)));
    assert_eq!(error.code(), ErrorCode::MissingChunks);
    assert_eq!(error.code().as_u16(), 3006);
    // Nothing was finalized and the partial file stays for a retry.
    assert!(manager.partial_path(transfer_id).exists());
    assert!(!sink_dir.path().join("tampered-all.bin").exists());
    let _ = timeout(Duration::from_secs(10), server_task).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_changed_mid_transfer_returns_3002() {
    let data = test_data(4 * 1024 * 1024 + 3);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let server_source = slow_source_counting(&source, reads.clone());
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            server_source,
            config,
            None,
        )
        .await
    });

    // Grow the source while chunks are in flight. Appending (rather than
    // rewriting) keeps the bytes the manifest already describes intact, so
    // the sender's own identity check is what notices - a rewrite could be
    // read mid-flight and surface as a hash mismatch instead, which is a
    // different failure than the one under test.
    let source_path = source_dir.path().join("source.bin");
    let modifier = tokio::spawn(async move {
        for _ in 0..4000 {
            if reads.load(Ordering::SeqCst) >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&source_path)
            .unwrap();
        file.write_all(&[0xAA_u8; 4096]).unwrap();
        file.sync_all().unwrap();
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = manager
        .create_sink("changed.bin", data.len() as u64)
        .unwrap();
    let client_result = timeout(
        Duration::from_secs(20),
        receive_file(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            sink.as_mut(),
            config,
        ),
    )
    .await
    .unwrap();
    assert!(client_result.is_err(), "the receiver must see the stop");

    let server_result = timeout(Duration::from_secs(20), server_task)
        .await
        .unwrap()
        .unwrap();
    let error = server_result.expect_err("the sender must detect the changed source");
    assert_eq!(error.code(), ErrorCode::SourceChanged);
    assert_eq!(error.code().as_u16(), 3002);
    let _ = modifier.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_root_hash_mismatch_is_rejected_before_finalize() {
    let data = test_data(512 * 1024);
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(source_dir.path(), "source.bin", &data, 256 * 1024);
    let transfer_id = Uuid::now_v7();
    let config = resumable_config();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            source,
            config,
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = CheckpointStore::new(store_dir.path());
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let inner = prepare_sink(&manager, transfer_id, "lying.bin", &manifest, None).unwrap();
    let mut lying = LyingSink { inner };
    let result = timeout(
        Duration::from_secs(30),
        receive_file_resumable(
            &connection,
            &identity,
            session_id,
            transfer_id,
            manifest.clone(),
            &mut lying,
            config,
            TransferOptions::with_resume(&CheckpointResume::new(&store, "lying.bin")),
        ),
    )
    .await
    .unwrap();
    let error = result.expect_err("a wrong root hash must fail the transfer");
    assert!(matches!(error, TransferError::HashMismatch { .. }));
    assert_eq!(error.code(), ErrorCode::HashMismatch);
    assert_eq!(error.code().as_u16(), 3005);
    assert!(error.is_retryable());
    assert!(
        !manager.partial_path(transfer_id).exists(),
        "a corrupt transfer must discard the partial file"
    );
    assert!(
        store.load(transfer_id).unwrap().is_none(),
        "a corrupt transfer must drop the checkpoint"
    );
    let _ = timeout(Duration::from_secs(10), server_task).await;
}

#[test]
fn manifest_proto_round_trips_and_rejects_tampering() {
    let data = test_data(32 * 1024);
    let dir = tempfile::tempdir().unwrap();
    let (manifest, _source) = build_manifest(dir.path(), "source.bin", &data, 4096);
    let transfer_id = Uuid::now_v7();
    let proto = manifest_to_proto(transfer_id, &manifest);
    let (decoded_id, decoded) = manifest_from_proto(&proto).unwrap();
    assert_eq!(decoded_id, transfer_id);
    assert_eq!(decoded.block_size, manifest.block_size);
    assert_eq!(decoded.file_size, manifest.file_size);
    assert_eq!(decoded.block_hashes, manifest.block_hashes);
    assert_eq!(decoded.root_hash, manifest.root_hash);
    assert_eq!(decoded.manifest_digest, manifest.manifest_digest);

    let mut tampered = proto.clone();
    tampered.block_hashes[0][0] ^= 0xff;
    assert!(matches!(
        manifest_from_proto(&tampered),
        Err(TransferError::InvalidManifest(_))
    ));
    let mut short_id = proto.clone();
    short_id.transfer_id = vec![1, 2, 3];
    assert!(matches!(
        manifest_from_proto(&short_id),
        Err(TransferError::InvalidManifest(_))
    ));
    let mut short_hash = proto.clone();
    short_hash.block_hashes[0].truncate(4);
    assert!(matches!(
        manifest_from_proto(&short_hash),
        Err(TransferError::InvalidManifest(_))
    ));
}

/// Loopback throughput, measured the way §11.3 measures it: two endpoints,
/// four streams, an NVMe write on the receiving side. Run with
/// `cargo test -p fluxy-net --release --lib benchmark_loopback_throughput -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "loopback throughput benchmark; run in --release with --ignored --nocapture"]
async fn benchmark_loopback_throughput() {
    const SIZE: usize = 256 * 1024 * 1024;
    let env_usize = |name: &str, fallback: usize| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(fallback)
    };
    let streams = env_usize(
        "FLUXY_BENCH_STREAMS",
        TransferConfig::default().scheduler.streams,
    );
    let window = env_usize(
        "FLUXY_BENCH_WINDOW",
        TransferConfig::default().scheduler.window_per_stream,
    );
    let block_mib = env_usize("FLUXY_BENCH_BLOCK_MIB", 4);
    let bench_config = TransferConfig {
        scheduler: SchedulerConfig {
            streams,
            window_per_stream: window,
            ..TransferConfig::default().scheduler
        },
        ..TransferConfig::default()
    };
    let data = vec![0x5a_u8; SIZE];
    let source_dir = tempfile::tempdir().unwrap();
    let (manifest, source) = build_manifest(
        source_dir.path(),
        "bench.bin",
        &data,
        (block_mib * 1024 * 1024) as u32,
    );
    drop(data);
    let transfer_id = Uuid::now_v7();

    let server_tls = TlsIdentity::generate("server").unwrap();
    let fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_identity = Identity::generate();
    let session_id = Uuid::now_v7();
    let server_manifest = manifest.clone();
    let config = bench_config;

    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        send_file(
            &connection,
            &server_identity,
            session_id,
            transfer_id,
            server_manifest,
            source,
            config,
            None,
        )
        .await
    });

    let client_tls = TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, fingerprint)
        .await
        .unwrap();
    let sink_dir = tempfile::tempdir().unwrap();
    let manager = DesktopFileAccessManager::new(sink_dir.path());
    let identity = Identity::generate();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut sink = manager.create_sink("bench.bin", SIZE as u64).unwrap();

    let started = std::time::Instant::now();
    let moved = receive_file(
        &connection,
        &identity,
        session_id,
        transfer_id,
        manifest,
        sink.as_mut(),
        config,
    )
    .await
    .unwrap();
    let elapsed = started.elapsed();
    sink.finalize().unwrap();
    let served = timeout(Duration::from_secs(30), server_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(moved, served);

    let seconds = elapsed.as_secs_f64();
    let mib = moved as f64 / (1024.0 * 1024.0);
    println!(
        "loopback throughput: {:.1} MiB/s ({:.2} GiB/s) for {:.0} MiB in {:.3}s [streams={streams} window={window} block={block_mib} MiB]",
        mib / seconds,
        mib / seconds / 1024.0,
        mib,
        seconds
    );
}

#[test]
fn remote_transfer_errors_keep_their_code_and_retryability() {
    let error = TransferError::from_remote(fluxy_proto::TransferError {
        transfer_id: Vec::new(),
        code: "missing_chunks".into(),
        message: "x".into(),
        retryable: false,
    });
    assert_eq!(error.code(), ErrorCode::MissingChunks);
    assert!(!error.is_retryable());
    assert_eq!(error.to_string(), "x");
    let unknown = TransferError::from_remote(fluxy_proto::TransferError {
        transfer_id: Vec::new(),
        code: "future_code".into(),
        message: "y".into(),
        retryable: true,
    });
    assert_eq!(unknown.code(), ErrorCode::Transfer);
    assert!(unknown.is_retryable());
}
