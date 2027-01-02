//! Where the updater looks: which release exists, and where its bytes live.
//!
//! Discovery is always GitHub's release list, every region, one request. The
//! download follows the time zone: a `Asia/Shanghai` machine is almost
//! certainly a mainland-China user, where GitHub's release assets are throttled
//! or unreachable, so the signed manifest and the installers come from the
//! GitCode mirror of the published assets. Everyone else downloads from GitHub.
//!
//! The mirror is only ever a *host*, never a source of truth: it carries the
//! same signed manifests, and the signature is what decides whether an update
//! is installed. Its release list API is not used - it answered 429 under the
//! shared anonymous quota, and nothing forces us to ask it.

use std::time::Duration;

use semver::Version;
use serde::Deserialize;

pub mod commands;
pub mod manifest;

#[cfg(target_os = "android")]
pub mod android;

#[cfg(not(target_os = "android"))]
pub use commands::PendingUpdate;

/// The manifest every publishable release carries.
const UPDATER_MANIFEST: &str = "latest.json";

/// The time zone that selects the mirror for downloads.
pub const GITCODE_TIMEZONE: &str = "Asia/Shanghai";

/// GitHub's release list. One request answers both channels: a stable build
/// takes the newest non-prerelease from it, a prerelease build the newest that
/// is genuinely newer.
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/fluxy-rs/fluxy/releases?per_page=30";

const GITHUB_ACCEPT: &str = "application/vnd.github+json";

/// Releases are mirrored here as assets; the tag names the release folder.
const GITCODE_MANIFEST_BASE: &str = "https://gitcode.com/fluxy-rs/fluxy-releases/releases/download";

/// A release list is a few hundred KB; anything near this is not one.
const RELEASES_API_MAX_BYTES: u64 = 4 * 1024 * 1024;

const USER_AGENT: &str = concat!("fluxy/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("获取发布列表失败: {0}")]
    Request(#[from] reqwest::Error),
    #[error("发布列表不是合法 JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("更新地址无效: {0}")]
    Url(String),
    #[error("TLS 配置失败: {0}")]
    Tls(String),
}

type Result<T, E = Error> = std::result::Result<T, E>;

/// Which host the installers are downloaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSource {
    Github,
    Gitcode,
}

/// The time zone decides the download host, and nothing else does.
pub fn source_for_timezone(timezone: Option<&str>) -> UpdateSource {
    match timezone.map(str::trim) {
        Some(GITCODE_TIMEZONE) => UpdateSource::Gitcode,
        _ => UpdateSource::Github,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        self.tag_name
            .strip_prefix('v')
            .unwrap_or(&self.tag_name)
            .parse()
            .ok()
    }

    pub fn updater_manifest(&self) -> Option<&str> {
        self.assets
            .iter()
            .find(|asset| asset.name == UPDATER_MANIFEST)
            .map(|asset| asset.browser_download_url.as_str())
    }
}

/// The release to move to: newest stable if there is one, otherwise the newest
/// prerelease. Never older than what is running.
pub fn select_release<'a>(current: &Version, releases: &'a [Release]) -> Option<&'a Release> {
    let mut stable: Option<(Version, &Release)> = None;
    let mut prerelease: Option<(Version, &Release)> = None;
    for release in releases {
        if release.draft || release.updater_manifest().is_none() {
            continue;
        }
        let Some(version) = release.version() else {
            continue;
        };
        if version <= *current {
            continue;
        }
        let slot = if release.prerelease {
            &mut prerelease
        } else {
            &mut stable
        };
        if slot.as_ref().is_none_or(|(best, _)| version > *best) {
            *slot = Some((version, release));
        }
    }
    stable.or(prerelease).map(|(_, release)| release)
}

/// A stable build only ever moves to a non-prerelease.
pub fn select_stable_release<'a>(
    current: &Version,
    releases: &'a [Release],
) -> Option<&'a Release> {
    releases
        .iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter(|release| release.updater_manifest().is_some())
        .filter_map(|release| release.version().map(|version| (version, release)))
        .filter(|(version, _)| version > current)
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, release)| release)
}

/// The chosen release: its tag, and the GitHub manifest it published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSource {
    pub tag: String,
    pub github_manifest: String,
}

