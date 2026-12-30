use super::*;
use fluxy_app::AppPaths;

fn runtime() -> (Arc<TransferRuntime>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let engine = Engine::load(paths).unwrap();
    let hub = Arc::new(EventHub::new());
    (TransferRuntime::new(Arc::new(Mutex::new(engine)), hub), dir)
}

fn record(direction: TransferDirection, name: &str, size: u64) -> Arc<TransferRecord> {
    Arc::new(TransferRecord::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        "Peer".into(),
        direction,
        name.into(),
        size,
        1,
    ))
}

#[test]
fn progress_throttle_coalesces_to_the_interval() {
    let start = Instant::now();
    let mut throttle = ProgressThrottle::new(Duration::from_millis(100));
    assert!(throttle.ready(start));
    assert!(!throttle.ready(start + Duration::from_millis(50)));
    assert!(!throttle.ready(start + Duration::from_millis(99)));
    assert!(throttle.ready(start + Duration::from_millis(100)));
    assert!(!throttle.ready(start + Duration::from_millis(150)));
    assert!(throttle.ready(start + Duration::from_millis(200)));
}

#[test]
fn a_thousand_progress_updates_emit_at_most_one_per_interval() {
    let start = Instant::now();
    let mut throttle = ProgressThrottle::new(PROGRESS_THROTTLE);
    let mut emitted = 0;
    for step in 0..1000 {
        let now = start + Duration::from_millis(step);
        if throttle.ready(now) {
            emitted += 1;
        }
    }
    // One second of 1 ms updates must coalesce to about ten events.
    assert!((10..=11).contains(&emitted), "emitted {emitted}");
}

#[test]
fn speed_meter_smooths_a_burst() {
    let start = Instant::now();
    let mut meter = SpeedMeter::new();
    assert_eq!(meter.sample(0, start), 0);
    // 1 MiB in 100 ms is 10 MiB/s.
    // 3 MiB over 300 ms is 10 MiB/s, and 300 ms clears the
    // MIN_SAMPLE_SECONDS floor that the 100 ms sample used to sit below.
    let first = meter.sample(3 * 1024 * 1024, start + Duration::from_millis(300));
    assert_eq!(first, 10 * 1024 * 1024);
    // A stalled window pulls the smoothed rate down without jumping to 0.
    let second = meter.sample(3 * 1024 * 1024, start + Duration::from_millis(900));
    assert!(second < first);
    assert!(second > 0);
}

#[test]
fn completion_and_failure_notify_but_a_cancel_does_not() {
    let (wired, _dir) = runtime();
    let notifier = Arc::new(Notifier::default());
    wired.attach_notifier(notifier.clone());

    let done = record(TransferDirection::Receive, "report.bin", 10);
    wired.complete(&done);
    assert_eq!(done.state(), TransferState::Completed);
    assert_eq!(notifier.attempts(), vec!["transfer_completed"]);

    let failed = record(TransferDirection::Send, "notes.txt", 10);
    wired.fail_with(
        &failed,
        TransferFailure {
            code: "disk_full".into(),
            code_number: 3004,
            message: "no space left on device".into(),
            retryable: true,
        },
    );
    assert_eq!(
        notifier.attempts(),
        vec!["transfer_completed", "transfer_failed"]
    );

    // A cancel is a user decision, not an outcome worth interrupting for.
    let cancelled = record(TransferDirection::Send, "movie.mkv", 10);
    wired.cancelled(&cancelled);
    assert_eq!(
        notifier.attempts(),
        vec!["transfer_completed", "transfer_failed"]
    );

    // Without a notifier the same transitions stay silent.
    let (bare, _dir) = runtime();
    let quiet = record(TransferDirection::Receive, "quiet.bin", 10);
    bare.complete(&quiet);
    assert_eq!(notifier.attempts().len(), 2);
}

#[test]
fn register_file_returns_an_opaque_handle() {
    let (runtime, dir) = runtime();
    let path = dir.path().join("report.bin");
    std::fs::write(&path, b"hello").unwrap();
    let view = runtime.register_file(path.to_str().unwrap()).unwrap();
    assert_eq!(view.name, "report.bin");
    assert_eq!(view.size, 5);
    assert!(Uuid::parse_str(&view.file_id).is_ok());
    // The registry keeps the path; the IPC view never exposes it.
    assert!(!format!("{view:?}").contains(dir.path().to_str().unwrap()));
    assert_eq!(lock(&runtime.files).len(), 1);
}

#[test]
fn registered_file_handles_are_bounded_but_referenced_ones_survive() {
    let (runtime, dir) = runtime();
    let path = dir.path().join("keep.bin");
    std::fs::write(&path, b"keep").unwrap();
    let view = runtime.register_file(path.to_str().unwrap()).unwrap();
    let keep_id = Uuid::parse_str(&view.file_id).unwrap();
    let keep = lock(&runtime.files).get(&keep_id).cloned().unwrap();
    let record = record(TransferDirection::Send, "keep.bin", 4);
    *lock(&record.source) = Some(SourcePlan {
        handle: keep.handle,
        source_key: keep.source_key,
    });
    runtime.insert(record);

    for index in 0..=MAX_REGISTERED_FILES {
        lock(&runtime.files).insert(
            Uuid::now_v7(),
            RegisteredFile {
                source_key: format!("stale-{index}"),
                handle: FileHandleId::default(),
                name: "stale.bin".into(),
                size: 1,
            },
        );
    }
    runtime.prune_registered_files();
    let files = lock(&runtime.files);
    assert!(files.len() <= MAX_REGISTERED_FILES);
    assert!(files.contains_key(&keep_id));
}

