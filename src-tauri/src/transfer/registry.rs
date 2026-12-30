//! The file registry: what the user picked, what the app promised to send,
//! and the opaque handle that crosses the IPC boundary instead of a path.

use super::*;

#[derive(Clone)]
pub(super) struct RegisteredFile {
    /// Opaque cache identity: the path on desktop, the document URI on Android.
    pub(super) source_key: String,
    /// Registered with the file manager at pick time, so a send never re-opens
    /// a path the user did not choose again.
    pub(super) handle: FileHandleId,
    pub(super) name: String,
    pub(super) size: u64,
}

#[derive(Clone)]
pub(super) struct SourcePlan {
    pub(super) handle: FileHandleId,
    pub(super) source_key: String,
}

impl TransferRuntime {
    /// Register a file the platform handed over as an open descriptor. Android
    /// has no path for a picked document, so the descriptor is the source.
    pub fn register_descriptor_source(
        &self,
        uri: String,
        file: std::fs::File,
        name: String,
        mime: Option<String>,
    ) -> Result<RegisteredFileView, IpcError> {
        let (handle, meta) = self
            .manager()
            .register_descriptor(&uri, file, &name, mime)
            .map_err(|error| IpcError {
                code: "file_access".into(),
                code_number: 3003,
                message: error.to_string(),
                retryable: false,
            })?;
        let file_id = Uuid::now_v7();
        lock(&self.files).insert(
            file_id,
            RegisteredFile {
                handle,
                source_key: uri,
                name: meta.name.clone(),
                size: meta.size,
            },
        );
        self.prune_registered_files();
        Ok(RegisteredFileView {
            file_id: file_id.to_string(),
            name: meta.name,
            size: meta.size,
        })
    }

    /// Roll back a file registered during a picker call that failed before the
    /// caller got its ids. The manager releases any descriptor it still holds.
    pub fn discard_registered_file(&self, file_id: &str) {
        let Ok(id) = Uuid::parse_str(file_id) else {
            return;
        };
        let removed = lock(&self.files).remove(&id);
        if let Some(registered) = removed {
            self.manager().unregister_source(registered.handle);
        }
    }

    /// Register a local file the user picked. Only the opaque handle crosses
    /// the IPC boundary; the path stays in this registry.
    pub fn register_file(&self, path: &str) -> Result<RegisteredFileView, IpcError> {
        let path = PathBuf::from(path);
        let metadata = std::fs::metadata(&path).map_err(|error| IpcError {
            code: "file_access".into(),
            code_number: 3003,
            message: format!("cannot read {}: {error}", path.display()),
            retryable: false,
        })?;
        if !metadata.is_file() {
            return Err(IpcError {
                code: "file_access".into(),
                code_number: 3003,
                message: "only regular files can be sent".into(),
                retryable: false,
            });
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| IpcError {
                code: "file_access".into(),
                code_number: 3003,
                message: "the file has no usable name".into(),
                retryable: false,
            })?
            .to_string();
        let handle = self
            .manager()
            .register_source(FileReference::Path(path.clone()))
            .map_err(|error| IpcError {
                code: "file_access".into(),
                code_number: 3003,
                message: format!("cannot register {}: {error}", path.display()),
                retryable: false,
            })?;
        let file_id = Uuid::now_v7();
        lock(&self.files).insert(
            file_id,
            RegisteredFile {
                source_key: path.to_string_lossy().to_string(),
                handle,
                name: name.clone(),
                size: metadata.len(),
            },
        );
        self.prune_registered_files();
        Ok(RegisteredFileView {
            file_id: file_id.to_string(),
            name,
            size: metadata.len(),
        })
    }

