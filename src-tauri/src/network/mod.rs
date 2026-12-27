//! LAN discovery, pairing challenges, and the trusted-peer handshake runtime.
//!
//! This module deliberately keeps all key material in Rust. The WebView only
//! receives peer display data, a six-digit SAS, and stable error codes.

mod accept;
mod discovery;
mod interface;
mod network_control;
mod network_event_loop;
mod network_selection;
mod network_views;
mod pairing;

use interface::{Binding, Reconcile, choose_startup_binding, interface_options, reconcile};
use pairing::PendingPairing;

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fluxy_app::{AppConfig, Engine, NetworkPreference};
use fluxy_core::{TrustEntry, TrustStore};
#[cfg(not(target_os = "android"))]
use fluxy_net::default_gateway;
// The interface table now answers on every platform, so these are not gated
// the way they were when Android skipped it.
use fluxy_net::interface::{
    AddressInfo, IpPreference, Selection, SelectionMode, default_route_interface, enumerate,
};
use fluxy_net::{
    DEFAULT_PEER_TTL, DiscoveryConfig, DiscoveryEvent, FALLBACK_PEER_TTL, FALLBACK_PROBE_INTERVAL,
    FallbackConfig, FallbackDiagnostics, FallbackDiscovery, FallbackEvent, HandshakeError,
    MdnsDiscovery, PairingLimiter, PairingPrompt, PeerRecord, PeerSession, SERVICE_TYPE,
    TlsIdentity, client_endpoint_bound, client_pair_async, connect, server_endpoint_bound,
    server_pair_async,
};
use tokio::sync::{Mutex as AsyncMutex, Notify, oneshot, watch};
use uuid::Uuid;

use crate::chat::ChatRuntime;
use crate::contract::{
    AppEvent, ClipboardReceivePolicy, EngineEvent, EventHub, InterfaceOptionView, IpcError,
    NetworkStatusView, PairingEvent, PeerEvent, PeerSummary,
};

const PAIRING_TTL: Duration = Duration::from_secs(120);

/// The plan asks for a two-second look at the interface table so a cable pulled
/// out mid-session is noticed long before the user wonders why nothing connects.
const INTERFACE_POLL_INTERVAL: Duration = Duration::from_secs(2);

fn keeps_mdns(existing: Option<DiscoverySource>, incoming: DiscoverySource) -> bool {
    existing == Some(DiscoverySource::Mdns) && incoming == DiscoverySource::Gateway
}

#[derive(Debug, Clone)]
struct NetworkState {
    state: String,
    detail: String,
    interface: Option<String>,
    local_address: Option<String>,
    listen_addr: Option<String>,
    discovery_port: u16,
    advertised: bool,
    browsing: bool,
    local_addresses: Vec<String>,
    dev_loopback: bool,
    selection_mode: String,
    selection_source: String,
    address_lost: bool,
    interface_index: Option<u32>,
    interface_pinned: bool,
    rebind_count: u32,
    last_rebind_ms: Option<i64>,
    interface_options: Vec<InterfaceOptionView>,
}

impl NetworkState {
    fn starting(dev_loopback: bool, discovery_port: u16) -> Self {
        Self {
            state: "starting".into(),
            detail: "Preparing the LAN listener and discovery.".into(),
            interface: None,
            local_address: None,
            listen_addr: None,
            discovery_port,
            advertised: false,
            browsing: false,
            local_addresses: Vec::new(),
            dev_loopback,
            selection_mode: SelectionMode::Auto.as_str().into(),
            selection_source: String::new(),
            address_lost: false,
            interface_index: None,
            interface_pinned: false,
            rebind_count: 0,
            last_rebind_ms: None,
            interface_options: Vec::new(),
        }
    }

