//! Where the updater looks: which release exists, and where its bytes live.
//!
//! Version discovery and downloads follow the same regional choice. An
//! `Asia/Shanghai` machine is almost certainly a mainland-China user, where
//! GitHub's API and release assets are throttled or unreachable: it reads the
//! GitCode release index `releases.json`, which each mirror run republishes on
//! the default branch of `fluxy-rs/fluxy-releases`, and downloads from the
//! GitCode mirror. Every other machine keeps the original GitHub release list
//! and downloads from GitHub.
//!
//! The mirror is only ever a *host*, never a source of truth: it carries the
//! same signed manifests, and the signature is what decides whether an update
//! is installed. The GitCode release-list API is not used - it answered 429
//! under the shared anonymous quota; the `releases.json` index needs no API.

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

/// The time zone that selects the mirror for detection and downloads.
pub const GITCODE_TIMEZONE: &str = "Asia/Shanghai";

/// GitHub's release list, used everywhere outside the mirror's time zone.
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/fluxy-rs/fluxy/releases?per_page=30";

/// The media type GitHub expects for its release list.
const GITHUB_ACCEPT: &str = "application/vnd.github+json";

/// Release index on the GitCode mirror's default branch. It is a small list,
/// not a release API response, so it stays inside the request budget.
const GITCODE_RELEASE_INDEX: &str =
    "https://raw.gitcode.com/fluxy-rs/fluxy-releases/raw/main/releases.json";

/// The human-readable page for the index. GitCode's edge can answer a direct
/// raw request with 403 ("preview not supported"); sending this file page as
/// the referrer keeps the read deterministic without an API token.
const GITCODE_RELEASE_INDEX_PAGE: &str =
    "https://gitcode.com/fluxy-rs/fluxy-releases/blob/main/releases.json";

/// Release assets are addressed by tag on both hosts.
const GITHUB_MANIFEST_BASE: &str = "https://github.com/fluxy-rs/fluxy/releases/download";

/// Releases are mirrored here as assets; the tag names the release folder.
const GITCODE_MANIFEST_BASE: &str = "https://gitcode.com/fluxy-rs/fluxy-releases/releases/download";

/// A release list is a few hundred KB; anything near this is not one.
const RELEASE_LIST_MAX_BYTES: u64 = 4 * 1024 * 1024;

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

/// Which host update checks and downloads use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSource {
    Github,
    Gitcode,
}

/// The time zone decides the update host for detection and downloads, and nothing else does.
pub fn source_for_timezone(timezone: Option<&str>) -> UpdateSource {
    match timezone.map(str::trim) {
        Some(GITCODE_TIMEZONE) => UpdateSource::Gitcode,
        _ => UpdateSource::Github,
    }
}

/// The wrapper around the list in `releases.json`.
#[derive(Debug, Clone, Deserialize)]
struct ReleaseIndex {
    releases: Vec<Release>,
}

/// One entry of the GitHub release list, reduced to what selecting an update
/// needs. The channel is read from the version rather than the `prerelease`
/// checkbox, so only drafts and the presence of the manifest are checked here.
#[derive(Debug, Clone, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
}

impl GithubRelease {
    fn has_updater_manifest(&self) -> bool {
        self.assets
            .iter()
            .any(|asset| asset.name == UPDATER_MANIFEST)
    }
}

/// One candidate release, identified by its tag on either host.
#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag: String,
}

impl Release {
    /// Version of the release, when its tag is one (`v0.2.0-alpha.16`).
    ///
    /// Tags that are not versions (the legacy `nightly` release, for instance)
    /// return `None` rather than being guessed at.
    pub fn version(&self) -> Option<Version> {
        self.tag.strip_prefix('v').unwrap_or(&self.tag).parse().ok()
    }
}

/// The release a prerelease build should move to: the newest stable release
/// when one exists, otherwise the newest prerelease of its own base.
///
/// A stable release wins over a newer prerelease, so a prerelease build moves
/// onto `0.2.0` as soon as it lands. A prerelease of a different base
/// (`0.3.0-alpha.1` seen from `0.2.0-alpha.16`) is another line of development
/// and is not offered. Nothing older than what is running is ever selected.
pub fn select_release<'a>(current: &Version, releases: &'a [Release]) -> Option<&'a Release> {
    select_from(current, releases, false)
}