/// `tauri-action` writes every manifest as `releases/latest/download/<file>`,
/// which only resolves for the newest *stable* release. A prerelease manifest
/// therefore points at the wrong tag and 404s; the bytes are signed, not the
/// URL, so sending it back to its own tag is safe.
pub fn retag_manifest_url(url: &str, tag: &str) -> String {
    url.replace(
        "/releases/latest/download/",
        &format!("/releases/download/{tag}/"),
    )
}

/// Where the signed manifest for `tag` is fetched from.
///
/// The mirror publishes the same file under the same tag, so the choice is a
/// URL rewrite - and because GitCode has no list API in play, an update check
/// never depends on it.
pub fn manifest_url(source: UpdateSource, tag: &str, github_manifest: &str) -> String {
    match source {
        UpdateSource::Gitcode => format!("{GITCODE_MANIFEST_BASE}/{tag}/{UPDATER_MANIFEST}"),
        UpdateSource::Github => retag_manifest_url(github_manifest, tag),
    }
}

/// Build the HTTP client used for release metadata and downloads.
///
/// reqwest 0.13 defaults to the OS certificate verifier, but on Android that
/// verifier requires a Kotlin component and a JNI `Context` initialization that
/// Fluxy does not ship. Keep the bundled Mozilla roots so the same client works
/// on every target and the updater keeps the trust model it had before 0.13.
fn update_http_client(timeout: Duration) -> Result<reqwest::Client> {
    let tls = fluxy_net::webpki_client_config().map_err(|error| Error::Tls(error.to_string()))?;
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .timeout(timeout)
        .build()?)
}

async fn fetch_release_list() -> Result<Vec<Release>> {
    let client = update_http_client(Duration::from_secs(30))?;
    let response = client
        .get(GITHUB_RELEASES_API)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::ACCEPT, GITHUB_ACCEPT)
        .send()
        .await?
        .error_for_status()?;
    let body = response.text().await?;
    if body.len() as u64 > RELEASES_API_MAX_BYTES {
        return Err(Error::Url("release list too large".into()));
    }
    Ok(serde_json::from_str(&body)?)
}

/// Pick the release the current build should update to, if any.
pub async fn release_source(current: &Version, stable: bool) -> Result<Option<ReleaseSource>> {
    let releases = fetch_release_list().await?;
    let selected = if stable {
        select_stable_release(current, &releases)
    } else {
        select_release(current, &releases)
    };
    Ok(selected.and_then(|release| {
        Some(ReleaseSource {
            tag: release.tag_name.clone(),
            github_manifest: release.updater_manifest()?.to_owned(),
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timezone_selects_the_host() {
        assert_eq!(
            source_for_timezone(Some("Asia/Shanghai")),
            UpdateSource::Gitcode
        );
        assert_eq!(
            source_for_timezone(Some("Europe/Berlin")),
            UpdateSource::Github
        );
        assert_eq!(source_for_timezone(None), UpdateSource::Github);
    }

    #[test]
    fn the_mirror_manifest_is_addressed_by_tag() {
        let url = manifest_url(
            UpdateSource::Gitcode,
            "v0.2.0-alpha.4",
            "https://github.com/fluxy-rs/fluxy/releases/download/v0.2.0-alpha.4/latest.json",
        );
        assert_eq!(
            url,
            "https://gitcode.com/fluxy-rs/fluxy-releases/releases/download/v0.2.0-alpha.4/latest.json"
        );
    }

    #[test]
    fn the_update_http_client_builds_with_bundled_roots() {
        let client = update_http_client(Duration::from_secs(5)).expect("updater client builds");
        drop(client);
    }

    #[tokio::test]
    #[ignore = "requires network; manual updater HTTPS smoke"]
    async fn live_update_client_reaches_github_releases() {
        let client = update_http_client(Duration::from_secs(30)).expect("updater client builds");
        let response = client
            .get(GITHUB_RELEASES_API)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await
            .expect("release list request completes");
        assert!(
            response.status().is_success(),
            "release list status {}",
            response.status()
        );
    }

    #[test]
    fn a_prerelease_manifest_is_retagged_to_its_own_release() {
        let url = manifest_url(
            UpdateSource::Github,
            "v0.2.0-alpha.4",
            "https://github.com/fluxy-rs/fluxy/releases/latest/download/latest.json",
        );
        assert_eq!(
            url,
            "https://github.com/fluxy-rs/fluxy/releases/download/v0.2.0-alpha.4/latest.json"
        );
    }
}
