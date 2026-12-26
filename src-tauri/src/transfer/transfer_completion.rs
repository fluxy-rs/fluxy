//! Received-path resolution, duplicate-hash cache and completion/failure transitions.

use super::*;

impl TransferRuntime {
    pub(super) fn received_path(&self, record: &Arc<TransferRecord>) -> Option<PathBuf> {
        // finalize() may have picked "name (n).ext" to avoid overwriting an
        // existing file; prefer that path over reconstructing from the offer.
        if let Some(path) = lock(&record.final_path).clone() {
            return Some(path);
        }
        let offer = lock(&record.offer).clone()?;
        let root = match offer.sink_dir {
            Some(dir) => dir,
            None => self.receive_root(),
        };
        Some(root.join(&offer.file_name))
    }

    /// Remember a completed receive without letting the interface-lifetime
    /// dedupe cache grow forever. Clearing at the bound is safe: it only loses
    /// the shortcut, never the content-triggered invalidation check below.
    pub(super) fn remember_received_hash(&self, hash: [u8; 32]) {
        let mut hashes = lock(&self.received_hashes);
        if hashes.len() >= MAX_RECEIVED_HASHES && !hashes.contains(&hash) {
            hashes.clear();
        }
        hashes.insert(hash);
    }

    /// Whether this process has a completed receive of this hash that still
    /// exists on disk. The hash set is only a cache: deleting the file, moving
    /// the receive directory, or removing trust can make an old entry stale.
    pub(super) fn has_received_content(&self, hash: &[u8; 32]) -> bool {
        if !lock(&self.received_hashes).contains(hash) {
            return false;
        }
        let live = lock(&self.records).values().any(|record| {
            record.direction == TransferDirection::Receive
                && record.state() == TransferState::Completed
                && lock(&record.offer)
                    .as_ref()
                    .is_some_and(|offer| offer.manifest.root_hash == *hash)
                && self
                    .received_path(record)
                    .is_some_and(|path| path.is_file())
        });
        if !live {
            lock(&self.received_hashes).remove(hash);
        }
        live
    }

    /// Where a completed receive ended up, for "open with the default app".
    /// Open a completed receive with whatever the desktop associates with it.
    ///
    /// Android is not wired yet: the file there is reached through a
    /// MediaStore/SAF URI rather than a path, so the Kotlin side has to resolve
    /// it. Until then this reports the limitation instead of failing silently.
    pub(crate) async fn open_received(
        &self,
        transfer_id: &str,
    ) -> Result<(), crate::contract::IpcError> {
        let id = Uuid::parse_str(transfer_id)
            .map_err(|_| crate::contract::IpcError::internal("the transfer id is not a uuid"))?;

        // Android hands the file to another app, which has to go through a
        // content:// Uri and therefore the platform bridge; the other three
        // spawn the system opener.
        #[cfg(target_os = "android")]
        {
            use tauri::Manager;
            let app = self
                .app
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .ok_or_else(|| {
                    crate::contract::IpcError::internal("the app handle is not attached yet")
                })?;
            let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
            // The export is checked first on purpose. A receive that left the
            // sandbox for MediaStore has had its original deleted, so
            // received_file_path would fail before we ever got here - the
            // content URI is the only address that still resolves. The path
            // is the fallback for a receive that was never exported.
            if let Some(uri) = Self::exported_uri(&app, id) {
                return handle
                    .open_file(uri)
                    .await
                    .map_err(crate::contract::IpcError::internal);
            }
            let path = self
                .received_file_path(id)
                .map_err(|failure| crate::contract::IpcError::internal(failure.message))?;
            return handle
                .open_file(path.to_string_lossy().into_owned())
                .await
                .map_err(crate::contract::IpcError::internal);
        }

        #[cfg(not(target_os = "android"))]
        let path = self
            .received_file_path(id)
            .map_err(|failure| crate::contract::IpcError::internal(failure.message))?;

        #[cfg(not(target_os = "android"))]
        {
            // `cmd /C start` worked but flashed a console window, and a
            // terminal appearing before the picture does not look like the
            // user opened a file. ShellExecuteW is the API that double-click
            // in Explorer ends up in, and it spawns nothing.
            #[cfg(target_os = "windows")]
            let spawned = Self::shell_open(&path);

            #[cfg(target_os = "macos")]
            let spawned = std::process::Command::new("open")
                .arg(&path)
                .spawn()
                .map(|_| ());

            #[cfg(all(unix, not(target_os = "macos")))]
            let spawned = std::process::Command::new("xdg-open")
                .arg(&path)
                .spawn()
                .map(|_| ());

            spawned.map_err(|error| crate::contract::IpcError::internal(error.to_string()))
        }
    }