/// A stable build only ever moves to a non-prerelease.
pub fn select_stable_release<'a>(
    current: &Version,
    releases: &'a [Release],
) -> Option<&'a Release> {
    select_from(current, releases, true)
}

fn select_from<'a>(
    current: &Version,
    releases: &'a [Release],
    stable_only: bool,
) -> Option<&'a Release> {
    let mut stable: Option<(Version, &Release)> = None;
    let mut prerelease: Option<(Version, &Release)> = None;

    for release in releases {
        let Some(version) = release.version() else {
            continue;
        };
        // By precedence, not `Version`'s total `Ord`: build metadata takes no part
        // in a version's precedence, so `0.2.0+build` must not be offered as an
        // update to `0.2.0` forever.
        if version.cmp_precedence(current).is_le() {
            continue;
        }

        let is_prerelease = !version.pre.is_empty();
        if is_prerelease {
            if stable_only {
                continue;
            }
            // A prerelease build only moves along its own base: 0.2.0-alpha.16
            // goes to 0.2.0-alpha.17, never to 0.3.0-alpha.1.
            if (version.major, version.minor, version.patch)
                != (current.major, current.minor, current.patch)
            {
                continue;
            }
            if prerelease
                .as_ref()
                .is_none_or(|(best, _)| version.cmp_precedence(best).is_gt())
            {
                prerelease = Some((version, release));
            }
        } else if stable
            .as_ref()
            .is_none_or(|(best, _)| version.cmp_precedence(best).is_gt())
        {
            stable = Some((version, release));
        }
    }

    // Stable first, always: a real release replaces the prereleases it supersedes.
    stable.or(prerelease).map(|(_, release)| release)
}

/// The chosen release: its tag, which addresses its assets on either host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSource {
    pub tag: String,
}

/// Where the signed manifest for `tag` is fetched from.
///
/// Both hosts publish the same signed `latest.json` under the release tag, so a
/// selected tag addresses its manifest on either host without a release API URL.
pub fn manifest_url(source: UpdateSource, tag: &str) -> String {
    match source {
        UpdateSource::Gitcode => format!("{GITCODE_MANIFEST_BASE}/{tag}/{UPDATER_MANIFEST}"),
        UpdateSource::Github => format!("{GITHUB_MANIFEST_BASE}/{tag}/{UPDATER_MANIFEST}"),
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

fn release_list_url(source: UpdateSource) -> &'static str {
    match source {
        UpdateSource::Github => GITHUB_RELEASES_API,
        UpdateSource::Gitcode => GITCODE_RELEASE_INDEX,
    }
}

fn parse_release_index(body: &str) -> Result<Vec<Release>> {
    Ok(serde_json::from_str::<ReleaseIndex>(body)?.releases)
}

fn parse_github_releases(body: &str) -> Result<Vec<Release>> {
    let releases: Vec<GithubRelease> = serde_json::from_str(body)?;
    Ok(releases
        .into_iter()
        .filter(|release| !release.draft && release.has_updater_manifest())
        .map(|release| Release {
            tag: release.tag_name,
        })
        .collect())
}

fn parse_release_list(source: UpdateSource, body: &str) -> Result<Vec<Release>> {
    match source {
        UpdateSource::Github => parse_github_releases(body),
        UpdateSource::Gitcode => parse_release_index(body),
    }
}

async fn fetch_release_list(source: UpdateSource) -> Result<Vec<Release>> {
    let client = update_http_client(Duration::from_secs(30))?;
    let mut request = client
        .get(release_list_url(source))
        .header(reqwest::header::USER_AGENT, USER_AGENT);
    request = match source {
        UpdateSource::Github => request.header(reqwest::header::ACCEPT, GITHUB_ACCEPT),
        UpdateSource::Gitcode => request
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::REFERER, GITCODE_RELEASE_INDEX_PAGE),
    };
    let body = request.send().await?.error_for_status()?.text().await?;
    if body.len() as u64 > RELEASE_LIST_MAX_BYTES {
        return Err(Error::Url("release list too large".into()));
    }
    parse_release_list(source, &body)
}

