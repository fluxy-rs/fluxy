use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use fluxy_net::NetworkSelection;
use fluxy_net::interface::{IpPreference, SelectionMode, parse_address};
use fluxy_sensitive::{CustomRule, sanitize_custom_rules};

use crate::{Error, ErrorCode};

pub const CONFIG_VERSION: u32 = 1;

/// The port the QUIC listener asks for. A random port sounds tidier, but every
/// restart then invalidates every address a peer has learned and a live chat
/// session points at a socket nobody is listening on, so transfers that are
/// started right after a restart fail to connect. Pinned, the address survives
/// restarts.
pub const DEFAULT_LISTEN_PORT: u16 = 49784;

/// Default number of transfers that may be active at the same time.
///
/// One at a time is the conservative default: on a LAN one transfer already
/// saturates the link, so extra concurrency mostly splits the same bandwidth.
/// It is a throughput choice, not a correctness one - each transfer names its
/// stream with its transfer id, the cap is enforced on pulls as well as sends,
/// and a whole batch is confirmed in one prompt either way. A user who wants
/// several files of one selection to move together can raise it in settings.
pub const DEFAULT_ACTIVE_TRANSFERS: u32 = 1;
/// The user-facing floor for the active-transfer cap.
pub const MIN_ACTIVE_TRANSFERS: u32 = 1;
/// The user-facing ceiling for the active-transfer cap.
pub const MAX_ACTIVE_TRANSFERS: u32 = 8;

/// Clamp a user-supplied active-transfer limit into the supported range.
pub fn clamp_active_transfers(limit: u32) -> u32 {
    limit.clamp(MIN_ACTIVE_TRANSFERS, MAX_ACTIVE_TRANSFERS)
}

/// Longest device name the UI and the discovery records accept, in characters
/// rather than bytes so a CJK name is not truncated mid-word.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;

/// Bound a user-supplied device name: trim, drop control characters, and fall
/// back to the machine default when nothing is left. The name is advertised in
/// mDNS and sent in the handshake, so it must never be empty or contain a
/// newline that could forge another TXT record.
pub fn sanitize_device_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        default_device_name()
    } else {
        trimmed.to_string()
    }
}

fn default_max_active_transfers() -> u32 {
    DEFAULT_ACTIVE_TRANSFERS
}

fn default_notifications() -> bool {
    true
}

fn default_autostart() -> bool {
    false
}

fn default_clipboard_detect_sensitive() -> bool {
    true
}

