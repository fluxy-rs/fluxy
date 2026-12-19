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
        Ok(RegisteredFileView {
            file_id: file_id.to_string(),
            name: meta.name,
            size: meta.size,
        })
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
}
