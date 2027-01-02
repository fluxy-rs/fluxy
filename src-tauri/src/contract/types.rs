//! The wire types the WebView receives: views, events, and the snapshot.

use fluxy_app::{AppConfig, EngineStatus, Error};
use fluxy_core::{ClipboardPolicy, TrustEntry};
use fluxy_sensitive::{
    CustomRule, MaskStyle, RuleMatchMode, SensitivityKind as WireSensitivityKind,
    SensitivityLevel as WireSensitivityLevel,
};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Stable error shape returned by every Tauri command.
#[derive(Debug, Clone, Serialize, Type)]
pub struct IpcError {
    pub code: String,
    pub code_number: u16,
    pub message: String,
    pub retryable: bool,
}

impl IpcError {
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "internal".into(),
            code_number: 5001,
            message: message.into(),
            retryable: false,
        }
    }
}

impl From<Error> for IpcError {
    fn from(value: Error) -> Self {
        let code = serde_json::to_value(value.code)
            .ok()
            .and_then(|value| value.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| "internal".into());
        Self {
            code,
            code_number: value.code_number,
            message: value.message,
            retryable: value.retryable,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct EngineStatusView {
    pub version: String,
    pub protocol_version: u32,
    pub device_id: String,
    pub device_name: String,
    pub data_dir: String,
    pub listen_port: u16,
    pub trusted_device_count: u32,
    pub dev_loopback: bool,
    /// "android", "windows", "macos", "linux". The WebView picks its layout from
    /// this rather than sniffing the user agent.
    pub platform: String,
    /// This device's certificate fingerprint, lowercase hex. Carried by the
    /// pairing QR code so a scanner can pin the peer without discovery.
    pub identity_fingerprint: String,
}
impl From<EngineStatus> for EngineStatusView {
    fn from(value: EngineStatus) -> Self {
        Self {
            version: value.version,
            protocol_version: value.protocol_version,
            device_id: value.device_id,
            device_name: value.device_name,
            data_dir: value.data_dir,
            listen_port: value.listen_port,
            trusted_device_count: value.trusted_device_count as u32,
            dev_loopback: value.dev_loopback,
            platform: std::env::consts::OS.to_string(),
            identity_fingerprint: value.identity_fingerprint,
        }
    }
}

/// System bar insets in logical pixels. Zero on desktop.
#[derive(Debug, Clone, Copy, Serialize, Type)]
pub struct SystemInsets {
    pub top: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SettingsSnapshot {
    pub device_name: String,
    pub listen_port: u16,
    pub discovery_port: u16,
    pub clipboard_max_bytes: u64,
    pub auto_clipboard: bool,
    /// Whether sensitive clipboard content is detected and previews are masked.
    pub clipboard_detect_sensitive: bool,
    /// Whether sensitive spans are also stripped from the transmitted payload.
    pub clipboard_redact_sensitive: bool,
    /// Whether the opt-in low-confidence high-entropy heuristic runs while
    /// detection is on. Off by default.
    pub clipboard_high_entropy_detection: bool,
    pub max_active_transfers: u32,
    pub notifications: bool,
    /// Whether per-transfer steps are written at debug level. Persisted, and
    /// applied by reloading the log filter, so Android (which has no
    /// environment variables) can still be asked for debug output.
    pub debug_logging: bool,
    /// Whether an incoming transfer from a trusted peer is accepted without
    /// asking. Off by default; the offer path reads it per offer.
    pub auto_accept_transfers: bool,
    /// Whether the app is registered as a login item. The login item itself is
    /// managed by the platform backend; this mirrors the persisted preference.
    pub autostart: bool,
    /// Where the login item lives, for the help page. Empty when the platform
    /// has no file or registry location to show.
    pub autostart_location: String,
    /// Where received files land, as the runtime currently has it. On Android
    /// this is the folder label (e.g. `Downloads/Fluxy`) rather than a path.
    pub receive_dir: String,
    /// Whether a receive destination exists. Desktop always has one; Android
    /// needs the user to pick a folder through the system picker.
    pub receive_dir_ready: bool,
    pub dev_loopback: bool,
}

impl From<&AppConfig> for SettingsSnapshot {
    fn from(value: &AppConfig) -> Self {
        Self {
            device_name: value.device_name.clone(),
            listen_port: value.listen_port,
            discovery_port: value.discovery_port,
            clipboard_max_bytes: value.clipboard_max_bytes,
            auto_clipboard: value.auto_clipboard,
            clipboard_detect_sensitive: value.clipboard_detect_sensitive,
            clipboard_redact_sensitive: value.clipboard_redact_sensitive,
            clipboard_high_entropy_detection: value.clipboard_high_entropy_detection,
            max_active_transfers: value.max_active_transfers,
            notifications: value.notifications,
            debug_logging: value.debug_logging,
            auto_accept_transfers: value.auto_accept_transfers,
            autostart: value.autostart,
            autostart_location: String::new(),
            receive_dir: String::new(),
            receive_dir_ready: cfg!(not(target_os = "android")),
            dev_loopback: value.dev_allow_loopback,
        }
    }
}

/// One entry of the local interface list. It is a settings-page view only: the
/// list never enters the protocol, and no peer ever learns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct InterfaceOptionView {
    /// Platform interface name, the value the settings page sends back.
    pub name: String,
    /// Friendly name for display.
    pub label: String,
    pub kind: String,
    pub index: u32,
    pub up: bool,
    /// Virtual adapters (VPN, hypervisor, container) are usable but never
    /// preferred.
    pub virtual_adapter: bool,
    pub default_route: bool,
    /// Addresses as the UI shows them, with the scope on a link-local address.
    pub addresses: Vec<String>,
    /// The interface the automatic picker would choose right now.
    pub recommended: bool,
}

/// User-visible state of the LAN discovery and listener runtime. It contains
/// no keys and no peer-controlled HTML; strings are rendered as text only.
#[derive(Debug, Clone, Serialize, Type)]
pub struct NetworkStatusView {
    pub state: String,
    pub detail: String,
    pub interface: Option<String>,
    pub local_address: Option<String>,
    pub listen_addr: Option<String>,
    pub discovery_port: u16,
    pub mdns_service: String,
    pub advertised: bool,
    pub browsing: bool,
    pub nearby_count: u32,
    pub local_addresses: Vec<String>,
    pub dev_loopback: bool,
    /// "auto" or "manual".
    pub selection_mode: String,
    /// Why the current address was chosen: default_route, private_address,
    /// first_available, loopback, or manual.
    pub selection_source: String,
    /// True when `state` is `unavailable` because a manually chosen address
    /// vanished, rather than because binding failed.
    pub address_lost: bool,
    /// Which address family automatic selection prefers: "ipv4" or "ipv6".
    pub ip_preference: String,
    pub interface_index: Option<u32>,
    /// False when the platform has no interface-pinning option (or refused it),
    /// so routing may still send traffic elsewhere.
    pub interface_pinned: bool,
    /// How many times a network change moved the listener.
    pub rebind_count: u32,
    pub last_rebind_ms: Option<i64>,
    /// The interface list, best candidate first.
    pub interface_options: Vec<InterfaceOptionView>,
    /// UDP gateway/limited-broadcast fallback status. It is a diagnostic only:
    /// peers found this way still need the TLS pin and SAS confirmation.
    pub fallback_active: bool,
    pub fallback_gateway: Option<String>,
    pub fallback_targets: Vec<String>,
    pub fallback_probes_sent: u64,
    pub fallback_responses: u64,
    pub fallback_peers: u32,
    pub fallback_last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct PairingChallengeView {
    pub challenge_id: String,
    pub peer_device_id: String,
    pub peer_name: String,
    pub direction: String,
}

/// A device discovery has seen but that is not paired yet.
#[derive(Debug, Clone, Serialize, Type)]
pub struct NearbyPeerView {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    /// Same hardware hints as PeerSummary; empty from an older peer.
    pub manufacturer: String,
    pub model: String,
    pub os_version: String,
    pub address: Option<String>,
    pub port: u16,
    pub trusted: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct PeerSummary {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    /// Hardware hints for the device list. Empty when the peer does not report
    /// them - older builds, or a hand-typed address.
    pub manufacturer: String,
    pub model: String,
    pub os_version: String,
    pub trusted: bool,
    pub online: bool,
    pub clipboard_policy: ClipboardReceivePolicy,
    /// Per-device override for automatic acceptance. `Inherit` means the
    /// global setting in `SettingsSnapshot` decides.
    pub auto_accept: DeviceAutoAccept,
    pub paired_at_ms: i64,
    pub last_seen_ms: Option<i64>,
    pub addresses: Vec<String>,
}

impl From<&TrustEntry> for PeerSummary {
    fn from(value: &TrustEntry) -> Self {
        Self {
            device_id: value.device_id.to_string(),
            name: value.name.clone(),
            platform: value.platform.clone(),
            // The trust store predates these fields and does not persist them;
            // a live advertisement fills them in while the peer is around.
            manufacturer: String::new(),
            model: String::new(),
            os_version: String::new(),
            trusted: true,
            online: false,
            clipboard_policy: value.clipboard_policy.into(),
            auto_accept: value.auto_accept.into(),
            paired_at_ms: value.paired_at_ms,
            last_seen_ms: None,
            addresses: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Send,
    Receive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    /// An incoming offer that is waiting for the user's decision.
    Offered,
    /// Waiting for a free active-transfer slot: a queued send, or an accepted
    /// receive whose pull has not started yet.
    Queued,
    /// Left over from a previous run: the checkpoint is on disk but nothing is
    /// driving it, so the user can decide to retry or drop it.
    Interrupted,
    Preparing,
    Transferring,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl TransferState {
    /// The one transition table for the interface-level transfer lifecycle.
    /// The durable checkpoint has its own smaller state machine in fluxy-core;
    /// this is the state the UI and the runtime record actually display.
    pub fn can_transition(self, next: Self) -> bool {
        use TransferState::*;
        if self == next {
            return true;
        }
        if self == Completed {
            return false;
        }
        match (self, next) {
            // Paused after the last block is a legitimate completion: all bytes are
            // there and the root hash was already checked.
            (_, Completed) => matches!(self, Preparing | Transferring | Paused),
            (Offered, _) => matches!(next, Queued | Cancelled | Failed | Interrupted),
            (Queued, _) => matches!(next, Preparing | Cancelled | Failed | Interrupted),
            (Preparing, _) => matches!(
                next,
                Offered
                    | Queued
                    | Transferring
                    | Paused
                    | Completed
                    | Failed
                    | Interrupted
                    | Cancelled
            ),
            (Transferring, _) => {
                matches!(next, Paused | Failed | Interrupted | Cancelled | Completed)
            }
            (Paused, _) => matches!(next, Transferring | Failed | Interrupted | Cancelled),
            (Interrupted, _) => matches!(next, Queued | Transferring | Failed | Cancelled),
            (Failed, _) => matches!(next, Queued | Cancelled),
            (Cancelled, _) => matches!(next, Queued | Offered),
            _ => false,
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

/// One user action from the transfer center. Retry is a new attempt that
/// reuses the same transfer id so a receiver can resume from its checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransferAction {
    Pause,
    Resume,
    Cancel,
    Retry,
}

/// A local file the user picked. The path never crosses the IPC boundary.
#[derive(Debug, Clone, Serialize, Type)]
pub struct RegisteredFileView {
    pub file_id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct TransferSummary {
    pub transfer_id: String,
    pub device_id: String,
    pub device_name: String,
    pub direction: TransferDirection,
    pub state: TransferState,
    pub file_name: String,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub bytes_per_second: u64,
    pub total_files: u32,
    pub error_code: Option<String>,
    pub error_code_number: Option<u16>,
    pub error_message: Option<String>,
    pub retryable: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    /// Set when this transfer is one file of a folder batch. The UI groups by
    /// it and never needs the entries themselves.
    pub batch_id: Option<String>,
    /// Display name of the batch root directory.
    pub batch_root: Option<String>,
    /// This file's path inside the batch root.
    pub relative_path: Option<String>,
}

/// A folder the user picked for a batch send. Only the opaque id and a summary
/// cross the IPC boundary; the paths stay in the runtime.
#[derive(Debug, Clone, Serialize, Type)]
pub struct RegisteredFolderView {
    pub folder_id: String,
    pub root_name: String,
    pub total_files: u32,
    pub total_bytes: u64,
    pub empty_directories: u32,
    /// The first few entries, so the confirmation can show what will travel.
    pub sample: Vec<RegisteredFolderEntry>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct RegisteredFolderEntry {
    pub relative_path: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineEvent {
    Started {
        version: String,
        device_id: String,
        device_name: String,
        started_at_ms: i64,
    },
    Stopped {
        uptime_ms: u64,
    },
    Heartbeat {
        uptime_ms: u64,
    },
    NetworkChanged {
        state: String,
        detail: String,
    },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PeerEvent {
    Discovered { peer: PeerSummary },
    Updated { peer: PeerSummary },
    Lost { device_id: String },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PairingEvent {
    SasReady {
        challenge_id: String,
        peer_device_id: String,
        peer_name: String,
        peer_platform: String,
        direction: String,
        sas: String,
        expires_at_ms: i64,
    },
    Succeeded {
        challenge_id: String,
        device_id: String,
        device_name: String,
    },
    Failed {
        challenge_id: String,
        device_id: String,
        code: String,
        message: String,
    },
    Cancelled {
        challenge_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChatDirection {
    Sent,
    Received,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChatMessageState {
    Sending,
    Delivered,
    Failed,
    Received,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ChatMessageView {
    pub message_id: String,
    pub device_id: String,
    pub direction: ChatDirection,
    pub text: String,
    pub state: ChatMessageState,
    pub created_at_ms: i64,
    pub sequence: u64,
    pub copy_hint: bool,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ChatConversationView {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub online: bool,
    pub session_state: String,
    pub last_message: Option<String>,
    pub last_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ChatSnapshot {
    pub conversations: Vec<ChatConversationView>,
    pub messages: Vec<ChatMessageView>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    Connecting {
        device_id: String,
    },
    Connected {
        device_id: String,
        session_id: String,
        connected_at_ms: i64,
    },
    Disconnected {
        device_id: String,
        reason: String,
        at_ms: i64,
    },
    Received {
        message_id: String,
        device_id: String,
        text: String,
        copy_hint: bool,
        received_at_ms: i64,
    },
    Delivered {
        message_id: String,
        device_id: String,
        delivered_at_ms: i64,
    },
    Failed {
        message_id: String,
        device_id: String,
        code: String,
        message: String,
        retryable: bool,
    },
}

/// Per-device receiver policy. `Ask` prompts for every offer; `Auto` is only
/// selected explicitly by the user; `Reject` refuses without prompting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardReceivePolicy {
    Ask,
    Auto,
    Reject,
}

/// Per-device automatic acceptance of incoming files.
///
/// Three states rather than a boolean, because "not set" is a real answer: it
/// means the global setting applies. A boolean would force every device to
/// carry a copy of the global value and silently stop following it when that
/// setting changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeviceAutoAccept {
    Inherit,
    Auto,
    Ask,
}

impl From<fluxy_core::AutoAcceptPolicy> for DeviceAutoAccept {
    fn from(value: fluxy_core::AutoAcceptPolicy) -> Self {
        match value {
            fluxy_core::AutoAcceptPolicy::Inherit => Self::Inherit,
            fluxy_core::AutoAcceptPolicy::Auto => Self::Auto,
            fluxy_core::AutoAcceptPolicy::Ask => Self::Ask,
        }
    }
}

impl From<DeviceAutoAccept> for fluxy_core::AutoAcceptPolicy {
    fn from(value: DeviceAutoAccept) -> Self {
        match value {
            DeviceAutoAccept::Inherit => Self::Inherit,
            DeviceAutoAccept::Auto => Self::Auto,
            DeviceAutoAccept::Ask => Self::Ask,
        }
    }
}

impl From<ClipboardPolicy> for ClipboardReceivePolicy {
    fn from(value: ClipboardPolicy) -> Self {
        match value {
            ClipboardPolicy::Ask => Self::Ask,
            ClipboardPolicy::Auto => Self::Auto,
            ClipboardPolicy::Reject => Self::Reject,
        }
    }
}

impl From<ClipboardReceivePolicy> for ClipboardPolicy {
    fn from(value: ClipboardReceivePolicy) -> Self {
        match value {
            ClipboardReceivePolicy::Ask => Self::Ask,
            ClipboardReceivePolicy::Auto => Self::Auto,
            ClipboardReceivePolicy::Reject => Self::Reject,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardDirection {
    Sent,
    Received,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardShareState {
    Offered,
    Accepted,
    Sending,
    Applied,
    Failed,
    Rejected,
    Expired,
}

/// Sensitivity level exposed to the interface. The wire's UNSPECIFIED level is
/// never shown: an offer from an older sender is classified locally, and a
/// normal result maps to Normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardSensitivity {
    Normal,
    Personal,
    Secret,
    Ephemeral,
}

/// A user's local override for one clipboard item. Manual marks are
/// session-only and never travel on the wire; they are recorded in the local
/// false-positive report for context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardManualMark {
    Sensitive,
    NotSensitive,
}

impl From<WireSensitivityLevel> for ClipboardSensitivity {
    fn from(value: WireSensitivityLevel) -> Self {
        match value {
            WireSensitivityLevel::Personal => Self::Personal,
            WireSensitivityLevel::Secret => Self::Secret,
            WireSensitivityLevel::Ephemeral => Self::Ephemeral,
            WireSensitivityLevel::Unspecified | WireSensitivityLevel::Normal => Self::Normal,
        }
    }
}

impl From<ClipboardSensitivity> for WireSensitivityLevel {
    fn from(value: ClipboardSensitivity) -> Self {
        match value {
            ClipboardSensitivity::Normal => Self::Normal,
            ClipboardSensitivity::Personal => Self::Personal,
            ClipboardSensitivity::Secret => Self::Secret,
            ClipboardSensitivity::Ephemeral => Self::Ephemeral,
        }
    }
}

/// The kind of sensitive content shown as a badge. This mirrors the detector's
/// SensitivityKind; Unspecified is not exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardSensitivityKind {
    Password,
    ApiKey,
    PrivateKey,
    Jwt,
    Otp,
    BankCard,
    NationalId,
    CredentialUrl,
    SecretAssignment,
    Custom,
    Other,
    Iban,
    HighEntropy,
}

impl From<WireSensitivityKind> for ClipboardSensitivityKind {
    fn from(value: WireSensitivityKind) -> Self {
        match value {
            WireSensitivityKind::Password => Self::Password,
            WireSensitivityKind::ApiKey => Self::ApiKey,
            WireSensitivityKind::PrivateKey => Self::PrivateKey,
            WireSensitivityKind::Jwt => Self::Jwt,
            WireSensitivityKind::Otp => Self::Otp,
            WireSensitivityKind::BankCard => Self::BankCard,
            WireSensitivityKind::NationalId => Self::NationalId,
            WireSensitivityKind::CredentialUrl => Self::CredentialUrl,
            WireSensitivityKind::SecretAssignment => Self::SecretAssignment,
            WireSensitivityKind::Custom => Self::Custom,
            WireSensitivityKind::Iban => Self::Iban,
            WireSensitivityKind::HighEntropy => Self::HighEntropy,
            WireSensitivityKind::Unspecified | WireSensitivityKind::Other => Self::Other,
        }
    }
}

impl From<ClipboardSensitivityKind> for WireSensitivityKind {
    fn from(value: ClipboardSensitivityKind) -> Self {
        match value {
            ClipboardSensitivityKind::Password => Self::Password,
            ClipboardSensitivityKind::ApiKey => Self::ApiKey,
            ClipboardSensitivityKind::PrivateKey => Self::PrivateKey,
            ClipboardSensitivityKind::Jwt => Self::Jwt,
            ClipboardSensitivityKind::Otp => Self::Otp,
            ClipboardSensitivityKind::BankCard => Self::BankCard,
            ClipboardSensitivityKind::NationalId => Self::NationalId,
            ClipboardSensitivityKind::CredentialUrl => Self::CredentialUrl,
            ClipboardSensitivityKind::SecretAssignment => Self::SecretAssignment,
            ClipboardSensitivityKind::Custom => Self::Custom,
            ClipboardSensitivityKind::Other => Self::Other,
            ClipboardSensitivityKind::Iban => Self::Iban,
            ClipboardSensitivityKind::HighEntropy => Self::HighEntropy,
        }
    }
}

/// How a custom clipboard rule matches text. Regex uses Rust's linear-time
/// regex syntax; Keyword matches the pattern literally.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardRuleMatch {
    #[default]
    Regex,
    Keyword,
}

impl From<RuleMatchMode> for ClipboardRuleMatch {
    fn from(value: RuleMatchMode) -> Self {
        match value {
            RuleMatchMode::Regex => Self::Regex,
            RuleMatchMode::Keyword => Self::Keyword,
        }
    }
}

impl From<ClipboardRuleMatch> for RuleMatchMode {
    fn from(value: ClipboardRuleMatch) -> Self {
        match value {
            ClipboardRuleMatch::Regex => Self::Regex,
            ClipboardRuleMatch::Keyword => Self::Keyword,
        }
    }
}

/// How a custom rule masks its match: completely hidden, or keeping a bounded
/// number of characters at each end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipboardRuleMask {
    #[default]
    Hidden,
    KeepEnds {
        head: u8,
        tail: u8,
    },
}

impl From<MaskStyle> for ClipboardRuleMask {
    fn from(value: MaskStyle) -> Self {
        match value {
            MaskStyle::Hidden => Self::Hidden,
            MaskStyle::KeepEnds { head, tail } => Self::KeepEnds { head, tail },
        }
    }
}

impl From<ClipboardRuleMask> for MaskStyle {
    fn from(value: ClipboardRuleMask) -> Self {
        match value {
            ClipboardRuleMask::Hidden => Self::Hidden,
            ClipboardRuleMask::KeepEnds { head, tail } => Self::KeepEnds { head, tail },
        }
    }
}

/// One user-defined clipboard detection rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ClipboardCustomRule {
    /// Local identifier used by the editor; empty or duplicate ids are filled
    /// with fresh UUIDs when a rule set is saved or imported.
    pub id: String,
    pub name: String,
    pub pattern: String,
    pub mode: ClipboardRuleMatch,
    /// Keyword rules only; regex rules express case sensitivity in the pattern.
    pub case_sensitive: bool,
    pub kind: ClipboardSensitivityKind,
    pub mask: ClipboardRuleMask,
    pub enabled: bool,
    /// Higher priority runs first among custom rules; built-in rules always run
    /// first and keep overlapping spans.
    pub priority: i32,
}

impl From<CustomRule> for ClipboardCustomRule {
    fn from(rule: CustomRule) -> Self {
        Self {
            id: rule.id,
            name: rule.name,
            pattern: rule.pattern,
            mode: rule.mode.into(),
            case_sensitive: rule.case_sensitive,
            kind: ClipboardSensitivityKind::from(rule.kind),
            mask: rule.mask.into(),
            enabled: rule.enabled,
            priority: rule.priority,
        }
    }
}

impl From<ClipboardCustomRule> for CustomRule {
    fn from(rule: ClipboardCustomRule) -> Self {
        Self {
            id: rule.id,
            name: rule.name,
            pattern: rule.pattern,
            mode: rule.mode.into(),
            case_sensitive: rule.case_sensitive,
            kind: WireSensitivityKind::from(rule.kind),
            mask: rule.mask.into(),
            enabled: rule.enabled,
            priority: rule.priority,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ClipboardShareView {
    pub offer_id: String,
    pub device_id: String,
    pub direction: ClipboardDirection,
    pub state: ClipboardShareState,
    pub preview: String,
    /// Raw preview for explicit reveal. None when the text is not sensitive,
    /// when the sender redacted the content, or when the preview would not
    /// differ from the masked one.
    pub raw_preview: Option<String>,
    pub sensitivity: ClipboardSensitivity,
    pub sensitivity_kinds: Vec<ClipboardSensitivityKind>,
    /// The sender masked the payload (and the preview) before sending; the
    /// receiver cannot recover the original text.
    pub content_redacted: bool,
    pub size_bytes: u64,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ClipboardSnapshot {
    pub shares: Vec<ClipboardShareView>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipboardEvent {
    Offered {
        offer_id: String,
        device_id: String,
        preview: String,
        raw_preview: Option<String>,
        sensitivity: ClipboardSensitivity,
        sensitivity_kinds: Vec<ClipboardSensitivityKind>,
        content_redacted: bool,
        size_bytes: u64,
        expires_at_ms: i64,
    },
    OfferReceived {
        offer_id: String,
        device_id: String,
        text_preview: String,
        raw_preview: Option<String>,
        sensitivity: ClipboardSensitivity,
        sensitivity_kinds: Vec<ClipboardSensitivityKind>,
        content_redacted: bool,
        size_bytes: u64,
        expires_at_ms: i64,
    },
    /// A local manual override changed a retained share's display metadata.
    Updated {
        share: ClipboardShareView,
    },
    Accepted {
        offer_id: String,
        device_id: String,
    },
    Applied {
        offer_id: String,
        device_id: String,
    },
    ApplyFailed {
        offer_id: String,
        device_id: String,
        code: String,
        message: String,
    },
    Rejected {
        offer_id: String,
        device_id: String,
    },
}

/// Where the local false-positive reports live and how many were recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ClipboardReportInfo {
    pub path: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransferEvent {
    /// An incoming offer that needs the user's approval before it can start.
    Offered {
        transfer_id: String,
        device_id: String,
        device_name: String,
        file_name: String,
        file_size: u64,
        total_files: u32,
    },
    /// A transfer waiting for a free active-transfer slot: a queued send, or an
    /// accepted receive whose pull has not started yet.
    Queued {
        transfer_id: String,
        direction: TransferDirection,
        device_id: String,
        device_name: String,
        file_name: String,
        total_files: u32,
        total_bytes: u64,
    },
    /// A transfer that just started: it owns a slot now.
    Prepared {
        transfer_id: String,
        direction: TransferDirection,
        device_id: String,
        device_name: String,
        file_name: String,
        total_files: u32,
        total_bytes: u64,
    },
    /// Throttled to at most one event per 100 ms by the runtime.
    Progress {
        transfer_id: String,
        bytes_done: u64,
        bytes_total: u64,
        bytes_per_second: u64,
    },
    Paused {
        transfer_id: String,
    },
    Resumed {
        transfer_id: String,
    },
    Completed {
        transfer_id: String,
    },
    Cancelled {
        transfer_id: String,
    },
    Failed {
        transfer_id: String,
        code: String,
        message: String,
        retryable: bool,
    },
    FileAccessRequired {
        transfer_id: String,
        file_id: String,
    },
    /// The window drag state changed; drives the drop overlay.
    DragHover {
        active: bool,
    },
    /// Files were dropped on the window. Only opaque handles and base names
    /// cross this boundary; the local paths stay in the Rust registry.
    FilesDropped {
        files: Vec<RegisteredFileView>,
        /// Dropped folders, already scanned and described. They become batches.
        folders: Vec<RegisteredFolderView>,
        rejected: Vec<String>,
        /// Dropped paths beyond the per-batch limits.
        skipped: u32,
    },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrustEvent {
    Added { peer: PeerSummary },
    Updated { peer: PeerSummary },
    Removed { device_id: String },
}

/// Shell-level requests raised by native chrome rather than by the engine. The
/// tray is the only producer today: it cannot navigate the WebView itself, so
/// it asks the frontend to show a route.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShellEvent {
    /// Show the firewall and help page.
    HelpRequested,
}

/// One tagged event. The category is separate from the variant tag so the
/// frontend can switch on a stable top-level discriminator.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "category", rename_all = "snake_case")]
pub enum AppEvent {
    Engine { data: EngineEvent },
    Shell { data: ShellEvent },
    Peer { data: PeerEvent },
    Pairing { data: PairingEvent },
    Chat { data: ChatEvent },
    Clipboard { data: ClipboardEvent },
    Transfer { data: TransferEvent },
    Trust { data: TrustEvent },
    Error { error: IpcError },
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct AppEventEnvelope {
    pub seq: u64,
    pub snapshot_version: u64,
    pub emitted_at_ms: i64,
    pub event: AppEvent,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SubscriptionInfo {
    pub seq: u64,
    pub snapshot_version: u64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct AppSnapshot {
    pub snapshot_version: u64,
    pub seq: u64,
    pub status: EngineStatusView,
    pub peers: Vec<PeerSummary>,
    pub transfers: Vec<TransferSummary>,
    pub settings: SettingsSnapshot,
    pub network: NetworkStatusView,
    pub chat: ChatSnapshot,
    pub clipboard: ClipboardSnapshot,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_is_absorbing_and_cancelled_only_leaves_for_a_retry() {
        let all = [
            TransferState::Offered,
            TransferState::Queued,
            TransferState::Interrupted,
            TransferState::Preparing,
            TransferState::Transferring,
            TransferState::Paused,
            TransferState::Completed,
            TransferState::Failed,
            TransferState::Cancelled,
        ];
        for next in all {
            assert_eq!(
                TransferState::Completed.can_transition(next),
                next == TransferState::Completed
            );
            assert_eq!(
                TransferState::Cancelled.can_transition(next),
                matches!(
                    next,
                    TransferState::Cancelled | TransferState::Queued | TransferState::Offered
                )
            );
        }
    }

    #[test]
    fn a_retry_can_leave_cancelled_and_failed_but_never_completed() {
        assert!(TransferState::Cancelled.can_transition(TransferState::Queued));
        assert!(TransferState::Cancelled.can_transition(TransferState::Offered));
        assert!(TransferState::Failed.can_transition(TransferState::Queued));
        assert!(TransferState::Paused.can_transition(TransferState::Completed));
        assert!(!TransferState::Completed.can_transition(TransferState::Queued));
        assert!(!TransferState::Transferring.can_transition(TransferState::Offered));
    }
}