    /// Hand a path to whatever Windows associates with it.
    ///
    /// The predecessor spawned `cmd /C start`, which put a console window on
    /// screen for a frame before the viewer appeared.
    #[cfg(target_os = "windows")]
    pub(super) fn shell_open(path: &std::path::Path) -> std::io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
            value.encode_wide().chain(std::iter::once(0)).collect()
        }

        let verb = wide(std::ffi::OsStr::new("open"));
        let file = wide(path.as_os_str());
        // SAFETY: every string is NUL-terminated and outlives the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW reports success as anything above 32.
        if result as isize > 32 {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "ShellExecuteW returned {}",
                result as isize
            )))
        }
    }

    pub(super) fn received_file_path(&self, transfer_id: Uuid) -> Result<PathBuf, TransferFailure> {
        let record = lock(&self.records)
            .get(&transfer_id)
            .cloned()
            .ok_or_else(|| TransferFailure {
                code: "invalid_file_id".to_string(),
                code_number: 3003,
                message: "unknown transfer".to_string(),
                retryable: false,
            })?;
        if record.direction != TransferDirection::Receive
            || *lock(&record.state) != TransferState::Completed
        {
            return Err(TransferFailure {
                code: "invalid_state".to_string(),
                code_number: 3004,
                message: "only a completed receive can be opened".to_string(),
                retryable: false,
            });
        }
        let path = self.received_path(&record).ok_or_else(|| TransferFailure {
            code: "invalid_file_id".to_string(),
            code_number: 3003,
            message: "no received file to open".to_string(),
            retryable: false,
        })?;
        if !path.exists() {
            return Err(TransferFailure {
                code: "file_access".to_string(),
                code_number: 3001,
                message: "the received file is gone".to_string(),
                retryable: false,
            });
        }
        Ok(path)
    }

    pub(super) fn complete(self: &Arc<Self>, record: &Arc<TransferRecord>) {
        if !record.set_state(TransferState::Completed) {
            return;
        }
        #[cfg(target_os = "android")]
        if !record.deduplicated.load(Ordering::SeqCst) {
            self.export_received(record);
        }
        // Record what actually happened, so a slow run can be judged from the log
        // instead of from a bar that moves.
        let elapsed = (now_ms() - record.created_at_ms) as f64 / 1000.0;
        if elapsed > 0.0 {
            tracing::info!(
                file = %record.file_name,
                bytes = record.bytes_total,
                elapsed_ms = (elapsed * 1000.0) as u64,
                mib_per_s = (record.bytes_total as f64 / 1_048_576.0 / elapsed),
                "transfer finished"
            );
        }
        record
            .bytes_done
            .store(record.bytes_total, Ordering::SeqCst);
        if record.direction == TransferDirection::Receive
            && let Some(offer) = lock(&record.offer).clone()
            && let Ok(hash) = <[u8; 32]>::try_from(offer.manifest.root_hash.as_slice())
        {
            self.remember_received_hash(hash);
        }
        self.emit_transfer(TransferEvent::Completed {
            transfer_id: record.transfer_id.to_string(),
        });
        self.notify_outcome(record, true);
        self.pump_queue();
        self.pump_receives();
    }

    pub(super) fn cancelled(self: &Arc<Self>, record: &Arc<TransferRecord>) {
        if !record.set_state(TransferState::Cancelled) {
            return;
        }
        self.emit_transfer(TransferEvent::Cancelled {
            transfer_id: record.transfer_id.to_string(),
        });
        self.pump_queue();
        self.pump_receives();
    }

    pub(super) fn fail(self: &Arc<Self>, record: &Arc<TransferRecord>, error: TransferError) {
        let core: fluxy_core::Error = error.into();
        self.fail_with(
            record,
            TransferFailure {
                code: code_name(core.code).into(),
                code_number: core.code_number,
                message: core.message.clone(),
                retryable: core.retryable,
            },
        );
    }

    /// Record a failure, publish it, and hand the freed slot to the queue.
    pub(super) fn fail_with(
        self: &Arc<Self>,
        record: &Arc<TransferRecord>,
        failure: TransferFailure,
    ) {
        if !record.set_state(TransferState::Failed) {
            return;
        }
        // Every failed transfer funnels through here, including the ones that
        // fail before a task starts (no session, an expired offer) and never
        // reach run_receiver or run_sender.
        tracing::warn!(
            transfer_id = %record.transfer_id,
            code = %failure.code,
            code_number = failure.code_number,
            message = %failure.message,
            retryable = failure.retryable,
            "transfer failed"
        );
        *lock(&record.failure) = Some(failure.clone());
        self.emit_transfer(TransferEvent::Failed {
            transfer_id: record.transfer_id.to_string(),
            code: failure.code,
            message: failure.message,
            retryable: failure.retryable,
        });
        self.notify_outcome(record, false);
        self.pump_queue();
        self.pump_receives();
    }
}