/// Read the saved custom rules one entry at a time.
///
/// A malformed entry in a hand-edited config must not fail the whole config
/// parse and reset unrelated settings. Valid entries survive, malformed ones
/// are dropped with a count-only warning, and semantic validation still runs in
/// [`AppConfig::load_or_default`] through [`sanitize_custom_rules`]. A
/// non-array value is ignored the same way instead of making the config
/// unrecoverable.
fn deserialize_custom_rules<'de, D>(deserializer: D) -> Result<Vec<CustomRule>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer).map_err(serde::de::Error::custom)?;
    let Some(entries) = value.as_array() else {
        tracing::warn!("ignored non-array clipboard custom rules in the config");
        return Ok(Vec::new());
    };
    let total = entries.len();
    let rules: Vec<CustomRule> = entries
        .iter()
        .cloned()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect();
    if rules.len() != total {
        tracing::warn!(
            before = total,
            after = rules.len(),
            "dropped malformed clipboard custom rules from the config"
        );
    }
    Ok(rules)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    pub version: u32,
    pub device_name: String,
    pub listen_port: u16,
    pub discovery_port: u16,
    pub clipboard_max_bytes: u64,
    pub auto_clipboard: bool,
    /// Detect sensitive clipboard content, mask previews and label offers.
    /// Defaulted so an older config still loads; a master switch in settings
    /// turns all detection off.
    #[serde(default = "default_clipboard_detect_sensitive")]
    pub clipboard_detect_sensitive: bool,
    /// Also replace sensitive spans in the transmitted payload. Off by default:
    /// the default only masks the preview and labels the offer.
    #[serde(default)]
    pub clipboard_redact_sensitive: bool,
    /// Enable the opt-in, low-confidence high-entropy heuristic (Phase 3b).
    /// Off by default because random-looking identifiers are prone to false
    /// positives; ignored while sensitive-content detection is off.
    #[serde(default)]
    pub clipboard_high_entropy_detection: bool,
    /// User-defined clipboard detection rules (Phase 3). Empty by default and
    /// defaulted so older configs load unchanged. The command layer validates
    /// strictly on save/import; loading drops malformed entries individually and
    /// then drops rules that no longer validate, keeping the rest of the config.
    #[serde(default, deserialize_with = "deserialize_custom_rules")]
    pub clipboard_custom_rules: Vec<CustomRule>,
    /// Global cap on simultaneous active transfers. Defaulted so a config
    /// written by an earlier version still loads.
    #[serde(default = "default_max_active_transfers")]
    pub max_active_transfers: u32,
    /// Accept incoming transfers from trusted devices without asking. Defaulted
    /// so an older config still loads, and off: receiving a file is a decision.
    #[serde(default)]
    pub auto_accept_transfers: bool,
    /// Desktop notifications for chat, clipboard, and transfer events.
    /// Defaulted so a config written by an earlier version still loads.
    #[serde(default = "default_notifications")]
    pub notifications: bool,
    /// Write debug-level logs: the per-transfer steps and platform decisions
    /// that support asks for when something misbehaves. Off by default, because
    /// those lines are written on every transfer and every watcher tick.
    #[serde(default)]
    pub debug_logging: bool,
    /// Register the app as a login item. Off by default; the settings page and
    /// the tray both own the switch.
    #[serde(default = "default_autostart")]
    pub autostart: bool,
    /// The interface and address the listener is using for this run.
    ///
    /// Deliberately not serialised: a manual address belongs to the network it
    /// was chosen on, so a changed network or a restart must start from
    /// automatic selection instead of replaying a stale IP. Older config files
    /// that still carry a `network` key load because unknown fields are ignored.
    #[serde(skip)]
    pub network: NetworkPreference,
    /// Which address family automatic selection prefers: IPv4 first by default,
    /// or IPv6 first. Persisted, unlike the per-run manual selection above.
    #[serde(default)]
    pub ip_preference: IpPreference,
    /// Where received files land. None means the default
    /// <data_dir>/received, which is what every earlier version used.
    #[serde(default)]
    pub receive_dir: Option<PathBuf>,
    pub dev_allow_loopback: bool,
}

/// The plan's section 3.5 selection for the current run.
///
/// Session-only: `AppConfig::network` is `#[serde(skip)]`, so no choice made
/// here is written to `config.json`. The address is kept as a string because a
/// link-local IPv6 address carries its interface scope ("fe80::1%Wi-Fi"); the
/// interface list itself never leaves the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPreference {
    pub mode: SelectionMode,
    pub interface_id: Option<String>,
    pub address: Option<String>,
}

impl Default for NetworkPreference {
    fn default() -> Self {
        Self {
            mode: SelectionMode::Auto,
            interface_id: None,
            address: None,
        }
    }
}

impl NetworkPreference {
    pub fn auto() -> Self {
        Self::default()
    }

    pub fn manual(interface_id: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            mode: SelectionMode::Manual,
            interface_id: Some(interface_id.into()),
            address: Some(address.into()),
        }
    }

    pub fn is_auto(&self) -> bool {
        self.mode == SelectionMode::Auto
    }

    /// Combine the preference with the listening port and the development switch
    /// into what the runtime binds.
    pub fn to_selection(&self, port: u16, dev_loopback: bool) -> Result<NetworkSelection, Error> {
        let address = match self.address.as_deref().map(str::trim) {
            Some(text) if !text.is_empty() => Some(parse_address(text)?.0),
            _ => None,
        };
        let selection = NetworkSelection {
            mode: self.mode,
            interface_id: self.interface_id.clone(),
            address,
            port,
            dev_loopback,
        };
        selection.validate()?;
        Ok(selection)
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            device_name: default_device_name(),
            listen_port: DEFAULT_LISTEN_PORT,
            discovery_port: fluxy_net::DISCOVERY_PORT,
            clipboard_max_bytes: 1024 * 1024,
            auto_clipboard: false,
            clipboard_detect_sensitive: true,
            clipboard_redact_sensitive: false,
            clipboard_high_entropy_detection: false,
            clipboard_custom_rules: Vec::new(),
            max_active_transfers: DEFAULT_ACTIVE_TRANSFERS,
            auto_accept_transfers: false,
            notifications: true,
            debug_logging: false,
            autostart: false,
            network: NetworkPreference::default(),
            ip_preference: IpPreference::default(),
            receive_dir: None,
            dev_allow_loopback: false,
        }
    }
}

