//! Choosing and verifying an update for a platform the updater plugin does not
//! handle.
//!
//! The plugin covers the desktop: it knows how to install an NSIS, a DMG and an
//! AppImage. Android has no such path - the app is an APK installed by the
//! system installer - so the same signed `latest.json` is read here directly,
//! the APK is downloaded and verified against the same key, and the system
//! installer is asked to take over.
//!
//! Everything in this module is platform-neutral and unit tested on the host;
//! the Android-only part (where the file lands, how the installer is started)
//! lives in `android`.

use base64::Engine as _;
use semver::Version;
use serde::Deserialize;

fn decode_minisign_text(encoded: &str, what: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .map_err(|error| format!("{what}: {error}"))?;
    String::from_utf8(bytes).map_err(|error| format!("{what}: {error}"))
}

/// One platform entry of `latest.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct PlatformEntry {
    /// Base64 minisign signature over the downloaded file.
    pub signature: String,
    pub url: String,
}

/// The manifest published by the release workflow.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub platforms: std::collections::BTreeMap<String, PlatformEntry>,
}

/// Which APK a device should be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// `arm64-v8a` or `x86_64` - the ABI the APK was built for, in Android's spelling.
    pub abi: &'static str,
    /// The stylesheet was rewritten for an old WebView (Chrome 95 on a car
    /// head unit). The normal APK is preferred everywhere else.
    pub legacy: bool,
}

impl Target {
    /// The platform key this target reads from `latest.json`.
    pub fn key(self) -> String {
        if self.legacy {
            format!("android-{}-legacy", self.abi)
        } else {
            format!("android-{}", self.abi)
        }
    }
}

/// The version in a manifest, or `None` when it is not a version.
pub fn manifest_version(manifest: &Manifest) -> Option<Version> {
    manifest.version.trim_start_matches('v').parse().ok()
}

/// Is this manifest newer than what runs, and does it name our APK?
pub fn select(manifest: &Manifest, current: &Version, target: Target) -> Option<PlatformEntry> {
    let version = manifest_version(manifest)?;
    if version <= *current {
        return None;
    }
    manifest.platforms.get(&target.key()).cloned()
}

/// Verify that the bytes are the file the signature was made for.
///
/// The key is the same one the desktop updater trusts, so a mirror cannot
/// substitute a different APK: only the release job holds the private half.
pub fn verify(pubkey_base64: &str, signature_base64: &str, bytes: &[u8]) -> Result<(), String> {
    // latest.json and tauri.conf.json carry the Tauri updater format: a base64
    // string whose decoded text is the two-line minisign key / four-line
    // signature. minisign_verify::decode expects that decoded text, not the
    // base64 wrapper the release workflow publishes.
    let public_key_text = decode_minisign_text(pubkey_base64, "public key")?;
    let signature_text = decode_minisign_text(signature_base64, "signature")?;
    let public_key = minisign_verify::PublicKey::decode(&public_key_text)
        .map_err(|error| format!("public key: {error}"))?;
    let signature = minisign_verify::Signature::decode(&signature_text)
        .map_err(|error| format!("signature: {error}"))?;
    public_key
        .verify(bytes, &signature, false)
        .map_err(|error| format!("signature does not match the download: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str, keys: &[&'static str]) -> Manifest {
        let platforms = keys
            .iter()
            .map(|key| {
                (
                    (*key).to_string(),
                    PlatformEntry {
                        signature: "sig".into(),
                        url: format!("https://example.test/{key}.apk"),
                    },
                )
            })
            .collect();
        Manifest {
            version: version.into(),
            notes: None,
            platforms,
        }
    }

    fn version(text: &str) -> Version {
        Version::parse(text).expect("test version")
    }

    #[test]
    fn the_target_picks_its_own_key() {
        let normal = Target {
            abi: "aarch64",
            legacy: false,
        };
        let legacy = Target {
            abi: "aarch64",
            legacy: true,
        };
        assert_eq!(normal.key(), "android-aarch64");
        assert_eq!(legacy.key(), "android-aarch64-legacy");
    }

    #[test]
    fn a_newer_manifest_offers_the_apk() {
        let m = manifest("0.2.0-alpha.6", &["android-aarch64"]);
        let target = Target {
            abi: "aarch64",
            legacy: false,
        };
        let entry = select(&m, &version("0.2.0-alpha.5"), target).expect("an update");
        assert!(entry.url.ends_with("android-aarch64.apk"));
    }

    #[test]
    fn the_same_or_older_version_is_not_an_update() {
        let m = manifest("0.2.0-alpha.5", &["android-aarch64"]);
        let target = Target {
            abi: "aarch64",
            legacy: false,
        };
        assert!(select(&m, &version("0.2.0-alpha.5"), target).is_none());
        assert!(select(&m, &version("0.2.0-beta.1"), target).is_none());
    }

    #[test]
    fn a_manifest_without_our_apk_is_not_an_update() {
        let m = manifest("0.2.0-alpha.6", &["android-x86_64"]);
        let target = Target {
            abi: "aarch64",
            legacy: false,
        };
        assert!(select(&m, &version("0.2.0-alpha.5"), target).is_none());
    }

    #[test]
    fn the_legacy_target_reads_the_legacy_apk() {
        let m = manifest(
            "0.2.0-alpha.6",
            &["android-aarch64", "android-aarch64-legacy"],
        );
        let target = Target {
            abi: "aarch64",
            legacy: true,
        };
        let entry = select(&m, &version("0.2.0-alpha.5"), target).expect("an update");
        assert!(entry.url.ends_with("android-aarch64-legacy.apk"));
    }

    #[test]
    fn verifies_a_base64_wrapped_minisign_signature() {
        use base64::Engine as _;

        // minisign_verify's pre-hashed test vector. The app receives these two
        // documents base64-wrapped, the way tauri signer writes latest.json.
        const PUBLIC_KEY: &str = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        const SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";

        let pubkey = base64::engine::general_purpose::STANDARD.encode(PUBLIC_KEY);
        let signature = base64::engine::general_purpose::STANDARD.encode(SIGNATURE);

        verify(&pubkey, &signature, b"test").expect("the signed bytes must verify");
        assert!(verify(&pubkey, &signature, b"Test").is_err());
    }
}