#[derive(Default)]
struct CountingManager {
    unregistered: Mutex<Vec<FileHandleId>>,
}

impl FileAccessManager for CountingManager {
    fn register_source(&self, _: FileReference) -> Result<FileHandleId, fluxy_core::FileError> {
        unimplemented!()
    }

    fn open_source(&self, _: FileHandleId) -> Result<Box<dyn FileSource>, fluxy_core::FileError> {
        unimplemented!()
    }

    fn create_sink_with_id(
        &self,
        _: Uuid,
        _: &str,
        _: u64,
    ) -> Result<Box<dyn fluxy_core::FileSink>, fluxy_core::FileError> {
        unimplemented!()
    }

    fn resume_sink(
        &self,
        _: Uuid,
        _: &str,
        _: u64,
        _: &[(u64, u64)],
    ) -> Result<Box<dyn fluxy_core::FileSink>, fluxy_core::FileError> {
        unimplemented!()
    }

    fn export(&self, _: &std::path::Path) -> Result<(), fluxy_core::FileError> {
        unimplemented!()
    }

    fn unregister_source(&self, id: FileHandleId) {
        self.unregistered.lock().unwrap().push(id);
    }
}

#[test]
fn pruned_registered_files_release_their_manager_handles() {
    let (runtime, _dir) = runtime();
    let manager = Arc::new(CountingManager::default());
    runtime.set_manager(manager.clone());
    let mut handles = Vec::new();
    for index in 0..=MAX_REGISTERED_FILES {
        let handle = FileHandleId::default();
        handles.push(handle);
        lock(&runtime.files).insert(
            Uuid::now_v7(),
            RegisteredFile {
                source_key: format!("picked-{index}"),
                handle,
                name: "picked.bin".into(),
                size: 1,
            },
        );
    }
    runtime.prune_registered_files();
    let dropped = manager.unregistered.lock().unwrap();
    assert_eq!(dropped.len(), 1);
    assert!(handles.contains(&dropped[0]));
}

#[test]
fn pruning_keeps_handles_pinned_by_an_in_flight_batch() {
    let (runtime, _dir) = runtime();
    let manager = Arc::new(CountingManager::default());
    runtime.set_manager(manager.clone());
    let pinned_handle = FileHandleId::default();
    let pinned_id = Uuid::now_v7();
    lock(&runtime.files).insert(
        pinned_id,
        RegisteredFile {
            source_key: "pinned".into(),
            handle: pinned_handle,
            name: "pinned.bin".into(),
            size: 1,
        },
    );
    lock(&runtime.pending).insert(pinned_handle, 1);
    for index in 0..=MAX_REGISTERED_FILES {
        lock(&runtime.files).insert(
            Uuid::now_v7(),
            RegisteredFile {
                source_key: format!("picked-{index}"),
                handle: FileHandleId::default(),
                name: "picked.bin".into(),
                size: 1,
            },
        );
    }
    runtime.prune_registered_files();

    assert!(lock(&runtime.files).contains_key(&pinned_id));
    let dropped = manager.unregistered.lock().unwrap();
    assert_eq!(dropped.len(), 2);
    assert!(!dropped.contains(&pinned_handle));
}

#[test]
fn discarding_registered_descriptor_releases_the_manager_handle() {
    let (runtime, dir) = runtime();
    let manager = Arc::new(fluxy_core::files::AndroidFileAccessManager::new(
        dir.path().join("received"),
    ));
    runtime.set_manager(manager.clone());
    let path = dir.path().join("picked.bin");
    std::fs::write(&path, b"hello").unwrap();
    let file = std::fs::File::open(&path).unwrap();
    let view = runtime
        .register_descriptor_source("content://picked".into(), file, "picked.bin".into(), None)
        .unwrap();
    let id = Uuid::parse_str(&view.file_id).unwrap();
    let handle = lock(&runtime.files).get(&id).unwrap().handle;
    assert!(manager.open_source(handle).is_ok());

    runtime.discard_registered_file(&view.file_id);

    assert!(!lock(&runtime.files).contains_key(&id));
    assert!(manager.open_source(handle).is_err());
}

#[test]
fn folder_selections_are_bounded_but_an_active_batch_survives() {
    let (runtime, dir) = runtime();
    let root = dir.path().join("album");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("photo.jpg"), b"x").unwrap();
    let view = runtime.register_folder(root.to_str().unwrap()).unwrap();
    let keep_id = Uuid::parse_str(&view.folder_id).unwrap();
    let record = Arc::new(
        TransferRecord::new(
            Uuid::now_v7(),
            Uuid::now_v7(),
            "Peer".into(),
            TransferDirection::Send,
            "photo.jpg".into(),
            1,
            1,
        )
        .with_batch(BatchTag {
            batch_id: keep_id,
            root_name: "album".into(),
            relative_path: "photo.jpg".into(),
        }),
    );
    runtime.insert(record);

    for _ in 0..=MAX_FOLDER_SELECTIONS {
        runtime.register_folder(root.to_str().unwrap()).unwrap();
    }
    runtime.prune_folder_selections();
    let folders = lock(&runtime.folders);
    assert!(folders.len() <= MAX_FOLDER_SELECTIONS);
    assert!(folders.contains_key(&keep_id));
}

