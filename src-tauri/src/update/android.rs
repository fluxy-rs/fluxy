//! The Android half of self-updating: fetch the signed manifest, download the
//! APK it names, verify the signature, and hand the file to the system
//! installer.
//!
//! The updater plugin cannot install on Android - its `install_inner` returns
//! `UnsupportedOs` - so this path does the download itself and leaves the
//! install to the platform, which is the only place a package may be replaced.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use semver::Version;
use tauri::{AppHandle, Manager};

use super::manifest::{self, Manifest, Target};
use super::{manifest_url, release_source, source_for_timezone};

/// The APK the check decided on, kept for the install call.
#[derive(Debug, Clone)]
pub struct PendingApk {
    pub version: String,
    pub url: String,
    pub signature: String,
    pub target: Target,
}

/// The APK the last check decided on, taken by the install call.
#[derive(Default)]
pub struct PendingApkState(Mutex<Option<PendingApk>>);

impl PendingApkState {
    pub fn store(&self, pending: PendingApk) {
        *self.0.lock().expect("apk slot poisoned") = Some(pending);
    }

    pub fn take(&self) -> Option<PendingApk> {
        self.0.lock().expect("apk slot poisoned").take()
    }

    pub fn clear(&self) {
        *self.0.lock().expect("apk slot poisoned") = None;
    }
}

/// The ABI this build runs as, spelled the way Android and the release assets
/// spell it: `arm64-v8a`, not Rust's `aarch64`. The manifest keys come from
/// the APK file names, so the two vocabularies have to agree here.
pub fn current_abi() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64-v8a",
        "x86_64" => "x86_64",
        _ => "arm64-v8a",
    }
}

/// Where the APK is written: inside the app's cache directory, under
/// `Download/Fluxy/`, which the plugin's FileProvider exposes. A downloaded
/// installer is temporary, so cache storage is the right home for it.
pub fn apk_path(app: &AppHandle, version: &str) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("app cache dir: {error}"))?
        .join("Download")
        .join("Fluxy");
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    Ok(dir.join(format!("Fluxy-{version}.apk")))
}

async fn fetch_manifest(url: &str) -> Result<Manifest, String> {
    fluxy_net::install_crypto_provider();
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| error.to_string())?
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            concat!("fluxy/", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await
        .map_err(|error| format!("manifest: {error}"))?
        .error_for_status()
        .map_err(|error| format!("manifest: {error}"))?;
    response
        .json()
        .await
        .map_err(|error| format!("manifest: {error}"))
}

/// Find the APK this build should update to.
pub async fn check(
    current: &str,
    timezone: Option<&str>,
    legacy: bool,
) -> Result<Option<PendingApk>, String> {
    let current = Version::parse(current).map_err(|error| format!("current version: {error}"))?;
    let stable = current.pre.is_empty();
    let source = source_for_timezone(timezone);
    let Some(release) = release_source(&current, stable)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let url = manifest_url(source, &release.tag, &release.github_manifest);
    let manifest = fetch_manifest(&url).await?;
    let target = Target {
        abi: current_abi(),
        legacy,
    };
    let Some(entry) = manifest::select(&manifest, &current, target) else {
        return Ok(None);
    };
    Ok(Some(PendingApk {
        version: manifest.version.trim_start_matches('v').to_string(),
        url: entry.url,
        signature: entry.signature,
        target,
    }))
}

/// Download the APK and verify it; returns the path the installer should open.
pub async fn install(
    app: &AppHandle,
    pending: &PendingApk,
    pubkey: &str,
) -> Result<PathBuf, String> {
    fluxy_net::install_crypto_provider();
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|error| error.to_string())?
        .get(&pending.url)
        .header(
            reqwest::header::USER_AGENT,
            concat!("fluxy/", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await
        .map_err(|error| format!("download: {error}"))?
        .error_for_status()
        .map_err(|error| format!("download: {error}"))?;
    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("download: {error}"))?;
    // The signature covers the file, not the URL, so a mirror cannot swap it.
    manifest::verify(pubkey, &pending.signature, &bytes)?;
    let path = apk_path(app, &pending.version)?;
    std::fs::write(&path, &bytes).map_err(|error| format!("write {}: {error}", path.display()))?;
    tracing::info!(target: "updater", url = %pending.url, abi = pending.target.abi, legacy = pending.target.legacy, "APK verified and saved");
    Ok(path)
}