impl AppConfig {
    /// Point received files at a specific directory. The path is created when
    /// missing and must be a directory, never a file.
    pub fn set_receive_dir(&mut self, directory: Option<PathBuf>) -> Result<(), Error> {
        if let Some(directory) = &directory {
            fs::create_dir_all(directory)?;
            if !directory.is_dir() {
                return Err(Error::new(
                    ErrorCode::FileAccess,
                    "the receive directory is not a directory",
                    false,
                ));
            }
        }
        self.receive_dir = directory;
        Ok(())
    }

    pub fn load_or_default(path: &Path) -> Result<Self, Error> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(path)?;
        let mut config = match serde_json::from_slice::<Self>(&bytes) {
            Ok(config) if config.version == CONFIG_VERSION => config,
            Ok(_) => {
                tracing::warn!(
                    "config has an unsupported version; keeping a backup and using defaults"
                );
                return Ok(Self::recover_corrupt(path));
            }
            Err(error) => {
                tracing::warn!(%error, "config could not be parsed; keeping a backup and using defaults");
                return Ok(Self::recover_corrupt(path));
            }
        };
        // A config written before the port was pinned carries 0, meaning "any".
        // Adopting the fixed port here upgrades it without a version bump.
        if config.listen_port == 0 {
            config.listen_port = DEFAULT_LISTEN_PORT;
        }
        let before = config.clipboard_custom_rules.len();
        config.clipboard_custom_rules = sanitize_custom_rules(prepare_custom_rules(
            std::mem::take(&mut config.clipboard_custom_rules),
        ));
        if config.clipboard_custom_rules.len() != before {
            tracing::warn!(
                before,
                after = config.clipboard_custom_rules.len(),
                "dropped invalid clipboard custom rules from the config"
            );
        }
        Ok(config)
    }

    /// Start with defaults instead of refusing to open the app forever. The
    /// original bytes are kept next to the config for a later bug report.
    fn recover_corrupt(path: &Path) -> Self {
        let backup = path.with_extension("json.corrupt");
        if let Err(error) = fs::copy(path, &backup) {
            // Without a copy the original bytes are the only record of the
            // user's settings: return defaults in memory and retry on the next
            // launch rather than replacing the file we could not back up.
            tracing::warn!(%error, "could not keep a copy of the broken config; keeping it in place");
            return Self::default();
        }
        let fallback = Self::default();
        if let Err(error) = fallback.save(path) {
            tracing::warn!(%error, "could not replace the broken config with defaults");
        }
        fallback
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut tmp = PathBuf::from(path);
        tmp.set_extension("tmp");
        let bytes = serde_json::to_vec_pretty(self)?;
        {
            use std::io::Write as _;
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Give every custom rule a unique, trimmed id and trim its display name.
///
/// Imported or hand-edited rules may omit ids or repeat one; the ids are local
/// UI keys only and never leave the device, so replacing them is safe. Rule
/// validity itself is checked separately: `validate_custom_rules` rejects bad
/// patterns/limits for command saves, while `sanitize_custom_rules` drops them
/// when loading a config so one stale rule cannot lock the settings page out.
pub fn prepare_custom_rules(mut rules: Vec<CustomRule>) -> Vec<CustomRule> {
    let mut seen = HashSet::new();
    for rule in &mut rules {
        rule.name = rule.name.trim().to_string();
        let trimmed = rule.id.trim().to_string();
        if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
            let fresh = Uuid::now_v7().to_string();
            seen.insert(fresh.clone());
            rule.id = fresh;
        } else {
            rule.id = trimmed;
        }
    }
    rules
}

/// The placeholder the app uses when the platform reports no name at all.
pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Fluxy device".into())
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub identity_file: PathBuf,
    pub trust_file: PathBuf,
    pub tls_cert_file: PathBuf,
    pub tls_key_file: PathBuf,
    pub log_dir: PathBuf,
    pub transfers_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, Error> {
        let root = dirs::data_dir()
            .ok_or_else(|| Error::new(ErrorCode::Internal, "no OS data directory", false))?
            .join("fluxy");
        Ok(Self::from_root(root))
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            config_file: root.join("config.json"),
            identity_file: root.join("identity.json"),
            trust_file: root.join("trust.json"),
            tls_cert_file: root.join("tls-cert.der"),
            tls_key_file: root.join("tls-key.der"),
            log_dir: root.join("logs"),
            transfers_dir: root.join("transfers"),
            data_dir: root,
        }
    }

    pub fn ensure(&self) -> Result<(), Error> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.log_dir)?;
        fs::create_dir_all(&self.transfers_dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let config = AppConfig::default();
        assert_eq!(config.version, CONFIG_VERSION);
        assert_eq!(config.clipboard_max_bytes, 1024 * 1024);
        assert!(!config.auto_clipboard);
        assert!(config.clipboard_detect_sensitive);
        assert!(!config.clipboard_redact_sensitive);
        assert!(!config.dev_allow_loopback);
        assert_eq!(config.max_active_transfers, DEFAULT_ACTIVE_TRANSFERS);
        assert!(config.notifications);
        assert!(!config.debug_logging);
    }

    /// A settings file written before the switch existed still loads, off.
    #[test]
    fn a_config_without_debug_logging_still_loads() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value.as_object_mut().unwrap().remove("debug_logging");
        let loaded: AppConfig = serde_json::from_value(value).unwrap();
        assert!(!loaded.debug_logging);
    }

    #[test]
    fn the_receive_directory_persists_and_rejects_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let target = dir.path().join("inbox");
        let mut config = AppConfig::default();
        assert!(config.receive_dir.is_none());

        config.set_receive_dir(Some(target.clone())).unwrap();
        assert_eq!(config.receive_dir.as_deref(), Some(target.as_path()));
        assert!(target.is_dir(), "the directory is created on demand");
        config.save(&path).unwrap();
        let reloaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(reloaded.receive_dir.as_deref(), Some(target.as_path()));

        // A file is not a directory, and the previous value survives the refusal.
        let file = dir.path().join("plain.txt");
        fs::write(&file, b"x").unwrap();
        let mut rejected = reloaded.clone();
        assert!(rejected.set_receive_dir(Some(file)).is_err());
        assert_eq!(rejected.receive_dir.as_deref(), Some(target.as_path()));

        config.set_receive_dir(None).unwrap();
        assert!(config.receive_dir.is_none());
    }

    #[test]
    fn a_config_without_the_transfer_cap_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            br#"{"version":1,"device_name":"Old","listen_port":0,"discovery_port":42420,"clipboard_max_bytes":1048576,"auto_clipboard":false,"dev_allow_loopback":false}"#,
        )
        .unwrap();
        let config = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(config.max_active_transfers, DEFAULT_ACTIVE_TRANSFERS);
        assert!(config.notifications);
        assert!(config.clipboard_detect_sensitive);
        assert!(!config.clipboard_redact_sensitive);
        assert!(!config.clipboard_high_entropy_detection);
    }

    #[test]
    fn the_clipboard_sensitivity_switches_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let config = AppConfig {
            clipboard_detect_sensitive: true,
            clipboard_redact_sensitive: true,
            clipboard_high_entropy_detection: true,
            ..AppConfig::default()
        };
        config.save(&path).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert!(loaded.clipboard_detect_sensitive);
        assert!(loaded.clipboard_redact_sensitive);
        assert!(loaded.clipboard_high_entropy_detection);

        let cleared = AppConfig {
            clipboard_detect_sensitive: false,
            clipboard_redact_sensitive: true,
            ..AppConfig::default()
        };
        cleared.save(&path).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert!(!loaded.clipboard_detect_sensitive);
        assert!(loaded.clipboard_redact_sensitive);
        assert!(!loaded.clipboard_high_entropy_detection);
    }

    #[test]
    fn a_device_name_is_bounded_and_never_empty() {
        assert_eq!(sanitize_device_name("  Studio  "), "Studio");
        assert_eq!(sanitize_device_name("Living\nRoom"), "LivingRoom");
        assert_eq!(sanitize_device_name("   "), default_device_name());
        let long = "é".repeat(MAX_DEVICE_NAME_CHARS + 20);
        let bounded = sanitize_device_name(&long);
        assert_eq!(bounded.chars().count(), MAX_DEVICE_NAME_CHARS);
    }

    #[test]
    fn the_transfer_cap_is_clamped() {
        assert_eq!(clamp_active_transfers(0), MIN_ACTIVE_TRANSFERS);
        assert_eq!(clamp_active_transfers(3), 3);
        assert_eq!(clamp_active_transfers(99), MAX_ACTIVE_TRANSFERS);
    }

    #[test]
    fn the_network_preference_defaults_to_automatic() {
        let config = AppConfig::default();
        assert!(config.network.is_auto());
        assert_eq!(config.network.interface_id, None);
        assert_eq!(config.network.address, None);
        let selection = config.network.to_selection(42420, false).unwrap();
        assert_eq!(selection.mode, SelectionMode::Auto);
        assert_eq!(selection.address, None);
        assert_eq!(selection.port, 42420);
    }

    #[test]
    fn the_ip_preference_defaults_to_ipv4_and_round_trips() {
        assert_eq!(AppConfig::default().ip_preference, IpPreference::Ipv4);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let config = AppConfig {
            ip_preference: IpPreference::Ipv6,
            ..AppConfig::default()
        };
        config.save(&path).unwrap();
        assert_eq!(
            AppConfig::load_or_default(&path).unwrap().ip_preference,
            IpPreference::Ipv6
        );
    }

    #[test]
    fn a_config_without_the_ip_preference_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            br#"{"version":1,"device_name":"Old","listen_port":0,"discovery_port":42420,"clipboard_max_bytes":1048576,"auto_clipboard":false,"dev_allow_loopback":false}"#,
        )
        .unwrap();
        let config = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(config.ip_preference, IpPreference::Ipv4);
    }

    #[test]
    fn a_legacy_network_preference_is_ignored_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // An earlier version wrote the selection to `config.json`, so an
        // upgrade must not keep binding an address the new network lacks.
        std::fs::write(
            &path,
            br#"{"version":1,"device_name":"Old","listen_port":0,"discovery_port":42420,"clipboard_max_bytes":1048576,"auto_clipboard":false,"dev_allow_loopback":false,"network":{"mode":"manual","interface_id":"Wi-Fi","address":"192.168.1.20"}}"#,
        )
        .unwrap();
        let config = AppConfig::load_or_default(&path).unwrap();
        assert!(config.network.is_auto());
        assert_eq!(config.network.interface_id, None);
        assert_eq!(config.network.address, None);
    }

    #[test]
    fn a_manual_preference_needs_an_interface_and_an_address() {
        let empty = NetworkPreference {
            mode: SelectionMode::Manual,
            interface_id: None,
            address: None,
        };
        let error = empty.to_selection(0, false).expect_err("no address");
        assert_eq!(error.code_number, 2003);

        let no_interface = NetworkPreference {
            mode: SelectionMode::Manual,
            interface_id: Some("  ".into()),
            address: Some("192.168.1.20".into()),
        };
        let error = no_interface
            .to_selection(0, false)
            .expect_err("no interface");
        assert_eq!(error.code_number, 2003);

        let unparsable = NetworkPreference::manual("Wi-Fi", "not-an-address");
        let error = unparsable.to_selection(0, false).expect_err("bad address");
        assert_eq!(error.code_number, 2003);
    }

    #[test]
    fn a_link_local_preference_keeps_its_scope_and_loopback_needs_the_switch() {
        let preference = NetworkPreference::manual("Wi-Fi", "fe80::20%Wi-Fi");
        let selection = preference.to_selection(0, false).unwrap();
        assert_eq!(selection.address, Some("fe80::20".parse().unwrap()));
        assert_eq!(selection.interface_id.as_deref(), Some("Wi-Fi"));

        let loopback = NetworkPreference::manual("Loopback", "127.0.0.1");
        assert_eq!(
            loopback.to_selection(0, false).unwrap_err().code_number,
            2003
        );
        assert!(loopback.to_selection(0, true).is_ok());
    }

    #[test]
    fn a_manual_network_preference_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let config = AppConfig {
            network: NetworkPreference::manual("Wi-Fi", "fe80::20%Wi-Fi"),
            ..AppConfig::default()
        };
        config.save(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("\"network\""), "{written}");
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert!(loaded.network.is_auto());
        assert_eq!(loaded.network.address, None);
    }

    #[test]
    fn a_corrupt_config_is_backed_up_and_replaced_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, b"{not valid json").unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(loaded, AppConfig::default());
        assert!(path.with_extension("json.corrupt").exists());
        assert!(AppConfig::load_or_default(&path).is_ok());
    }

    #[test]
    fn a_corrupt_config_is_not_replaced_when_its_backup_cannot_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, b"{not valid json").unwrap();
        fs::create_dir(path.with_extension("json.corrupt")).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(loaded, AppConfig::default());
        assert_eq!(fs::read(&path).unwrap(), b"{not valid json");
    }

    #[test]
    fn config_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let config = AppConfig::default();
        config.save(&path).unwrap();
        assert_eq!(AppConfig::load_or_default(&path).unwrap(), config);
    }

    #[test]
    fn custom_clipboard_rules_round_trip_and_invalid_rules_are_dropped_on_load() {
        use fluxy_sensitive::{MaskStyle, RuleMatchMode, SensitivityKind};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let rule = CustomRule {
            id: "rule-1".into(),
            name: "Internal project keys".into(),
            pattern: r"PROJ-[0-9]{6}".into(),
            mode: RuleMatchMode::Regex,
            case_sensitive: false,
            kind: SensitivityKind::Custom,
            mask: MaskStyle::KeepEnds { head: 2, tail: 2 },
            enabled: true,
            priority: 10,
        };
        let config = AppConfig {
            clipboard_custom_rules: vec![rule.clone()],
            ..AppConfig::default()
        };
        config.save(&path).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(loaded.clipboard_custom_rules, vec![rule.clone()]);

        // A hand-edited config can contain a stale regex, a bad mask, a
        // duplicate id and a rule with no id. Loading keeps valid rules, gives
        // missing/duplicate ids fresh ones, trims names and drops the rest.
        let mut broken = serde_json::to_value(&config).unwrap();
        broken["device_name"] = serde_json::json!("Settings kept");
        broken["clipboard_custom_rules"] = serde_json::json!([
            {
                "id": "dup",
                "name": "  first  ",
                "pattern": "first",
                "mode": "keyword",
                "kind": "custom",
                "mask": {"type": "hidden"}
            },
            {
                "id": "dup",
                "name": "second",
                "pattern": "second",
                "mode": "keyword",
                "kind": "custom",
                "mask": {"type": "hidden"}
            },
            {
                "id": "",
                "name": "no id",
                "pattern": "third",
                "mode": "keyword",
                "kind": "custom",
                "mask": {"type": "hidden"}
            },
            {
                "id": "bad-regex",
                "name": "broken",
                "pattern": "(unclosed",
                "mode": "regex",
                "kind": "custom",
                "mask": {"type": "hidden"}
            },
            {
                "id": "bad-mask",
                "name": "bad mask",
                "pattern": "valid",
                "mode": "keyword",
                "kind": "custom",
                "mask": {"type": "keep_ends", "head": 0, "tail": 0}
            },
            {
                "id": "bad-mode",
                "name": "bad mode",
                "pattern": "x",
                "mode": "unknown",
                "kind": "custom"
            },
            {
                "id": "bad-head",
                "name": "bad head",
                "pattern": "x",
                "kind": "custom",
                "mask": {"type": "keep_ends", "head": 256, "tail": 0}
            },
            "not an object"
        ]);
        std::fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        // Malformed rule entries were dropped individually instead of making
        // the whole config unreadable and resetting unrelated settings.
        assert_eq!(loaded.device_name, "Settings kept");
        let names: Vec<&str> = loaded
            .clipboard_custom_rules
            .iter()
            .map(|rule| rule.name.as_str())
            .collect();
        assert_eq!(names, vec!["first", "second", "no id"]);
        let ids: HashSet<&str> = loaded
            .clipboard_custom_rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(
            loaded
                .clipboard_custom_rules
                .iter()
                .all(|rule| !rule.id.is_empty())
        );
        // The first rule keeps its duplicate-looking id; the later ones were
        // given fresh ids so all three remain distinct.
        assert_eq!(loaded.clipboard_custom_rules[0].id, "dup");
        assert_ne!(loaded.clipboard_custom_rules[1].id, "dup");
        assert_ne!(loaded.clipboard_custom_rules[2].id, "dup");

        // A rule list of the wrong JSON type is ignored without discarding
        // the rest of the settings either.
        let mut wrong_shape = serde_json::to_value(AppConfig::default()).unwrap();
        wrong_shape["device_name"] = serde_json::json!("Still kept");
        wrong_shape["clipboard_custom_rules"] = serde_json::json!({"not": "an array"});
        std::fs::write(&path, serde_json::to_vec(&wrong_shape).unwrap()).unwrap();
        let loaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(loaded.device_name, "Still kept");
        assert!(loaded.clipboard_custom_rules.is_empty());
    }

    #[test]
    fn a_config_without_custom_rules_still_loads_empty() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("clipboard_custom_rules");
        let loaded: AppConfig = serde_json::from_value(value).unwrap();
        assert!(loaded.clipboard_custom_rules.is_empty());
    }
}