#[test]
fn batch_roots_are_bounded_but_a_referenced_batch_survives() {
    let (runtime, dir) = runtime();
    let keep_id = Uuid::now_v7();
    lock(&runtime.batches).insert(
        keep_id,
        BatchRoot {
            root: dir.path().join("keep"),
            mtimes: std::collections::HashMap::new(),
        },
    );
    let record = Arc::new(
        TransferRecord::new(
            Uuid::now_v7(),
            Uuid::now_v7(),
            "Peer".into(),
            TransferDirection::Receive,
            "in-batch.bin".into(),
            1,
            1,
        )
        .with_group(keep_id),
    );
    runtime.insert(record);
    for index in 0..=MAX_BATCH_ROOTS {
        lock(&runtime.batches).insert(
            Uuid::now_v7(),
            BatchRoot {
                root: dir.path().join(format!("old-{index}")),
                mtimes: std::collections::HashMap::new(),
            },
        );
    }
    runtime.prune_batch_roots();
    let batches = lock(&runtime.batches);
    assert!(batches.len() <= MAX_BATCH_ROOTS);
    assert!(batches.contains_key(&keep_id));
}

#[test]
fn terminal_record_history_is_bounded_but_active_records_survive() {
    let (runtime, _dir) = runtime();
    let active = record(TransferDirection::Send, "still-running.bin", 1);
    runtime.insert(active.clone());
    for index in 0..MAX_TRANSFER_RECORDS + 10 {
        let record = record(TransferDirection::Send, &format!("done-{index}.bin"), 1);
        record.set_state(TransferState::Completed);
        runtime.insert(record);
    }
    let records = lock(&runtime.records);
    assert!(records.len() <= MAX_TRANSFER_RECORDS);
    assert!(records.contains_key(&active.transfer_id));
}

#[test]
fn register_file_rejects_a_directory_and_a_missing_path() {
    let (runtime, dir) = runtime();
    assert!(runtime.register_file(dir.path().to_str().unwrap()).is_err());
    assert!(
        runtime
            .register_file(dir.path().join("nope.bin").to_str().unwrap())
            .is_err()
    );
}

#[test]
fn deleting_the_file_of_a_live_transfer_is_refused() {
    let (runtime, dir) = runtime();
    let path = dir.path().join("live.bin");
    std::fs::write(&path, b"payload").unwrap();
    let view = runtime.register_file(path.to_str().unwrap()).unwrap();
    let file_id = Uuid::parse_str(&view.file_id).unwrap();
    let handle = lock(&runtime.files)
        .get(&file_id)
        .expect("register_file keeps the entry")
        .handle;

    let live = record(TransferDirection::Send, "live.bin", 7);
    *lock(&live.source) = Some(SourcePlan {
        handle,
        source_key: path.to_string_lossy().into_owned(),
    });
    // A send that is moving owns the read handle: deleting its file would
    // unlink the user's original mid-transfer.
    live.set_state(TransferState::Transferring);
    runtime.insert(live.clone());

    let error = runtime
        .delete_file(&live.transfer_id.to_string())
        .expect_err("a live transfer must not release its file");
    assert_eq!(error.code, "transfer_active");
    assert!(path.exists(), "the file a sender is reading must survive");

    // The same action is what the card offers once the row is terminal.
    live.set_state(TransferState::Completed);
    runtime.delete_file(&live.transfer_id.to_string()).unwrap();
    assert!(!path.exists());
}

#[test]
fn restore_discards_a_checkpoint_that_cannot_be_resumed() {
    let (runtime, _dir) = runtime();
    let id = Uuid::now_v7();
    let progress = runtime.checkpoints.progress_path(id);
    std::fs::create_dir_all(progress.parent().unwrap()).unwrap();
    std::fs::write(&progress, b"half a checkpoint").unwrap();

    runtime.restore_interrupted();

    assert!(lock(&runtime.records).is_empty(), "nothing to restore");
    assert!(
        !runtime.checkpoints.dir_for(id).exists(),
        "an unusable checkpoint is removed, not left for every offer to parse"
    );
}

#[test]
fn snapshot_reports_failure_details_and_retryability() {
    let (runtime, _dir) = runtime();
    let record = record(TransferDirection::Send, "big.bin", 1024);
    record.set_state(TransferState::Failed);
    *lock(&record.failure) = Some(TransferFailure {
        code: "source_changed".into(),
        code_number: 3002,
        message: "source changed while reading".into(),
        retryable: false,
    });
    runtime.insert(record);
    let summary = runtime.snapshot().pop().unwrap();
    assert_eq!(summary.state, TransferState::Failed);
    assert_eq!(summary.error_code.as_deref(), Some("source_changed"));
    assert_eq!(summary.device_name, "Peer");
    assert_eq!(summary.file_name, "big.bin");
    assert!(!summary.retryable);
}

#[test]
fn control_rejects_an_unknown_transfer_and_a_completed_retry() {
    let (runtime, _dir) = runtime();
    let unknown = Uuid::now_v7().to_string();
    assert!(runtime.control(&unknown, TransferAction::Pause).is_err());

    let record = record(TransferDirection::Send, "done.bin", 16);
    record.set_state(TransferState::Completed);
    let id = record.transfer_id;
    runtime.insert(record);
    assert!(
        runtime
            .control(&id.to_string(), TransferAction::Retry)
            .is_err()
    );
}

