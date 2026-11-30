//! The updater commands: check, install, restart.
//!
//! The plugin owns the download and the signature check; this module decides
//! *where* to look and holds the checked update between the two calls, so the
//! download cannot be a different release than the one the user was shown.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use super::{manifest_url, release_source, source_for_timezone};
use crate::contract::IpcError;

/// The download progress event; `src/api/update.ts` listens for this name.
pub const PROGRESS_EVENT: &str = "update-progress";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub date: Option<String>,
    pub notes: Option<String>,
}

/// What the last check found. Taken, not read, by the install call.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

#[tauri::command]
#[specta::specta]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, PendingUpdate>,
    timezone: Option<String>,
) -> Result<Option<UpdateInfo>, IpcError> {
    let current = Version::parse(&app.package_info().version.to_string())
        .map_err(|error| IpcError::internal(format!("current version is not semver: {error}")))?;
    let source = source_for_timezone(timezone.as_deref());
    // A prerelease build must see prereleases; a stable build must not.
    let stable = current.pre.is_empty();
    // Discovery is GitHub, always: it answers one request per check and does
    // not depend on the mirror's quota. The time zone only picks the host the
    // signed manifest and the installers are downloaded from.
    let builder = app.updater_builder();
    let updater = match release_source(&current, stable).await {
        Ok(Some(release)) => {
            let endpoint = manifest_url(source, &release.tag, &release.github_manifest);
            tracing::info!(tag = %release.tag, ?source, %endpoint, "update check");
            let url = endpoint
                .parse()
                .map_err(|error| IpcError::internal(format!("bad endpoint: {error}")))?;
            builder
                .endpoints(vec![url])
                .map_err(|error| IpcError::internal(error.to_string()))?
                .build()
                .map_err(|error| IpcError::internal(error.to_string()))?
        }
        Ok(None) => {
            state.store(None);
            return Ok(None);
        }
        // A stable build still has the endpoint in tauri.conf.json
        // (`releases/latest`) as a fallback when the API is unreachable.
        Err(error) if stable => {
            tracing::warn!(%error, "release list failed; falling back to the configured endpoint");
            builder
                .build()
                .map_err(|error| IpcError::internal(error.to_string()))?
        }
        Err(error) => return Err(IpcError::internal(error.to_string())),
    };

    let update = updater
        .check()
        .await
        .map_err(|error| IpcError::internal(error.to_string()))?;
    let Some(update) = update else {
        state.store(None);
        return Ok(None);
    };

    let info = UpdateInfo {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        date: update.date.map(|date| date.to_string()),
        notes: update.body.clone(),
    };
    tracing::info!(version = %info.version, ?source, "update available");
    state.store(Some(update));
    Ok(Some(info))
}

#[tauri::command]
#[specta::specta]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, PendingUpdate>,
) -> Result<(), IpcError> {
    let Some(update) = state.take() else {
        return Err(IpcError::internal("没有待安装的更新：请先检查更新"));
    };
    let handle = app.clone();
    let mut last_percent = None;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    update
        .download_and_install(
            move |chunk, total| {
                let downloaded = if chunk == 0 { 0 } else { chunk as u64 };
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| (downloaded.saturating_mul(100) / total).min(100) as u8);
                // One event per percent, or one per half second when the
                // server sends no length. The UI redraws on every event.
                let due = match percent {
                    Some(percent) => last_percent != Some(percent),
                    None => last_emit.elapsed() >= Duration::from_millis(500),
                };
                if !due {
                    return;
                }
                last_percent = percent;
                last_emit = Instant::now();
                let _ = handle.emit(
                    PROGRESS_EVENT,
                    UpdateProgress {
                        downloaded,
                        total,
                        percent,
                    },
                );
            },
            || {},
        )
        .await
        .map_err(|error| IpcError::internal(format!("download or install failed: {error}")))?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn restart_app(app: AppHandle) {
    app.restart();
}

impl PendingUpdate {
    fn store(&self, update: Option<Update>) {
        *self.0.lock().expect("update slot poisoned") = update;
    }

    fn take(&self) -> Option<Update> {
        self.0.lock().expect("update slot poisoned").take()
    }
}
