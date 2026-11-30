//! The updater commands: check, install, restart.
//!
//! Two implementations behind one pair of commands. The desktop hands the work
//! to `tauri-plugin-updater`, which knows every installer format. Android has no
//! such path - the updater plugin answers `UnsupportedOs` there - so the same
//! signed manifest is read directly, the APK is verified against the same key,
//! and the system installer takes over from there.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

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

/// What the last check found, taken by the install call.
///
/// Desktop only: Android keeps its own pending APK, because the plugin cannot
/// install there and its handle would never be read.
#[cfg(not(target_os = "android"))]
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<tauri_plugin_updater::Update>>);

/// Check whether a newer release exists.
///
/// `legacy` is the Android stylesheet variant: an old WebView needs the APK
/// whose CSS was lowered, and only the page knows how old its engine is.
#[tauri::command]
#[specta::specta]
pub async fn check_update(
    app: AppHandle,
    timezone: Option<String>,
    legacy: Option<bool>,
) -> Result<Option<UpdateInfo>, IpcError> {
    platform_check(app, timezone, legacy.unwrap_or(false)).await
}

/// Download and install the checked update.
///
/// On Android this returns the APK path: the caller opens it, which starts the
/// system installer for a package the app may not replace itself.
#[tauri::command]
#[specta::specta]
pub async fn install_update(app: AppHandle) -> Result<Option<String>, IpcError> {
    platform_install(app).await
}

#[tauri::command]
#[specta::specta]
pub fn restart_app(app: AppHandle) {
    app.restart();
}

// ---------------------------------------------------------------- desktop

#[cfg(not(target_os = "android"))]
async fn platform_check(
    app: AppHandle,
    timezone: Option<String>,
    _legacy: bool,
) -> Result<Option<UpdateInfo>, IpcError> {
    use super::{manifest_url, release_source, source_for_timezone};
    use semver::Version;
    use tauri_plugin_updater::UpdaterExt;

    let current = Version::parse(&app.package_info().version.to_string())
        .map_err(|error| IpcError::internal(format!("current version is not semver: {error}")))?;
    let source = source_for_timezone(timezone.as_deref());
    let stable = current.pre.is_empty();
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
            store_pending(&app, None);
            return Ok(None);
        }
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
        store_pending(&app, None);
        return Ok(None);
    };
    let info = UpdateInfo {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        date: update.date.map(|date| date.to_string()),
        notes: update.body.clone(),
    };
    store_pending(&app, Some(update));
    Ok(Some(info))
}

#[cfg(not(target_os = "android"))]
async fn platform_install(app: AppHandle) -> Result<Option<String>, IpcError> {
    let pending = app
        .try_state::<PendingUpdate>()
        .ok_or_else(|| IpcError::internal("updater state is missing"))?;
    let Some(update) = pending.0.lock().expect("update slot poisoned").take() else {
        return Err(IpcError::internal("没有待安装的更新：请先检查更新"));
    };
    let handle = app.clone();
    let mut last_percent = None;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    update
        .download_and_install(
            move |chunk, total| {
                let downloaded = chunk as u64;
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| (downloaded.saturating_mul(100) / total).min(100) as u8);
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
    Ok(None)
}

#[cfg(not(target_os = "android"))]
fn store_pending(app: &AppHandle, update: Option<tauri_plugin_updater::Update>) {
    if let Some(state) = app.try_state::<PendingUpdate>() {
        *state.0.lock().expect("update slot poisoned") = update;
    }
}

// ---------------------------------------------------------------- android

#[cfg(target_os = "android")]
async fn platform_check(
    app: AppHandle,
    timezone: Option<String>,
    legacy: bool,
) -> Result<Option<UpdateInfo>, IpcError> {
    let version = app.package_info().version.to_string();
    let found = super::android::check(&version, timezone.as_deref(), legacy)
        .await
        .map_err(IpcError::internal)?;
    let Some(pending) = found else {
        app.try_state::<super::android::PendingApkState>()
            .map(|state| state.clear());
        return Ok(None);
    };
    let info = UpdateInfo {
        version: pending.version.clone(),
        current_version: version,
        date: None,
        notes: None,
    };
    if let Some(state) = app.try_state::<super::android::PendingApkState>() {
        state.store(pending);
    }
    Ok(Some(info))
}

#[cfg(target_os = "android")]
async fn platform_install(app: AppHandle) -> Result<Option<String>, IpcError> {
    let Some(state) = app.try_state::<super::android::PendingApkState>() else {
        return Err(IpcError::internal("updater state is missing"));
    };
    let Some(pending) = state.take() else {
        return Err(IpcError::internal("没有待安装的更新：请先检查更新"));
    };
    let pubkey = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|value| value.get("pubkey"))
        .and_then(|value| value.as_str())
        .ok_or_else(|| IpcError::internal("updater pubkey is not configured"))?
        .to_string();
    let path = super::android::install(&app, &pending, &pubkey)
        .await
        .map_err(IpcError::internal)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}