#[test]
fn pause_and_resume_flip_the_local_control_state() {
    let (runtime, _dir) = runtime();
    let record = record(TransferDirection::Receive, "movie.bin", 4096);
    record.set_state(TransferState::Transferring);
    let id = record.transfer_id;
    runtime.insert(record);

    let paused = runtime
        .control(&id.to_string(), TransferAction::Pause)
        .unwrap();
    assert_eq!(paused.state, TransferState::Paused);
    let resumed = runtime
        .control(&id.to_string(), TransferAction::Resume)
        .unwrap();
    assert_eq!(resumed.state, TransferState::Transferring);
    let cancelled = runtime
        .control(&id.to_string(), TransferAction::Cancel)
        .unwrap();
    assert_eq!(cancelled.state, TransferState::Cancelled);
}

fn received_record(
    runtime: &Arc<TransferRuntime>,
    name: &str,
    hash: [u8; 32],
) -> (Arc<TransferRecord>, PathBuf) {
    let path = runtime.receive_root().join(name);
    std::fs::write(&path, b"x").unwrap();
    let record = record(TransferDirection::Receive, name, 1);
    *lock(&record.offer) = Some(OfferPlan {
        manifest: Manifest {
            block_size: 4 * 1024 * 1024,
            file_size: 1,
            block_hashes: Vec::new(),
            root_hash: hash,
            manifest_digest: [0; 32],
        },
        file_name: name.into(),
        sink_dir: Some(runtime.receive_root()),
    });
    record.set_state(TransferState::Completed);
    runtime.insert(record.clone());
    lock(&runtime.received_hashes).insert(hash);
    (record, path)
}

#[test]
fn a_received_hash_stops_counting_when_the_file_is_gone() {
    let (runtime, _dir) = runtime();
    let hash = [7u8; 32];
    let (_record, path) = received_record(&runtime, "report.bin", hash);

    assert!(runtime.has_received_content(&hash));
    std::fs::remove_file(path).unwrap();
    assert!(!runtime.has_received_content(&hash));
    assert!(!lock(&runtime.received_hashes).contains(&hash));
}

#[test]
fn received_hash_cache_is_bounded() {
    let (runtime, _dir) = runtime();
    for index in 0_u64..MAX_RECEIVED_HASHES as u64 {
        let mut hash = [0u8; 32];
        hash[..8].copy_from_slice(&index.to_le_bytes());
        runtime.remember_received_hash(hash);
    }
    assert_eq!(lock(&runtime.received_hashes).len(), MAX_RECEIVED_HASHES);
    runtime.remember_received_hash([255u8; 32]);
    assert_eq!(lock(&runtime.received_hashes).len(), 1);
    assert!(lock(&runtime.received_hashes).contains(&[255u8; 32]));
}

#[test]
fn a_received_record_uses_the_name_finalize_actually_chose() {
    let (runtime, _dir) = runtime();
    let record = record(TransferDirection::Receive, "report.txt", 1);
    *lock(&record.offer) = Some(OfferPlan {
        manifest: Manifest {
            block_size: 4 * 1024 * 1024,
            file_size: 1,
            block_hashes: Vec::new(),
            root_hash: [8u8; 32],
            manifest_digest: [0; 32],
        },
        file_name: "report.txt".into(),
        sink_dir: Some(runtime.receive_root()),
    });
    let renamed = runtime.receive_root().join("report (1).txt");
    *lock(&record.final_path) = Some(renamed.clone());

    assert_eq!(runtime.received_path(&record), Some(renamed));
}

#[test]
fn pause_active_stops_every_moving_transfer() {
    let (runtime, _dir) = runtime();
    let moving = record(TransferDirection::Receive, "movie.bin", 4096);
    moving.set_state(TransferState::Transferring);
    let moving_id = moving.transfer_id;
    runtime.insert(moving);

    let finished = record(TransferDirection::Send, "done.bin", 16);
    finished.set_state(TransferState::Completed);
    let finished_id = finished.transfer_id;
    runtime.insert(finished);

    let waiting = record(TransferDirection::Send, "queued.bin", 16);
    waiting.set_state(TransferState::Queued);
    let waiting_id = waiting.transfer_id;
    runtime.insert(waiting);

    // A network change pauses what is moving and leaves the rest alone.
    runtime.pause_active();
    let states = runtime
        .snapshot()
        .into_iter()
        .map(|summary| (summary.transfer_id, summary.state))
        .collect::<HashMap<_, _>>();
    assert_eq!(states[&moving_id.to_string()], TransferState::Paused);
    assert_eq!(states[&finished_id.to_string()], TransferState::Completed);
    assert_eq!(states[&waiting_id.to_string()], TransferState::Queued);

    // Idempotent: a second rebind finds nothing to pause.
    runtime.pause_active();
    assert_eq!(
        runtime
            .snapshot()
            .into_iter()
            .filter(|summary| summary.state == TransferState::Transferring)
            .count(),
        0
    );
}

fn batch_offer(relative_path: &str, size: u64) -> BatchOffer {
    BatchOffer {
        batch_id: Some(Uuid::now_v7()),
        root_name: Some("holiday".into()),
        relative_path: Some(relative_path.into()),
        entries: vec![
            BatchEntryWire {
                relative_path: relative_path.into(),
                size,
                mtime_ms: 0,
                is_dir: false,
            },
            BatchEntryWire {
                relative_path: "empty".into(),
                size: 0,
                mtime_ms: 0,
                is_dir: true,
            },
        ],
    }
}

