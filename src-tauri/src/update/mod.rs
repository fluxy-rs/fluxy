//! Where the updater looks: GitHub Releases, or the GitCode mirror.
//!
//! The choice is the system time zone. A `Asia/Shanghai` machine is almost
//! certainly a mainland-China user, where GitHub releases are slow or
//! unreachable; everyone else gets GitHub. No proxy sniffing: the app has no
//! proxy configuration of its own, and a user behind a system proxy still
//! reaches GitHub fine - his browser does too, so the same host is right for
//! the update.
//!
//! Stable builds read `releases/latest`; prerelease builds read the release
//! list and take the newest release that is genuinely newer, preferring a
//! stable one (so a tester moves back to stable the moment it exists).

use std::time::Duration;

use semver::Version;
use serde::Deserialize;

pub mod commands;

pub use commands::PendingUpdate;

/// The manifest every publishable release carries.
const UPDATER_MANIFEST: &str = "latest.json";

/// The time zone that selects the mirror.
pub const GITCODE_TIMEZONE: &str = "Asia/Shanghai";

/// GitCode's read-only release list. No token: the repo is public.
const GITCODE_RELEASES_API: &str =
    "https://api.gitcode.com/api/v5/repos/fluxy-rs/fluxy-releases/releases?per_page=30";

/// GitHub's release list, for prerelease builds.
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/fluxy-rs/fluxy/releases?per_page=30";

const GITHUB_ACCEPT: &str = "application/vnd.github+json";
const GITCODE_ACCEPT: &str = "application/json";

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
}

type Result<T, E = Error> = std::result::Result<T, E>;

/// Which release host the updater talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSource {
    Github,
    Gitcode,
}

/// The time zone decides, and nothing else does.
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

/// The release a prerelease build should move to: newest stable if there is
/// one, otherwise the newest prerelease. Never older than what is running.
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

/// A stable build on GitCode takes the newest published stable release.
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

/// The chosen release: where its manifest is, and whether the download URL in
/// it has to be rewritten to this release's own tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSource {
    pub endpoint: String,
    pub tag: String,
    pub retag_download: bool,
}

fn github_release_source(release: &Release) -> Option<ReleaseSource> {
    Some(ReleaseSource {
        endpoint: release.updater_manifest()?.to_owned(),
        tag: release.tag_name.clone(),
        retag_download: true,
    })
}

fn gitcode_release_source(release: &Release) -> Option<ReleaseSource> {
    Some(ReleaseSource {
        endpoint: release.updater_manifest()?.to_owned(),
        tag: release.tag_name.clone(),
        retag_download: false,
    })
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

async fn fetch_release_list(url: &str, accept: &str) -> Result<Vec<Release>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::ACCEPT, accept)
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
pub async fn release_source(
    source: UpdateSource,
    current: &Version,
    stable: bool,
) -> Result<Option<ReleaseSource>> {
    match source {
        UpdateSource::Gitcode => {
            let releases = fetch_release_list(GITCODE_RELEASES_API, GITCODE_ACCEPT).await?;
            let release = if stable {
                select_stable_release(current, &releases)
            } else {
                select_release(current, &releases)
            };
            Ok(release.and_then(gitcode_release_source))
        }
        UpdateSource::Github => {
            if stable {
                return Ok(None);
            }
            let releases = fetch_release_list(GITHUB_RELEASES_API, GITHUB_ACCEPT).await?;
            Ok(select_release(current, &releases).and_then(github_release_source))
        }
    }
}