/// Pick the release the current build should update to, if any.
///
/// `source` is the same regional choice that later addresses the manifest:
/// GitCode's index for `Asia/Shanghai`, GitHub's release list everywhere else.
pub async fn release_source(
    source: UpdateSource,
    current: &Version,
    stable: bool,
) -> Result<Option<ReleaseSource>> {
    let releases = fetch_release_list(source).await?;
    let selected = if stable {
        select_stable_release(current, &releases)
    } else {
        select_release(current, &releases)
    };
    Ok(selected.map(|release| ReleaseSource {
        tag: release.tag.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag: tag.to_string(),
        }
    }

    fn version(text: &str) -> Version {
        Version::parse(text).expect("test version")
    }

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
    fn manifest_urls_are_built_from_the_tag() {
        assert_eq!(
            manifest_url(UpdateSource::Gitcode, "v0.2.0-alpha.4"),
            "https://gitcode.com/fluxy-rs/fluxy-releases/releases/download/v0.2.0-alpha.4/latest.json"
        );
        assert_eq!(
            manifest_url(UpdateSource::Github, "v0.2.0-alpha.4"),
            "https://github.com/fluxy-rs/fluxy/releases/download/v0.2.0-alpha.4/latest.json"
        );
    }

    #[test]
    fn the_release_index_url_is_the_gitcode_default_branch() {
        assert_eq!(
            GITCODE_RELEASE_INDEX,
            "https://raw.gitcode.com/fluxy-rs/fluxy-releases/raw/main/releases.json"
        );
    }

    #[test]
    fn the_detection_endpoint_follows_the_source() {
        assert_eq!(
            release_list_url(UpdateSource::Github),
            "https://api.github.com/repos/fluxy-rs/fluxy/releases?per_page=30"
        );
        assert_eq!(
            release_list_url(UpdateSource::Gitcode),
            "https://raw.gitcode.com/fluxy-rs/fluxy-releases/raw/main/releases.json"
        );
    }

    #[test]
    fn each_source_parses_only_its_own_release_list() {
        let github = r#"[
            {"tag_name": "v0.2.0", "draft": false, "assets": [{"name": "latest.json"}, {"name": "Fluxy.exe"}]},
            {"tag_name": "v0.2.1", "draft": true, "assets": [{"name": "latest.json"}]},
            {"tag_name": "v0.2.2", "draft": false, "assets": [{"name": "Fluxy.exe"}]},
            {"tag_name": "nightly", "draft": false, "assets": [{"name": "latest.json"}]}
        ]"#;
        let releases =
            parse_release_list(UpdateSource::Github, github).expect("GitHub releases parse");
        let tags: Vec<&str> = releases
            .iter()
            .map(|release| release.tag.as_str())
            .collect();
        assert_eq!(tags, vec!["v0.2.0", "nightly"]);
        assert!(parse_release_list(UpdateSource::Github, r#"{"releases": []}"#).is_err());
        assert!(parse_release_list(UpdateSource::Github, "not json").is_err());

        let index = r#"{"releases": [{"tag": "v0.2.0-alpha.17", "version": "0.2.0-alpha.17"}]}"#;
        let releases =
            parse_release_list(UpdateSource::Gitcode, index).expect("GitCode index parses");
        assert_eq!(releases[0].tag, "v0.2.0-alpha.17");
        assert!(parse_release_list(UpdateSource::Gitcode, github).is_err());
    }

    #[test]
    fn the_update_http_client_builds_with_bundled_roots() {
        let client = update_http_client(Duration::from_secs(5)).expect("updater client builds");
        drop(client);
    }

    #[test]
    fn the_release_index_parses_entries_and_keeps_version_tags() {
        let body = r#"{
            "generated": "2027-01-02T00:00:00Z",
            "releases": [
                {"tag": "v0.2.0-alpha.17", "version": "0.2.0-alpha.17"},
                {"tag": "v0.2.0", "version": "0.2.0"},
                {"tag": "nightly", "version": "nightly"}
            ]
        }"#;
        let releases = parse_release_index(body).expect("index parses");
        let tags: Vec<&str> = releases
            .iter()
            .map(|release| release.tag.as_str())
            .collect();
        assert_eq!(tags, vec!["v0.2.0-alpha.17", "v0.2.0", "nightly"]);
        assert_eq!(releases[0].version(), Some(version("0.2.0-alpha.17")));
        assert!(releases[2].version().is_none());
        assert!(parse_release_index("not json").is_err());
        assert!(parse_release_index("{}").is_err());
        assert!(parse_release_index(r#"{"releases": []}"#).is_ok());
    }

    #[test]
    fn stable_builds_are_only_offered_stable_releases() {
        let current = version("0.2.0");
        let releases = vec![
            release("v0.2.1"),
            release("v0.2.2-alpha.1"),
            release("v0.2.2"),
            release("v0.3.0-alpha.1"),
        ];
        assert_eq!(
            select_stable_release(&current, &releases).map(|release| release.tag.as_str()),
            Some("v0.2.2")
        );
    }

    #[test]
    fn prerelease_builds_move_within_their_base_and_take_stable_when_it_lands() {
        let current = version("0.2.0-alpha.16");
        let other_base = vec![release("v0.3.0-alpha.1")];
        assert!(select_release(&current, &other_base).is_none());

        let same_base = vec![
            release("v0.2.0-alpha.15"),
            release("v0.2.0-alpha.17"),
            release("v0.2.0-alpha.9"),
        ];
        assert_eq!(
            select_release(&current, &same_base).map(|release| release.tag.as_str()),
            Some("v0.2.0-alpha.17")
        );

        let with_stable = vec![release("v0.2.0-alpha.17"), release("v0.2.0")];
        assert_eq!(
            select_release(&current, &with_stable).map(|release| release.tag.as_str()),
            Some("v0.2.0")
        );

        let newer_stable_base = vec![release("v0.3.0")];
        assert_eq!(
            select_release(&current, &newer_stable_base).map(|release| release.tag.as_str()),
            Some("v0.3.0")
        );
    }

    #[test]
    fn non_versions_build_metadata_and_older_releases_are_not_updates() {
        let current = version("0.2.0");
        let releases = vec![
            release("nightly"),
            release("v0.2.0"),
            release("v0.2.0+build.1"),
            release("v0.1.9"),
        ];
        assert!(select_stable_release(&current, &releases).is_none());
        assert!(select_release(&current, &releases).is_none());

        let prerelease = version("0.2.0-alpha.16");
        let same_base_build = vec![release("v0.2.0-alpha.16+build.1")];
        assert!(select_release(&prerelease, &same_base_build).is_none());
    }

    #[tokio::test]
    #[ignore = "requires network; manual updater HTTPS smoke"]
    async fn live_update_client_reaches_github_release_list() {
        let client = update_http_client(Duration::from_secs(30)).expect("updater client builds");
        let response = client
            .get(release_list_url(UpdateSource::Github))
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, GITHUB_ACCEPT)
            .send()
            .await
            .expect("release list request completes");
        assert!(
            response.status().is_success(),
            "release list status {}",
            response.status()
        );
    }

    #[tokio::test]
    #[ignore = "requires network; manual updater HTTPS smoke"]
    async fn live_update_client_reaches_gitcode_release_index() {
        let client = update_http_client(Duration::from_secs(30)).expect("updater client builds");
        let response = client
            .get(GITCODE_RELEASE_INDEX)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::REFERER, GITCODE_RELEASE_INDEX_PAGE)
            .send()
            .await
            .expect("release index request completes");
        assert!(
            response.status().is_success(),
            "release index status {}",
            response.status()
        );
        let body = response.text().await.expect("release index body reads");
        let releases = parse_release_index(&body).expect("release index parses");
        assert!(
            releases.iter().any(|release| release.version().is_some()),
            "release index contains a versioned release"
        );
    }
}