#[test]
fn registering_a_folder_describes_its_files_and_empty_directories() {
    let (runtime, dir) = runtime();
    let root = dir.path().join("holiday");
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::write(root.join("photos/one.jpg"), b"12345").unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();

    let view = runtime.register_folder(&root.to_string_lossy()).unwrap();

    assert_eq!(view.root_name, "holiday");
    assert_eq!(view.total_files, 1);
    assert_eq!(view.total_bytes, 5);
    assert_eq!(view.empty_directories, 1);
    assert!(
        view.sample
            .iter()
            .any(|entry| entry.relative_path == "photos/one.jpg")
    );
}

#[test]
fn registering_a_file_as_a_folder_is_3003() {
    let (runtime, dir) = runtime();
    let file = dir.path().join("plain.txt");
    std::fs::write(&file, b"x").unwrap();

    let error = runtime
        .register_folder(&file.to_string_lossy())
        .expect_err("a file is not a folder");

    assert_eq!(error.code_number, 3003);
}

#[test]
fn starting_an_unknown_folder_is_3003() {
    let (runtime, _dir) = runtime();
    let error = runtime
        .start_folder(&Uuid::now_v7().to_string(), &Uuid::now_v7().to_string())
        .expect_err("unregistered folder");
    assert_eq!(error.code_number, 3003);
}

#[test]
fn the_receive_root_switches_and_is_created() {
    let (runtime, dir) = runtime();
    let default_root = runtime.receive_root();
    assert!(default_root.ends_with("received"));

    let target = dir.path().join("Downloads").join("Fluxy");
    runtime.set_receive_root(target.clone());

    assert_eq!(runtime.receive_root(), target);
    assert!(target.is_dir(), "the new root is created on demand");
    // A refused directory leaves the previous root in place.
    let file = dir.path().join("plain.txt");
    std::fs::write(&file, b"x").unwrap();
    runtime.set_receive_root(file);
    assert_eq!(runtime.receive_root(), target);
}

#[test]
fn a_batch_offer_is_placed_under_a_fresh_root_with_its_empty_directories() {
    let (runtime, _dir) = runtime();

    let (tag, sink_dir, name) = runtime
        .place_batch_offer(&batch_offer("photos/one.jpg", 5), 5)
        .unwrap()
        .expect("a batch placement");

    assert_eq!(name, "one.jpg");
    assert_eq!(tag.relative_path, "photos/one.jpg");
    assert!(sink_dir.ends_with("photos"));
    assert!(sink_dir.starts_with(runtime.receive_root().as_path()));
    assert!(sink_dir.exists());
    // The empty directory travelled with the first offer and was created.
    assert!(
        runtime
            .receive_root()
            .join("holiday")
            .join("empty")
            .is_dir()
    );
}

#[test]
fn a_second_batch_with_the_same_root_gets_a_numbered_directory() {
    let (runtime, _dir) = runtime();
    std::fs::create_dir_all(runtime.receive_root().join("holiday")).unwrap();

    let (_tag, sink_dir, _name) = runtime
        .place_batch_offer(&batch_offer("one.jpg", 1), 1)
        .unwrap()
        .expect("a batch placement");

    assert!(sink_dir.ends_with("holiday (1)"));
}

#[test]
fn a_batch_offer_with_an_unsafe_path_is_refused() {
    let (runtime, _dir) = runtime();
    for path in ["../escape.jpg", "/etc/passwd", "a/../../b", "CON"] {
        let error = runtime
            .place_batch_offer(&batch_offer(path, 1), 1)
            .expect_err("an unsafe relative path");
        assert_eq!(error.code, "file_access", "path {path}");
    }
}

#[test]
fn a_batch_offer_outside_its_entry_list_is_refused() {
    let (runtime, _dir) = runtime();
    let mut offer = batch_offer("one.jpg", 5);
    offer.relative_path = Some("other.jpg".into());

    let error = runtime
        .place_batch_offer(&offer, 5)
        .expect_err("not in the entry list");
    assert_eq!(error.code, "invalid_batch");
}

#[test]
fn a_batch_offer_with_a_mismatched_size_is_refused() {
    let (runtime, _dir) = runtime();
    let error = runtime
        .place_batch_offer(&batch_offer("one.jpg", 5), 6)
        .expect_err("a size that disagrees with the entry list");
    assert_eq!(error.code, "invalid_batch");
}

#[test]
fn a_selection_batch_has_no_folder_to_place() {
    let (runtime, _dir) = runtime();
    // A multi-file selection carries a batch id for one confirmation but
    // no folder to create: it must not be mistaken for a batch that lost
    // its root and refused.
    let offer = BatchOffer {
        batch_id: Some(Uuid::now_v7()),
        root_name: None,
        relative_path: None,
        entries: Vec::new(),
    };
    assert!(
        runtime
            .place_batch_offer(&offer, 5)
            .expect("a selection is not an invalid folder")
            .is_none()
    );
}

#[test]
fn a_folder_batch_missing_its_root_is_still_refused() {
    let (runtime, _dir) = runtime();
    let offer = BatchOffer {
        batch_id: Some(Uuid::now_v7()),
        root_name: None,
        relative_path: Some("one.jpg".into()),
        entries: Vec::new(),
    };
    let error = runtime
        .place_batch_offer(&offer, 5)
        .expect_err("a folder file needs its root");
    assert_eq!(error.code, "invalid_batch");
}

#[test]
fn on_progress_updates_the_summary() {
    let (runtime, _dir) = runtime();
    let record = record(TransferDirection::Receive, "movie.bin", 4096);
    let id = record.transfer_id;
    runtime.insert(record);
    runtime.on_progress(id, 2048, 4096);
    let summary = runtime.snapshot().pop().unwrap();
    assert_eq!(summary.bytes_done, 2048);
    assert_eq!(summary.bytes_total, 4096);
}