    /// Register a dropped batch. A folder becomes a batch (its tree is walked
    /// and validated here, before anything is offered); a file becomes a single
    /// transfer. Only base names and opaque ids are reported back, so a local
    /// path never crosses the IPC boundary.
    pub fn register_paths(
        &self,
        paths: &[PathBuf],
    ) -> (
        Vec<RegisteredFileView>,
        Vec<RegisteredFolderView>,
        Vec<String>,
        u32,
    ) {
        let mut files = Vec::new();
        let mut folders = Vec::new();
        let mut rejected = Vec::new();
        let mut skipped = 0_u32;
        // The file budget counts every file path that was considered, accepted
        // or not, so one bad path cannot push the rest past the limit.
        let mut file_slots = 0_usize;
        for path in paths {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| "?".into());
            let is_dir = std::fs::metadata(path)
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false);
            if is_dir {
                // Folders are heavier than files, so they have their own budget.
                if folders.len() >= MAX_DROPPED_FOLDERS {
                    skipped += 1;
                    continue;
                }
                match self.register_folder(&path.to_string_lossy()) {
                    Ok(view) => folders.push(view),
                    Err(_) => rejected.push(name),
                }
                continue;
            }
            if file_slots >= MAX_BATCH_FILES {
                skipped += 1;
                continue;
            }
            file_slots += 1;
            match self.register_file(&path.to_string_lossy()) {
                Ok(view) => files.push(view),
                Err(_) => rejected.push(name),
            }
        }
        (files, folders, rejected, skipped)
    }

    /// Drop oldest unreferenced folder selections beyond the cap. A batch
    /// that has started is referenced by its records or BatchSend and kept.
    pub(super) fn prune_folder_selections(&self) {
        if lock(&self.folders).len() <= MAX_FOLDER_SELECTIONS {
            return;
        }
        let mut referenced: std::collections::HashSet<Uuid> = lock(&self.records)
            .values()
            .filter_map(|record| record.batch.as_ref().map(|tag| tag.batch_id))
            .collect();
        referenced.extend(lock(&self.batch_sends).keys().copied());
        let mut folders = lock(&self.folders);
        while folders.len() > MAX_FOLDER_SELECTIONS {
            let oldest = folders
                .keys()
                .filter(|id| !referenced.contains(id))
                .min()
                .copied();
            let Some(oldest) = oldest else { break };
            folders.remove(&oldest);
        }
    }

    /// A long-running window picks files repeatedly; the registry must not
    /// grow forever. Evict the oldest unreferenced handles beyond the budget,
    /// while keeping anything a live or completed transfer might still reveal.
    pub(super) fn prune_registered_files(&self) {
        if lock(&self.files).len() <= MAX_REGISTERED_FILES {
            return;
        }
        let referenced: std::collections::HashSet<String> = lock(&self.records)
            .values()
            .filter_map(|record| {
                lock(&record.source)
                    .as_ref()
                    .map(|plan| plan.source_key.clone())
            })
            .collect();
        let mut evicted = Vec::new();
        {
            let mut files = lock(&self.files);
            let pending = lock(&self.pending);
            // A picker can register a whole batch before any record references it.
            // Protect the newest batch-sized window so registering the next file
            // cannot evict a handle this same call has already promised to return.
            let mut newest: Vec<Uuid> = files.keys().copied().collect();
            newest.sort_unstable();
            let protected: std::collections::HashSet<Uuid> =
                newest.iter().rev().take(MAX_BATCH_FILES).copied().collect();
            while files.len() > MAX_REGISTERED_FILES {
                let oldest = files
                    .iter()
                    .filter(|(id, file)| {
                        !referenced.contains(&file.source_key)
                            && !protected.contains(id)
                            && !pending.contains_key(&file.handle)
                    })
                    .map(|(id, _)| *id)
                    .min();
                let Some(oldest) = oldest else { break };
                if let Some(registered) = files.remove(&oldest) {
                    evicted.push(registered.handle);
                }
            }
        }
        if !evicted.is_empty() {
            let manager = self.manager();
            for handle in evicted {
                manager.unregister_source(handle);
            }
        }
    }

    /// Resolve every opaque id in one send to its registered file, skipping
    /// duplicate source keys, and pin the selected handles before releasing the
    /// registry lock so pruning cannot evict them before source plans exist.
    pub(super) fn resolve_batch_files(
        &self,
        file_ids: &[String],
    ) -> Result<Vec<RegisteredFile>, IpcError> {
        let mut files = Vec::with_capacity(file_ids.len());
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let registered = lock(&self.files);
        for file_id in file_ids {
            let key = parse_uuid(file_id, "file")?;
            tracing::debug!(%file_id, "start_transfers: resolving file");
            let file = registered.get(&key).cloned().ok_or_else(|| IpcError {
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
        let handles: Vec<FileHandleId> = files.iter().map(|file| file.handle).collect();
        self.pin_handles(&handles);
        Ok(files)
    }

    /// Keep handles resolved by an in-flight batch safe from pruning until the
    /// batch installs their source plans. The files lock is held by the caller
    /// while this runs, so pruning cannot race between resolve and pin.
    pub(super) fn pin_handles(&self, handles: &[FileHandleId]) {
        let mut pending = lock(&self.pending);
        for handle in handles {
            *pending.entry(*handle).or_insert(0) += 1;
        }
    }

    pub(super) fn unpin_handles(&self, handles: &[FileHandleId]) {
        let mut pending = lock(&self.pending);
        for handle in handles {
            if let Some(count) = pending.get_mut(handle) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    pending.remove(handle);
                }
            }
        }
    }
}
