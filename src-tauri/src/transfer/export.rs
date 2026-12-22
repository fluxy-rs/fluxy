//! Android export: a finished receive is copied into the public downloads
//! through the platform bridge, and a small JSON next to the app data records
//! where it went so a restart can still open it.

use super::*;

/// Best-effort MIME type for the public download entry. The Android exporter just
/// needs something plausible; the file name is what the user sees.
#[cfg(target_os = "android")]
fn mime_for(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("txt") => "text/plain",
        Some("md") => "text/markdown",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("apk") => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}

impl TransferRuntime {
    /// On Android a finished receive is copied into the public downloads so the
    /// user can find it, then the sandbox copy is removed and the export is
    /// recorded next to the app data. Both steps are best effort: a failed export
    /// must not turn a completed transfer into a failed one.
    #[cfg(target_os = "android")]
    pub(super) fn export_received(self: &Arc<Self>, record: &Arc<TransferRecord>) {
        if record.direction != TransferDirection::Receive {
            return;
        }
        // With all-files access the receive root already is the public folder, so
        // the file is visible where it landed and copying it into MediaStore
        // would only duplicate it.
        if let Some(path) = self.received_path(record)
            && path.starts_with("/storage/emulated")
            && !path.starts_with("/storage/emulated/0/Android/")
        {
            tracing::debug!(path = %path.display(), "received file landed in the public folder");
            return;
        }
        let Some(app) = self.app.lock().ok().and_then(|slot| slot.clone()) else {
            tracing::warn!("no app handle; skipping the export of the received file");
            return;
        };
        let Some(path) = self.received_path(record) else {
            return;
        };
        let name = record.file_name.clone();
        let transfer_id = record.transfer_id;
        let runtime = self.clone();
        async_runtime::spawn(async move {
            use tauri::Manager;
            let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
            let mime = mime_for(&name);
            match handle
                .export(
                    path.to_string_lossy().into_owned(),
                    name.clone(),
                    mime.to_string(),
                )
                .await
            {
                Ok(uri) => {
                    tracing::debug!(%name, %uri, "received file exported to the public downloads");
                    runtime.record_export(transfer_id, &name, &uri);
                    if let Err(error) = std::fs::remove_file(&path) {
                        tracing::warn!(%error, %name, "the sandbox copy could not be removed");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, %name, "exporting the received file failed");
                }
            }
        });
    }

    /// The content URI an exported receive was given, when it was exported.
    #[cfg(target_os = "android")]
    pub(super) fn exported_uri(
        app: &tauri::AppHandle<tauri::Wry>,
        transfer_id: Uuid,
    ) -> Option<String> {
        use tauri::Manager;
        let dir = app.path().app_data_dir().ok()?.join("exports");
        let bytes = std::fs::read(dir.join(format!("{transfer_id}.json"))).ok()?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        value.get("uri")?.as_str().map(str::to_string)
    }

    /// Write the export trail the mobile plan asks for: one small JSON per
    /// transfer, so a restart can tell what was already exported where.
    #[cfg(target_os = "android")]
    fn record_export(&self, transfer_id: Uuid, name: &str, uri: &str) {
        let Some(app) = self.app.lock().ok().and_then(|slot| slot.clone()) else {
            return;
        };
        use tauri::Manager;
        let Ok(dir) = app.path().app_data_dir() else {
            return;
        };
        let dir = dir.join("exports");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let entry = serde_json::json!({
            "transfer_id": transfer_id.to_string(),
            "name": name,
            "uri": uri,
            "exported_at_ms": now_ms(),
        });
        let path = dir.join(format!("{transfer_id}.json"));
        if let Err(error) =
            std::fs::write(&path, serde_json::to_vec_pretty(&entry).unwrap_or_default())
        {
            tracing::warn!(%error, "recording the export failed");
        }
    }
}