#[test]
fn progress_events_are_coalesced_through_the_hub() {
    let (runtime, _dir) = runtime();
    let mut receiver = runtime.hub.subscribe();
    let record = record(TransferDirection::Receive, "huge.bin", 1000);
    let id = record.transfer_id;
    runtime.insert(record);
    for step in 0..1000 {
        runtime.on_progress(id, step, 1000);
    }
    let mut progress = 0;
    while let Ok(envelope) = receiver.try_recv() {
        if let AppEvent::Transfer {
            data: TransferEvent::Progress { .. },
        } = envelope.event
        {
            progress += 1;
        }
    }
    assert!((1..=2).contains(&progress), "progress events: {progress}");
}

fn runtime_with_cap(cap: u32) -> (Arc<TransferRuntime>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let mut engine = Engine::load(paths).unwrap();
    engine.set_max_active_transfers(cap).unwrap();
    let hub = Arc::new(EventHub::new());
    (TransferRuntime::new(Arc::new(Mutex::new(engine)), hub), dir)
}

fn queued(direction: TransferDirection, name: &str) -> Arc<TransferRecord> {
    let record = record(direction, name, 10);
    record.set_state(TransferState::Queued);
    record
}

#[test]
fn the_active_cap_comes_from_the_config() {
    let (runtime, _dir) = runtime_with_cap(3);
    assert_eq!(runtime.max_active(), 3);
    let (clamped, _dir) = runtime_with_cap(0);
    assert_eq!(clamped.max_active(), 1);
}

#[test]
fn occupied_counts_active_and_offered_records() {
    let (runtime, _dir) = runtime();
    let active = record(TransferDirection::Send, "a.bin", 10);
    active.set_state(TransferState::Transferring);
    let offered = record(TransferDirection::Receive, "b.bin", 10);
    offered.set_state(TransferState::Offered);
    let waiting = queued(TransferDirection::Send, "c.bin");
    for record in [active, offered, waiting] {
        runtime.insert(record);
    }
    assert_eq!(runtime.active_count(), 1);
    assert_eq!(runtime.offered_count(), 1);
    assert_eq!(runtime.occupied(), 2);
}

#[test]
fn the_queue_claims_the_oldest_send_first() {
    let (runtime, _dir) = runtime();
    let first = queued(TransferDirection::Send, "first.bin");
    let second = queued(TransferDirection::Send, "second.bin");
    runtime.insert(first.clone());
    runtime.insert(second.clone());

    let claimed = runtime.claim_next_queued().unwrap();
    assert_eq!(claimed.transfer_id, first.transfer_id);
    assert_eq!(claimed.state(), TransferState::Preparing);
    assert_eq!(runtime.active_count(), 1);

    let next = runtime.claim_next_queued().unwrap();
    assert_eq!(next.transfer_id, second.transfer_id);
    assert!(runtime.claim_next_queued().is_none());
}

#[test]
fn the_queue_ignores_receiving_records() {
    let (runtime, _dir) = runtime();
    runtime.insert(queued(TransferDirection::Receive, "in.bin"));
    assert!(runtime.claim_next_queued().is_none());
}

#[test]
fn the_receive_queue_claims_only_accepted_receives() {
    let (runtime, _dir) = runtime();
    let first = queued(TransferDirection::Receive, "first.bin");
    let second = queued(TransferDirection::Receive, "second.bin");
    for record in [
        first.clone(),
        second.clone(),
        queued(TransferDirection::Send, "out.bin"),
    ] {
        runtime.insert(record);
    }

    let claimed = runtime.claim_next_queued_receive().unwrap();
    assert_eq!(claimed.transfer_id, first.transfer_id);
    assert_eq!(claimed.state(), TransferState::Preparing);
    assert_eq!(runtime.active_count(), 1);

    let next = runtime.claim_next_queued_receive().unwrap();
    assert_eq!(next.transfer_id, second.transfer_id);
    assert!(runtime.claim_next_queued_receive().is_none());
    // The send queue never hands out a receive; it claims the queued send.
    let send = runtime.claim_next_queued().unwrap();
    assert_eq!(send.direction, TransferDirection::Send);
    assert!(runtime.claim_next_queued().is_none());
}

#[test]
fn offers_of_one_gesture_count_as_one_slot() {
    let (runtime, _dir) = runtime();
    let group = Uuid::now_v7();
    for name in ["a.bin", "b.bin", "c.bin"] {
        let record = Arc::new(
            TransferRecord::new(
                Uuid::now_v7(),
                Uuid::now_v7(),
                "Peer".into(),
                TransferDirection::Receive,
                name.into(),
                10,
                1,
            )
            .with_group(group),
        );
        record.set_state(TransferState::Offered);
        runtime.insert(record);
    }
    // Three files of one gesture are one question, so one slot.
    assert_eq!(runtime.offered_count(), 1);
    assert_eq!(runtime.occupied(), 1);
}