    /// Copy the selection facts that every state transition carries along.
    fn with_selection(mut self, binding: &Binding, pinned: bool) -> Self {
        self.interface = binding.interface();
        self.local_address = Some(binding.selection.display_address());
        self.local_addresses = binding.local_addresses.clone();
        self.selection_mode = binding.mode.as_str().into();
        self.selection_source = binding.selection.source.as_str().into();
        self.address_lost = false;
        self.interface_index = Some(binding.selection.interface.index);
        self.interface_pinned = pinned;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoverySource {
    Mdns,
    Gateway,
    /// Typed in by the user; the counterpart of a network that hides multicast.
    Manual,
    /// Resolved by the platform's NsdManager through the mobile plugin.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Nsd,
}

#[derive(Debug, Clone)]
pub struct NearbyPeer {
    pub device_id: Uuid,
    pub name: String,
    pub platform: String,
    /// Display-only hardware hints; empty for peers that do not advertise them,
    /// and for entries typed in by hand.
    pub manufacturer: String,
    pub model: String,
    pub os_version: String,
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub cert_fingerprint: [u8; 32],
    pub last_seen_ms: i64,
    pub interface: Option<String>,
    source: DiscoverySource,
}

impl NearbyPeer {
    /// Build a peer from what the user typed when discovery cannot see the
    /// other side (a NATed emulator, a network that filters multicast). The
    /// device id is a placeholder until the handshake reports the real one.
    pub fn manual(address: SocketAddr, cert_fingerprint: [u8; 32]) -> Self {
        Self {
            device_id: Uuid::nil(),
            name: address.to_string(),
            platform: "manual".into(),
            // Nothing is known about a hand-typed address.
            manufacturer: String::new(),
            model: String::new(),
            os_version: String::new(),
            addresses: vec![address.ip()],
            port: address.port(),
            cert_fingerprint,
            last_seen_ms: 0,
            interface: None,
            source: DiscoverySource::Manual,
        }
    }

    fn summary(&self) -> PeerSummary {
        PeerSummary {
            device_id: self.device_id.to_string(),
            name: self.name.clone(),
            platform: self.platform.clone(),
            manufacturer: self.manufacturer.clone(),
            model: self.model.clone(),
            os_version: self.os_version.clone(),
            trusted: false,
            online: true,
            clipboard_policy: ClipboardReceivePolicy::Ask,
            auto_accept: crate::contract::DeviceAutoAccept::Inherit,
            paired_at_ms: 0,
            last_seen_ms: Some(self.last_seen_ms),
            addresses: self.addresses.iter().map(ToString::to_string).collect(),
        }
    }

    /// Whether two records would render the same row.
    ///
    /// The UDP probe re-reports every peer it can see, every couple of
    /// seconds, and each report used to become a Peer::Updated event - which
    /// the page answers with a full state snapshot. last_seen is deliberately
    /// left out: it moves on every announcement and is not worth a snapshot,
    /// while the fields below are exactly what the device list shows.
    fn same_appearance(&self, other: &Self) -> bool {
        self.device_id == other.device_id
            && self.name == other.name
            && self.platform == other.platform
            && self.manufacturer == other.manufacturer
            && self.model == other.model
            && self.os_version == other.os_version
            && self.addresses == other.addresses
            && self.port == other.port
            && self.cert_fingerprint == other.cert_fingerprint
            && self.interface == other.interface
    }

    /// The address to dial for this peer: the preferred family first, then the
    /// other one, skipping link-local addresses (they need a scope id that a
    /// discovery record does not carry). Loopback stays as the development
    /// fallback.
    pub fn socket_addr_for(&self, preference: IpPreference) -> Option<SocketAddr> {
        let usable = |address: &IpAddr| {
            let info = AddressInfo::new(*address);
            info.is_selectable()
        };
        let address = self
            .addresses
            .iter()
            .copied()
            .find(|address| {
                usable(address) && !address.is_loopback() && preference.matches(*address)
            })
            .or_else(|| {
                self.addresses
                    .iter()
                    .copied()
                    .find(|address| usable(address) && !address.is_loopback())
            })
            .or_else(|| self.addresses.iter().copied().find(usable))?;
        Some(SocketAddr::new(address, self.port))
    }
}

pub struct NetworkRuntime {
    engine: Arc<Mutex<Engine>>,
    /// The mobile plugin handle, installed by the shell on Android.
    #[cfg(target_os = "android")]
    mobile: std::sync::OnceLock<Arc<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>>,
    #[cfg(not(target_os = "android"))]
    #[allow(dead_code)]
    mobile: std::sync::OnceLock<()>,
    hub: Arc<EventHub>,
    chat: Arc<ChatRuntime>,
    state: Mutex<NetworkState>,
    /// Shared with the chat runtime's address book, which needs the current
    /// address of a peer without owning the discovery state.
    nearby: Arc<Mutex<BTreeMap<Uuid, NearbyPeer>>>,
    fallback_stats: Arc<Mutex<FallbackDiagnostics>>,
    fallback_active: AtomicBool,
    challenges: Mutex<HashMap<String, PendingPairing>>,
    limiter: AsyncMutex<PairingLimiter>,
    pairing_active: AtomicBool,
    started: AtomicBool,
    running: AtomicBool,
    shutdown: Mutex<watch::Sender<bool>>,
    stopped: Notify,
    /// Called before the listener is rebound so active transfers can pause and
    /// keep their checkpoints. The transfer runtime is wired in by AppState.
    rebind_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Turn a plugin discovery answer into the runtime's own record. A malformed
/// fingerprint means the peer cannot be trusted enough to pair with, so it is
/// dropped rather than shown with a broken pin.
#[cfg(target_os = "android")]
fn peer_record(peer: &tauri_plugin_fluxy_mobile::DiscoveredPeer) -> Option<PeerRecord> {
    let device_id = Uuid::parse_str(&peer.device_id).ok()?;
    let fingerprint = peer.fingerprint.trim();
    if fingerprint.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&fingerprint[index * 2..index * 2 + 2], 16).ok()?;
    }
    let address: IpAddr = peer.address.parse().ok()?;
    // NsdManager drops the scope id from IPv6 answers, so a link-local answer
    // is not dialable. Skip that record before it can replace a peer's known
    // usable address set via upsert_nearby.
    if !AddressInfo::new(address).is_selectable() {
        return None;
    }
    let now = Instant::now();
    Some(PeerRecord {
        device_id,
        name: peer.name.clone(),
        platform: peer.platform.clone(),
        // A gateway advertisement carries no hardware hints either.
        manufacturer: String::new(),
        model: String::new(),
        os_version: String::new(),
        protocol_version: fluxy_proto::PROTOCOL_VERSION,
        features: Vec::new(),
        cert_fingerprint: bytes,
        addresses: vec![address],
        port: peer.port,
        interface: None,
        first_seen: now,
        last_seen: now,
        expires_at: now + DEFAULT_PEER_TTL,
    })
}

fn handshake_failure(error: HandshakeError) -> (String, String) {
    let code = match &error {
        HandshakeError::Timeout => "timeout",
        HandshakeError::SasMismatch => "sas_mismatch",
        HandshakeError::Untrusted(_) | HandshakeError::Identity(_) => "trust",
        HandshakeError::RateLimited { .. } => "rate_limited",
        HandshakeError::Pairing(message) if message.contains("rejected") => "pairing_rejected",
        HandshakeError::Pairing(_) => "pairing_failed",
        HandshakeError::Transport(_) | HandshakeError::Protocol(_) => "transport",
        HandshakeError::NoPeerCertificate | HandshakeError::Core(_) | HandshakeError::Random(_) => {
            "pairing_failed"
        }
    };
    (code.into(), error.to_string())
}

/// Whether the engine still holds this manual choice. A monitor tick that
/// evaluated the old manual choice must only clear it while it is still the
/// current preference; a newer `apply_selection` (which calls restart) owns the
/// listener otherwise.
fn is_still_manual_choice(current: &fluxy_net::NetworkSelection, stale: &Selection) -> bool {
    current.mode == SelectionMode::Manual
        && current.address == Some(stale.address)
        && current
            .interface_id
            .as_deref()
            .is_some_and(|id| stale.interface.matches(id))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