#[test]
fn a_batch_is_claimed_whole_behind_its_first_file() {
    let (runtime, _dir) = runtime();
    let group = Uuid::now_v7();
    let mut members = Vec::new();
    for name in ["a.bin", "b.bin"] {
        let record = Arc::new(
            TransferRecord::new(
                Uuid::now_v7(),
                Uuid::now_v7(),
                "Peer".into(),
                TransferDirection::Send,
                name.into(),
                10,
                1,
            )
            .with_group(group),
        );
        record.set_state(TransferState::Queued);
        runtime.insert(record.clone());
        members.push(record);
    }
    runtime.insert(queued(TransferDirection::Send, "other.bin"));

    let first = runtime.claim_next_queued().unwrap();
    assert_eq!(first.transfer_id, members[0].transfer_id);
    let second = runtime.claim_next_queued_in(group).unwrap();
    assert_eq!(second.transfer_id, members[1].transfer_id);
    assert!(runtime.claim_next_queued_in(group).is_none());
}

#[test]
fn an_answer_is_remembered_for_its_gesture_only() {
    let (runtime, _dir) = runtime();
    let group = Uuid::now_v7();
    assert_eq!(runtime.answered(group), None);
    runtime.remember_answer(group, true);
    assert_eq!(runtime.answered(group), Some(true));
    runtime.remember_answer(group, false);
    assert_eq!(runtime.answered(group), Some(false));
    // A different gesture has its own answer, or none.
    assert_eq!(runtime.answered(Uuid::now_v7()), None);
}

#[tokio::test]
async fn a_batch_barrier_releases_every_member_at_once() {
    let barrier = Arc::new(BatchBarrier::new(3));
    let mut waiters = Vec::new();
    for _ in 0..2 {
        let barrier = barrier.clone();
        waiters.push(tokio::spawn(async move {
            let mut arrival = BatchArrival::new(barrier);
            arrival.arrive_and_wait().await;
        }));
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(waiters.iter().all(|waiter| !waiter.is_finished()));
    // The third member is the one that opens the gate.
    barrier.release();
    for waiter in waiters {
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("the barrier must release every waiter")
            .unwrap();
    }
}

#[tokio::test]
async fn a_barrier_that_already_opened_lets_a_retry_through() {
    let barrier = Arc::new(BatchBarrier::new(1));
    barrier.release();
    // A retried file reuses its gesture's barrier; it must not wrap the
    // counter or wait for members that are never coming back.
    let mut arrival = BatchArrival::new(barrier);
    tokio::time::timeout(Duration::from_secs(1), arrival.arrive_and_wait())
        .await
        .expect("a retry must pass an already opened barrier")
}

#[tokio::test]
async fn a_failed_member_releases_the_rest_of_its_batch() {
    let barrier = Arc::new(BatchBarrier::new(2));
    let waiter = {
        let barrier = barrier.clone();
        tokio::spawn(async move {
            let mut arrival = BatchArrival::new(barrier);
            arrival.arrive_and_wait().await;
        })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiter.is_finished());
    // The other file fails before it can offer; dropping its guard has to
    // release the batch instead of leaving it waiting forever.
    drop(BatchArrival::new(barrier.clone()));
    tokio::time::timeout(Duration::from_secs(1), waiter)
        .await
        .expect("a failed member must not strand its batch")
        .unwrap();
}

#[tokio::test]
async fn a_batch_over_the_file_cap_is_rejected() {
    let (runtime, _dir) = runtime();
    let too_many = vec!["file".to_string(); MAX_BATCH_FILES + 1];
    let error = runtime
        .start_transfers("device", &too_many)
        .await
        .unwrap_err();
    assert_eq!(error.code_number, 3001);
    let empty = runtime.start_transfers("device", &[]).await.unwrap_err();
    assert_eq!(empty.code_number, 3001);
}

#[test]
fn a_dropped_folder_becomes_a_batch_and_a_file_stays_a_transfer() {
    let (runtime, _dir) = runtime();
    let dir = tempfile::tempdir().unwrap();
    let one = dir.path().join("one.bin");
    let two = dir.path().join("two.bin");
    std::fs::write(&one, b"one").unwrap();
    std::fs::write(&two, b"two").unwrap();
    let nested = dir.path().join("nested");
    std::fs::create_dir_all(nested.join("photos")).unwrap();
    std::fs::write(nested.join("photos/a.jpg"), b"aaaa").unwrap();

    let (files, folders, rejected, skipped) =
        runtime.register_paths(&[one.clone(), nested, two.clone()]);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].name, "one.bin");
    assert_eq!(files[1].size, 3);
    // The folder is described, not refused.
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].root_name, "nested");
    assert_eq!(folders[0].total_files, 1);
    assert_eq!(folders[0].total_bytes, 4);
    assert!(rejected.is_empty());
    assert_eq!(skipped, 0);

    // A directory the scanner refuses is still reported, not silently lost.
    let runaway = dir.path().join("runaway");
    std::fs::create_dir(&runaway).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&one, runaway.join("link.bin")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&one, runaway.join("link.bin")).is_ok();
    #[cfg(not(any(unix, windows)))]
    let linked = false;
    if linked {
        let (_, folders, rejected, _) = runtime.register_paths(&[runaway]);
        assert!(folders.is_empty());
        assert_eq!(rejected, vec!["runaway".to_string()]);
    }

    let many: Vec<PathBuf> = (0..MAX_BATCH_FILES + 2)
        .map(|index| dir.path().join(format!("missing-{index}.bin")))
        .collect();
    let (files, _folders, rejected, skipped) = runtime.register_paths(&many);
    assert!(files.is_empty());
    assert_eq!(rejected.len(), MAX_BATCH_FILES);
    assert_eq!(skipped, 2);
}

#[test]
fn drag_hover_is_published_once_per_transition() {
    let (runtime, _dir) = runtime();
    let mut receiver = runtime.hub.subscribe();
    runtime.set_drag_hover(true);
    runtime.set_drag_hover(true);
    runtime.set_drag_hover(false);
    let mut hover = 0;
    while let Ok(envelope) = receiver.try_recv() {
        if let AppEvent::Transfer {
            data: TransferEvent::DragHover { .. },
        } = envelope.event
        {
            hover += 1;
        }
    }
    assert_eq!(hover, 2);
}

#[test]
fn a_ten_file_drop_registers_every_handle() {
    let (runtime, _dir) = runtime();
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = (0..10)
        .map(|index| {
            let path = dir.path().join(format!("drop-{index}.bin"));
            std::fs::write(&path, b"payload").unwrap();
            path
        })
        .collect();
    let mut receiver = runtime.hub.subscribe();
    runtime.accept_drop(paths);
    let mut dropped = 0;
    while let Ok(envelope) = receiver.try_recv() {
        if let AppEvent::Transfer {
            data: TransferEvent::FilesDropped { files, .. },
        } = envelope.event
        {
            dropped += files.len();
        }
    }
    assert_eq!(dropped, 10);
}

#[test]
fn a_full_queue_starts_two_and_holds_the_rest() {
    let (runtime, _dir) = runtime_with_cap(2);
    let records: Vec<Arc<TransferRecord>> = (0..10)
        .map(|index| queued(TransferDirection::Send, &format!("q{index}.bin")))
        .collect();
    for record in &records {
        runtime.insert(record.clone());
    }
    runtime.pump_queue();
    assert_eq!(runtime.active_count(), 2);
    let waiting = records
        .iter()
        .filter(|record| record.state() == TransferState::Queued)
        .count();
    assert_eq!(waiting, 8);
}

#[test]
fn an_unanswered_offer_expires_and_frees_its_slot() {
    let (runtime, _dir) = runtime_with_cap(1);
    let offered = record(TransferDirection::Receive, "in.bin", 10);
    offered.set_state(TransferState::Offered);
    let waiting = queued(TransferDirection::Send, "out.bin");
    runtime.insert(offered.clone());
    runtime.insert(waiting.clone());
    assert_eq!(runtime.occupied(), 1);

    runtime.expire_offer(&offered);
    assert_eq!(offered.state(), TransferState::Failed);
    let summary = offered.summary();
    assert_eq!(summary.error_code.as_deref(), Some("timeout"));
    assert_eq!(summary.error_code_number, Some(2001));
    // The freed slot is handed straight to the queued send.
    assert_eq!(waiting.state(), TransferState::Preparing);

    // Expiring an answered or already failed offer changes nothing.
    runtime.expire_offer(&offered);
    assert_eq!(offered.state(), TransferState::Failed);
}

#[test]
fn a_completed_transfer_ignores_late_state_writes() {
    let done = record(TransferDirection::Receive, "done.bin", 10);
    done.set_state(TransferState::Completed);
    assert!(!done.set_state(TransferState::Transferring));
    assert!(!done.set_state(TransferState::Paused));
    assert_eq!(done.state(), TransferState::Completed);

    let paused = record(TransferDirection::Send, "wait.bin", 10);
    paused.set_state(TransferState::Transferring);
    assert!(paused.set_state(TransferState::Paused));
    assert!(paused.set_state(TransferState::Transferring));
}

#[test]
fn code_names_match_the_protocol_table() {
    assert_eq!(code_name(ErrorCode::SourceChanged), "source_changed");
    assert_eq!(code_name(ErrorCode::DiskFull), "disk_full");
    assert_eq!(code_name(ErrorCode::HashMismatch), "hash_mismatch");
    assert_eq!(code_name(ErrorCode::MissingChunks), "missing_chunks");
    assert_eq!(code_name(ErrorCode::Canceled), "canceled");
    assert_eq!(code_name(ErrorCode::PeerBusy), "peer_busy");
    assert_eq!(ErrorCode::PeerBusy.as_u16(), 2002);
}

#[test]
fn remote_code_names_recover_their_numeric_codes() {
    assert_eq!(code_number_for("disk_full"), 3004);
    assert_eq!(code_number_for("hash_mismatch"), 3005);
    assert_eq!(code_number_for("unsupported_version"), 1002);
    assert_eq!(code_number_for("unknown_peer_code"), 3001);
}

#[test]
fn negotiated_capabilities_clamp_streams_and_block_size() {
    let base = TransferConfig::default();
    let caps = fluxy_proto::Capabilities {
        max_streams: 3,
        max_chunk_size: 1024,
        ..Default::default()
    };
    let negotiated = effective_transfer_config(base, Some(&caps));
    assert_eq!(negotiated.scheduler.streams, 3);
    assert_eq!(negotiated.max_chunk_bytes, 1024);
    assert_eq!(negotiated_block_size(Some(&caps)), 1024);
    assert_eq!(negotiated_block_size(None), BLOCK_SIZE);
    assert_eq!(effective_transfer_config(base, None), base);
    let unspecified = fluxy_proto::Capabilities::default();
    assert_eq!(effective_transfer_config(base, Some(&unspecified)), base);
}

#[test]
fn folder_feature_gate_only_blocks_explicitly_unsupported_peers() {
    let with_folder = fluxy_proto::Capabilities {
        features: vec!["folder".into()],
        ..Default::default()
    };
    assert!(supports_feature(Some(&with_folder), "folder"));
    assert!(!supports_feature(
        Some(&fluxy_proto::Capabilities::default()),
        "folder"
    ));
    assert!(supports_feature(None, "folder"));
}
