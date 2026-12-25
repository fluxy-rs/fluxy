//! LAN discovery, pairing challenges, and the trusted-peer handshake runtime.
//!
//! This module deliberately keeps all key material in Rust. The WebView only
//! receives peer display data, a six-digit SAS, and stable error codes.

mod accept;
mod discovery;
mod interface;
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
    TlsIdentity, accept, client_endpoint, client_pair_async, connect, server_endpoint_bound,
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

impl NetworkRuntime {
    pub fn new(
        engine: Arc<Mutex<Engine>>,
        hub: Arc<EventHub>,
        chat: Arc<ChatRuntime>,
    ) -> Arc<Self> {
        let nearby: Arc<Mutex<BTreeMap<Uuid, NearbyPeer>>> = Arc::new(Mutex::new(BTreeMap::new()));
        // The chat runtime asks here before every dial, so a session can never
        // hold an address discovery has already replaced. The dial address
        // follows the same IPv4/IPv6 preference as the listener, so a peer
        // that listens on IPv6 is reached through its IPv6 address.
        {
            let lookup = nearby.clone();
            let preference_engine = engine.clone();
            chat.set_address_book(Arc::new(move |device_id: Uuid| {
                let peers = lookup.lock().ok()?;
                let peer = peers.get(&device_id)?;
                let preference = preference_engine
                    .lock()
                    .map(|engine| engine.config().ip_preference)
                    .unwrap_or_default();
                let addr = peer.socket_addr_for(preference)?;
                Some(crate::chat::ChatPeer {
                    device_id,
                    name: peer.name.clone(),
                    platform: peer.platform.clone(),
                    addr,
                })
            }));
        }
        let dev_loopback = engine
            .lock()
            .map(|engine| engine.config().dev_allow_loopback)
            .unwrap_or(false);
        let discovery_port = engine
            .lock()
            .map(|engine| engine.config().discovery_port)
            .unwrap_or(fluxy_net::DISCOVERY_PORT);
        let (shutdown, _) = watch::channel(false);
        Arc::new(Self {
            engine,
            #[cfg(target_os = "android")]
            mobile: std::sync::OnceLock::new(),
            #[cfg(not(target_os = "android"))]
            mobile: std::sync::OnceLock::new(),
            hub,
            chat,
            state: Mutex::new(NetworkState::starting(dev_loopback, discovery_port)),
            nearby,
            fallback_stats: Arc::new(Mutex::new(FallbackDiagnostics::default())),
            fallback_active: AtomicBool::new(false),
            challenges: Mutex::new(HashMap::new()),
            limiter: AsyncMutex::new(PairingLimiter::default()),
            pairing_active: AtomicBool::new(false),
            started: AtomicBool::new(false),
            running: AtomicBool::new(false),
            shutdown: Mutex::new(shutdown),
            stopped: Notify::new(),
            rebind_hook: Mutex::new(None),
        })
    }

    /// Hand the runtime the mobile plugin handle, so it can ask the platform for
    /// the gateway and the discovered peers.
    #[cfg(target_os = "android")]
    pub fn set_mobile(&self, handle: Arc<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>) {
        let _ = self.mobile.set(handle);
    }

    /// Wire the pre-rebind hook. It runs before a network change tears the
    /// listener down, so an active transfer pauses with its checkpoint instead of
    /// failing on a dead socket.
    pub fn attach_rebind_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut current) = self.rebind_hook.lock() {
            *current = Some(hook);
        }
    }

    fn run_rebind_hook(&self) {
        let hook = self
            .rebind_hook
            .lock()
            .ok()
            .and_then(|current| current.clone());
        if let Some(hook) = hook {
            hook();
        }
    }

    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let (shutdown, receiver) = watch::channel(false);
        if let Ok(mut current) = self.shutdown.lock() {
            *current = shutdown;
        }
        // The reset state reports the mode the user chose, not the mode that
        // was bound a moment ago. Building it from `starting()` alone said
        // "automatic" for the whole rebind, so applying a manual selection
        // flipped the panel back to automatic before the new address landed.
        let chosen = self
            .engine
            .lock()
            .map(|engine| engine.config().network.mode)
            .unwrap_or(SelectionMode::Auto);
        if let Ok(mut state) = self.state.lock() {
            let mut next = NetworkState::starting(state.dev_loopback, state.discovery_port);
            next.selection_mode = chosen.as_str().into();
            *state = next;
        }
        self.running.store(true, Ordering::SeqCst);
        self.fallback_active.store(false, Ordering::SeqCst);
        if let Ok(mut stats) = self.fallback_stats.lock() {
            *stats = FallbackDiagnostics::default();
        }
        let runtime = self.clone();
        let guard = self.clone();
        tauri::async_runtime::spawn(async move {
            runtime.run(receiver).await;
            guard.running.store(false, Ordering::SeqCst);
            guard.stopped.notify_waiters();
        });
    }

    /// Stop the listener and discard the memory-only chat transcript. Used on
    /// exit and when the network identity is rotated.
    pub fn stop(&self) {
        self.stop_listener();
        self.chat.reset();
    }

    /// Stop the listener and its sessions without discarding the transcript:
    /// a rebind, a device rename or an address-family change does not make the
    /// conversation stale.
    fn stop_listener(&self) {
        self.started.store(false, Ordering::SeqCst);
        self.fallback_active.store(false, Ordering::SeqCst);
        if let Ok(shutdown) = self.shutdown.lock() {
            let _ = shutdown.send(true);
        }
        self.chat.reset_connections();
        self.clear_nearby();
        self.state
            .lock()
            .map(|mut state| {
                state.state = "stopped".into();
                state.detail = "The LAN runtime is stopped.".into();
                state.advertised = false;
                state.browsing = false;
            })
            .ok();
    }

    /// Restart the whole LAN runtime so a rotated identity replaces both the
    /// QUIC certificate and the mDNS advertisement fingerprint. This discards
    /// the memory-only chat transcript.
    pub fn restart(self: &Arc<Self>) {
        self.stop();
        self.spawn_restart();
    }

    /// Restart the listener while keeping the chat transcript: the conversation
    /// is not invalidated by an address-family change, a selection change, a
    /// device rename or a network rebind.
    pub fn restart_preserving_chat(self: &Arc<Self>) {
        self.stop_listener();
        self.spawn_restart();
    }

    fn spawn_restart(self: &Arc<Self>) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            // The old run owns the QUIC endpoint and mDNS daemon. Wait for it to
            // release both before binding again; a fixed short grace period is
            // enough for the two local socket handles.
            for _ in 0..20 {
                if !runtime.running.load(Ordering::SeqCst) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            runtime.start();
        });
    }

    /// Startup failures used to end the run without a monitor: if the listener
    /// could not be chosen or bound, nothing looked at the interface table
    /// again until the next manual action. Retry on the monitor interval until
    /// this run is shut down by a newer restart.
    fn spawn_start_retry(self: &Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = shutdown.changed() => {}
                _ = tokio::time::sleep(INTERFACE_POLL_INTERVAL) => {
                    if !*shutdown.borrow() {
                        runtime.restart_preserving_chat();
                    }
                }
            }
        });
    }

    pub fn pairing_in_progress(&self) -> bool {
        self.pairing_active.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> NetworkStatusView {
        let state = self
            .state
            .lock()
            .map(|state| state.clone())
            .unwrap_or_else(|_| NetworkState::starting(false, fluxy_net::DISCOVERY_PORT));
        let (nearby_count, fallback_peers) = self
            .nearby
            .lock()
            .map(|peers| {
                (
                    peers.len() as u32,
                    peers
                        .values()
                        .filter(|peer| peer.source == DiscoverySource::Gateway)
                        .count() as u32,
                )
            })
            .unwrap_or((0, 0));
        let fallback = self
            .fallback_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        let ip_preference = self
            .engine
            .lock()
            .map(|engine| engine.config().ip_preference)
            .unwrap_or_default();
        NetworkStatusView {
            state: state.state,
            detail: state.detail,
            interface: state.interface,
            local_address: state.local_address,
            listen_addr: state.listen_addr,
            discovery_port: state.discovery_port,
            mdns_service: SERVICE_TYPE.to_string(),
            advertised: state.advertised,
            browsing: state.browsing,
            nearby_count,
            local_addresses: state.local_addresses,
            dev_loopback: state.dev_loopback,
            selection_mode: state.selection_mode,
            selection_source: state.selection_source,
            address_lost: state.address_lost,
            ip_preference: ip_preference.as_str().into(),
            interface_index: state.interface_index,
            interface_pinned: state.interface_pinned,
            rebind_count: state.rebind_count,
            last_rebind_ms: state.last_rebind_ms,
            interface_options: state.interface_options,
            fallback_active: self.fallback_active.load(Ordering::SeqCst),
            fallback_gateway: fallback.gateway,
            fallback_targets: fallback.targets,
            fallback_probes_sent: fallback.probes_sent,
            fallback_responses: fallback.responses_received,
            fallback_peers,
            fallback_last_error: fallback.last_error,
        }
    }

    pub fn peer_summaries(&self, trusted: &[TrustEntry]) -> Vec<PeerSummary> {
        let mut merged: BTreeMap<String, PeerSummary> = BTreeMap::new();
        for entry in trusted {
            merged.insert(entry.device_id.to_string(), PeerSummary::from(entry));
        }
        if let Ok(peers) = self.nearby.lock() {
            for peer in peers.values() {
                let id = peer.device_id.to_string();
                let nearby = peer.summary();
                match merged.get_mut(&id) {
                    Some(existing) => {
                        existing.online = true;
                        existing.last_seen_ms = nearby.last_seen_ms;
                        existing.addresses = nearby.addresses;
                        // Discovery reports what the peer calls itself right now;
                        // the trust entry only holds the name it used at pairing
                        // time, so a rename or a reinstall would otherwise leave
                        // the list showing a stale label forever.
                        if !nearby.name.is_empty() {
                            existing.name = nearby.name;
                        }
                        // The trust store does not persist the hardware hints,
                        // so a live advertisement is the only source for a paired
                        // peer. An older peer sends none, hence the emptiness
                        // check: a known value must never be overwritten with
                        // nothing just because the peer went quiet.
                        for (target, source) in [
                            (&mut existing.manufacturer, &nearby.manufacturer),
                            (&mut existing.model, &nearby.model),
                            (&mut existing.os_version, &nearby.os_version),
                        ] {
                            if !source.is_empty() {
                                target.clone_from(source);
                            }
                        }
                        if !existing.trusted {
                            existing.platform = nearby.platform;
                        }
                    }
                    None => {
                        merged.insert(id, nearby);
                    }
                }
            }
        }
        merged.into_values().collect()
    }

    /// Everything discovery has seen recently, newest first.
    pub fn nearby_snapshot(&self) -> Vec<NearbyPeer> {
        let now = now_ms();
        let mut peers: Vec<NearbyPeer> = self
            .nearby
            .lock()
            .map(|peers| {
                peers
                    .values()
                    .filter(|peer| now - peer.last_seen_ms < DEFAULT_PEER_TTL.as_millis() as i64)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        peers.sort_by_key(|peer| std::cmp::Reverse(peer.last_seen_ms));
        peers
    }

    pub fn nearby_peer(&self, device_id: &str) -> Result<NearbyPeer, IpcError> {
        let id = Uuid::parse_str(device_id).map_err(|_| IpcError::internal("invalid peer id"))?;
        self.nearby
            .lock()
            .map_err(|_| IpcError::internal("peer table unavailable"))?
            .get(&id)
            .cloned()
            .ok_or_else(|| IpcError {
                code: "peer_not_found".into(),
                code_number: 4104,
                message: "peer is no longer nearby".into(),
                retryable: true,
            })
    }

    /// What the mobile shell reports about the active link, if anything.
    #[cfg(target_os = "android")]
    async fn mobile_network_info(&self) -> Option<tauri_plugin_fluxy_mobile::LocalNetworkInfo> {
        let Some(handle) = self.mobile.get() else {
            tracing::warn!("no mobile plugin handle; the platform network facts stay unknown");
            return None;
        };
        match handle.local_network_info().await {
            Ok(info) => {
                tracing::info!(
                    gateway = ?info.gateway,
                    interface = ?info.interface,
                    addresses = ?info.addresses,
                    wifi = info.wifi,
                    "platform network facts"
                );
                Some(info)
            }
            Err(error) => {
                tracing::warn!(%error, "the platform network facts could not be read");
                None
            }
        }
    }

    /// The gateway the mobile shell reports, if any.
    #[cfg(target_os = "android")]
    async fn mobile_network_gateway(&self) -> Option<std::net::Ipv4Addr> {
        self.mobile_network_info()
            .await
            .and_then(|info| info.gateway)
            .and_then(|text| text.parse::<std::net::Ipv4Addr>().ok())
    }

    async fn run(self: Arc<Self>, shutdown: watch::Receiver<bool>) {
        self.run_inner(shutdown).await;
    }

    async fn run_inner(self: Arc<Self>, shutdown: watch::Receiver<bool>) {
        let (config, identity, tls) = match self.startup_identity() {
            Ok(value) => value,
            Err(error) => {
                self.set_state(NetworkState {
                    state: "unavailable".into(),
                    detail: error,
                    dev_loopback: false,
                    discovery_port: fluxy_net::DISCOVERY_PORT,
                    ..NetworkState::starting(false, fluxy_net::DISCOVERY_PORT)
                });
                return;
            }
        };

        let interfaces = enumerate().unwrap_or_default();
        let default_route = default_route_interface();
        #[cfg(target_os = "android")]
        let mobile_info = self.mobile_network_info().await;
        #[cfg(not(target_os = "android"))]
        let mobile_info: Option<tauri_plugin_fluxy_mobile::LocalNetworkInfo> = None;
        let startup = match choose_startup_binding(
            &config,
            &interfaces,
            default_route.as_deref(),
            mobile_info.as_ref(),
        ) {
            Ok(startup) => startup,
            Err(error) => {
                let still_current = self
                    .engine
                    .lock()
                    .map(|engine| engine.config().network == config.network)
                    .unwrap_or(false);
                if !still_current {
                    tracing::info!(
                        "a newer network choice arrived while the listener was starting; leaving it to that restart"
                    );
                    return;
                }
                // The plan's 2003: the chosen interface or address is not usable,
                // and the message says what to do about it.
                self.set_state(NetworkState {
                    state: "unavailable".into(),
                    detail: error.to_string(),
                    selection_mode: config.network.mode.as_str().into(),
                    address_lost: config.network.mode == SelectionMode::Manual,
                    interface_options: interface_options(
                        &interfaces,
                        default_route.as_deref(),
                        None,
                        config.ip_preference,
                    ),
                    dev_loopback: config.dev_allow_loopback,
                    discovery_port: config.discovery_port,
                    ..NetworkState::starting(config.dev_allow_loopback, config.discovery_port)
                });
                self.spawn_start_retry(shutdown);
                return;
            }
        };
        // Only the snapshot this run evaluated may be cleared. An
        // apply_selection that landed while startup was binding owns the next
        // run; do not overwrite its choice with the automatic fallback.
        {
            let Ok(mut engine) = self.engine.lock() else {
                return;
            };
            if engine.config().network != config.network {
                tracing::info!(
                    "a newer network choice arrived while the listener was starting; leaving it to that restart"
                );
                return;
            }
            if startup.fell_back {
                tracing::warn!(
                    "the manual network choice is unavailable at startup; falling back to automatic selection"
                );
                if let Err(error) = engine.set_network_selection(NetworkPreference::auto()) {
                    tracing::warn!(%error, "could not clear the manual selection");
                }
            }
        }
        let binding = startup.binding;
        let options = interface_options(
            &interfaces,
            default_route.as_deref(),
            Some(&binding.selection.interface.name),
            config.ip_preference,
        );
        let listen = SocketAddr::new(binding.selection.address, config.listen_port);
        let (endpoint, pinned) =
            match server_endpoint_bound(&tls, listen, Some(&binding.selection.binding())).await {
                Ok(value) => value,
                Err(error) => {
                    self.set_state(
                        NetworkState {
                            state: "unavailable".into(),
                            detail: format!("listener failed: {error}"),
                            interface_options: options,
                            dev_loopback: config.dev_allow_loopback,
                            discovery_port: config.discovery_port,
                            ..NetworkState::starting(
                                config.dev_allow_loopback,
                                config.discovery_port,
                            )
                        }
                        .with_selection(&binding, false),
                    );
                    self.spawn_start_retry(shutdown);
                    return;
                }
            };
        // Remember the real port: the config usually says 0 ("let the OS pick")
        // and the UI needs something a peer can dial.
        if let Ok(mut engine) = self.engine.lock()
            && let Ok(actual) = endpoint.local_addr()
        {
            engine.set_bound_port(actual.port());
        }
        let actual = match endpoint.local_addr() {
            Ok(actual) => actual,
            Err(error) => {
                self.set_state(
                    NetworkState {
                        state: "unavailable".into(),
                        detail: format!("listener address unavailable: {error}"),
                        interface_options: options,
                        dev_loopback: config.dev_allow_loopback,
                        discovery_port: config.discovery_port,
                        ..NetworkState::starting(config.dev_allow_loopback, config.discovery_port)
                    }
                    .with_selection(&binding, pinned),
                );
                self.spawn_start_retry(shutdown);
                return;
            }
        };

        let mut base_state = NetworkState {
            state: "listening".into(),
            detail: "The LAN listener is ready; discovery is starting.".into(),
            interface: None,
            local_address: None,
            listen_addr: Some(actual.to_string()),
            discovery_port: config.discovery_port,
            advertised: false,
            browsing: false,
            local_addresses: Vec::new(),
            dev_loopback: config.dev_allow_loopback,
            interface_options: options,
            ..NetworkState::starting(config.dev_allow_loopback, config.discovery_port)
        }
        .with_selection(&binding, pinned);
        self.set_state(base_state.clone());

        let discovery_config = DiscoveryConfig {
            interface: Some(binding.selection.interface.discovery_name().to_string()),
            // Advertise the address the listener actually bound. Advertising
            // every address on the interface sent IPv4-only peers to a family
            // nobody was listening on when the IPv6 preference was selected.
            address: Some(binding.selection.address),
            allow_loopback: binding.loopback(),
            peer_ttl: DEFAULT_PEER_TTL,
        };
        let mdns = MdnsDiscovery::start(
            identity.device_id(),
            &config.device_name,
            std::env::consts::OS,
            actual.port(),
            tls.fingerprint,
            discovery_config,
        )
        .await;
        let mdns_error = mdns.as_ref().err().map(ToString::to_string);
        if let Some(error) = &mdns_error {
            tracing::warn!(%error, "mDNS discovery is unavailable");
        }

        // Android hides the interface table and the default route from apps, so
        // the gateway the fallback probe aims at comes from the plugin; desktop
        // reads it from the OS.
        #[cfg(target_os = "android")]
        let gateway = self.mobile_network_gateway().await;
        #[cfg(not(target_os = "android"))]
        let gateway = default_gateway();
        tracing::info!(
            gateway = ?gateway,
            interface = %binding.selection.interface.label,
            "starting the fallback probe"
        );
        // On Android the interface table is unreadable and the selection is a
        // wildcard, so its name ("any") is not a device the fallback could bind
        // to; leave the choice to the OS.
        #[cfg(target_os = "android")]
        let interface = None;
        #[cfg(not(target_os = "android"))]
        let interface = Some(binding.selection.interface.discovery_name().to_string());
        let fallback_config = FallbackConfig {
            bind_port: config.discovery_port,
            interface,
            allow_loopback: binding.loopback(),
            peer_ttl: FALLBACK_PEER_TTL,
            probe_interval: FALLBACK_PROBE_INTERVAL,
            broadcast: true,
            gateway,
            probe_targets: Vec::new(),
        };
        let fallback = if binding.selection.address.is_ipv4() {
            Some(
                FallbackDiscovery::start(
                    identity.device_id(),
                    &config.device_name,
                    std::env::consts::OS,
                    actual.port(),
                    tls.fingerprint,
                    fallback_config,
                    self.fallback_stats.clone(),
                )
                .await,
            )
        } else {
            // The gateway probe is IPv4: its announcement carries the source
            // IPv4 address. With an IPv6 listener that address has no socket,
            // so leave the fallback off instead of advertising a dead one.
            None
        };
        let fallback_error = fallback
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .map(ToString::to_string);
        if let Some(error) = &fallback_error {
            tracing::warn!(%error, "UDP fallback discovery could not start");
        }
        let mdns_ok = mdns.is_ok();
        let fallback_ok = fallback.as_ref().is_some_and(|result| result.is_ok());
        let fallback_skipped = fallback.is_none();
        self.fallback_active.store(fallback_ok, Ordering::SeqCst);
        if let Some(error) = &fallback_error
            && let Ok(mut stats) = self.fallback_stats.lock()
        {
            stats.last_error = Some(format!("start failed: {error}"));
        }

        base_state.advertised = mdns_ok || fallback_ok;
        base_state.browsing = mdns_ok || fallback_ok;
        base_state.state = if mdns_ok || fallback_ok {
            "discovering".into()
        } else {
            "listener_only".into()
        };
        base_state.detail = if fallback_skipped {
            match &mdns_error {
                None => {
                    "mDNS discovery is active; the IPv4 gateway fallback is off for an IPv6 listener."
                        .into()
                }
                Some(error) => format!(
                    "mDNS unavailable: {error}; the IPv4 gateway fallback is off for an IPv6 listener."
                ),
            }
        } else {
            match (&mdns_error, &fallback_error) {
                (None, None) => {
                    "mDNS discovery and UDP gateway fallback are active on the LAN.".into()
                }
                (None, Some(error)) => {
                    format!("mDNS discovery is active; UDP fallback unavailable: {error}")
                }
                (Some(error), None) => {
                    format!("mDNS unavailable: {error}; UDP gateway fallback is active.")
                }
                (Some(mdns), Some(fallback)) => {
                    format!("mDNS unavailable: {mdns}; UDP fallback unavailable: {fallback}")
                }
            }
        };
        self.set_state(base_state);

        self.spawn_accept(endpoint.clone(), shutdown.clone());
        if let Ok(discovery) = mdns {
            self.spawn_discovery(discovery, shutdown.clone());
        }
        if let Some(Ok(fallback)) = fallback {
            let gateway = self
                .fallback_stats
                .lock()
                .ok()
                .and_then(|stats| stats.gateway.clone());
            tracing::info!(
                gateway = ?gateway,
                port = config.discovery_port,
                "UDP gateway discovery fallback is active"
            );
            self.spawn_fallback(fallback, shutdown.clone());
        }
        // Android has no mDNS socket and no interface table, so the platform
        // resolver feeds the nearby table instead.
        #[cfg(target_os = "android")]
        self.spawn_platform_discovery(actual.port(), shutdown.clone());
        self.spawn_monitor(binding, config.dev_allow_loopback, shutdown);
    }

    /// Watch the interface table every two seconds.
    ///
    /// Automatic mode follows the network. A manual choice belongs to the
    /// network it was made on: when its address disappears the monitor switches
    /// to the automatic pick instead of holding a dead IP, and only reports 2003
    /// when automatic selection has no candidate left.
    fn spawn_monitor(
        self: &Arc<Self>,
        binding: Binding,
        allow_loopback: bool,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        let mut current = binding.selection;
        let mode = binding.mode;
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(INTERFACE_POLL_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;
            let mut lost = false;
            loop {
                tokio::select! {
                    _ = shutdown.changed() => return,
                    _ = ticker.tick() => {}
                }
                let interfaces = match enumerate() {
                    Ok(interfaces) => interfaces,
                    Err(error) => {
                        tracing::warn!(%error, "interface enumeration failed");
                        continue;
                    }
                };
                let default_route = default_route_interface();
                // Read the preference every tick so changing it while a manual
                // choice is bound still reaches the next automatic fallback.
                let preference = runtime
                    .engine
                    .lock()
                    .map(|engine| engine.config().ip_preference)
                    .unwrap_or_default();
                let options = interface_options(
                    &interfaces,
                    default_route.as_deref(),
                    Some(&current.interface.name),
                    preference,
                );
                runtime.update_interface_options(options);
                match reconcile(
                    &interfaces,
                    default_route.as_deref(),
                    mode,
                    &current,
                    allow_loopback,
                    preference,
                ) {
                    Reconcile::Keep => {
                        if lost {
                            tracing::info!("the chosen address is back");
                            // mark_lost left the state at "unavailable"; without
                            // a rebind no snapshot ever restores it, so a manual
                            // choice that came back stayed stuck on the warning.
                            runtime.rebind(&current, "the chosen address is back");
                            return;
                        }
                    }
                    Reconcile::Rebind(selection) => {
                        current = *selection;
                        runtime.rebind(&current, "the network changed");
                        return;
                    }
                    Reconcile::Fallback(selection) => {
                        runtime.fallback_to_auto(&current, &selection);
                        return;
                    }
                    Reconcile::Lost(detail) => {
                        if !lost {
                            lost = true;
                            tracing::warn!(%detail, "the bound address is gone");
                        }
                        runtime.mark_lost(&current, &detail, mode);
                    }
                }
            }
        });
    }

    /// Rebind the listener after a network change. Active transfers pause first so
    /// they keep their checkpoints and resume through the normal flow.
    fn rebind(self: &Arc<Self>, selection: &Selection, reason: &str) {
        tracing::info!(
            address = %selection.display_address(),
            interface = %selection.interface.name,
            label = %selection.interface.label,
            reason,
            "rebinding the LAN listener");
        self.run_rebind_hook();
        if let Ok(mut state) = self.state.lock() {
            state.rebind_count = state.rebind_count.saturating_add(1);
            state.last_rebind_ms = Some(now_ms());
        }
        self.restart_preserving_chat();
    }

    /// The manual address vanished with its network. Drop the session choice and
    /// keep the listener on the automatic pick: the preference is never
    /// persisted, and holding the stale address would only leave the device
    /// unreachable until someone noticed.
    ///
    /// The clear is a compare-and-set against the choice that was evaluated as
    /// stale. A monitor tick already in flight must not wipe a newer manual
    /// selection applied while it was running; that selection's own restart
    /// owns the listener instead.
    fn fallback_to_auto(self: &Arc<Self>, stale: &Selection, next: &Selection) {
        let Ok(mut engine) = self.engine.lock() else {
            tracing::warn!("engine state poisoned; skipping the automatic fallback");
            return;
        };
        let still_stale = engine
            .network_selection()
            .ok()
            .is_some_and(|current| is_still_manual_choice(&current, stale));
        if !still_stale {
            tracing::info!(
                "a newer network choice replaced the stale manual selection; leaving that restart in charge"
            );
            return;
        }
        tracing::warn!(
            address = %stale.display_address(),
            interface = %stale.interface.name,
            "the chosen address is gone; falling back to automatic selection"
        );
        if let Err(error) = engine.set_network_selection(NetworkPreference::auto()) {
            tracing::warn!(%error, "could not clear the manual selection");
        }
        drop(engine);
        self.rebind(
            next,
            "the chosen address is gone; falling back to automatic selection",
        );
    }

    /// Report a vanished address without changing the selection (2003).
    fn mark_lost(&self, selection: &Selection, detail: &str, mode: SelectionMode) {
        let options = self
            .state
            .lock()
            .map(|state| state.interface_options.clone())
            .unwrap_or_default();
        if let Ok(mut state) = self.state.lock() {
            state.state = "unavailable".into();
            state.detail = format!(
                "{detail}; pick another interface under Devices → Local network, or plug the network back in"
            );
            state.local_address = Some(selection.display_address());
            state.interface = Some(selection.interface.label.clone());
            state.interface_index = Some(selection.interface.index);
            state.selection_source = selection.source.as_str().into();
            // True only when a signed-in manual choice (never the automatic
            // pick) is what vanished, matching the field's documented meaning.
            state.address_lost = mode == SelectionMode::Manual;
            state.interface_options = options;
        }
        self.hub.bump_snapshot();
    }

    fn update_interface_options(&self, options: Vec<InterfaceOptionView>) {
        // The monitor ticks every two seconds. Bumping the snapshot version on
        // an unchanged list made every later peer or trust event look stale to
        // the page, which then refetched the whole snapshot for nothing.
        let changed = match self.state.lock() {
            Ok(mut state) => {
                if state.interface_options == options {
                    false
                } else {
                    state.interface_options = options;
                    true
                }
            }
            Err(_) => false,
        };
        if changed {
            self.hub.bump_snapshot();
        }
    }

    /// Change the session selection from the device page: update the in-memory
    /// preference (it is never persisted), then restart the LAN runtime so the
    /// new address is bound immediately.
    pub fn apply_selection(&self, selection: fluxy_net::NetworkSelection) -> Result<(), IpcError> {
        {
            let mut engine = self
                .engine
                .lock()
                .map_err(|_| IpcError::internal("engine state poisoned"))?;
            let preference = fluxy_app::NetworkPreference {
                mode: selection.mode,
                interface_id: selection.interface_id.clone(),
                address: selection.address.map(|address| {
                    fluxy_net::interface::format_address(address, selection.interface_id.as_deref())
                }),
            };
            engine
                .set_network_selection(preference)
                .map_err(|error| IpcError {
                    code: "network_unavailable".into(),
                    code_number: error.code_number,
                    message: error.to_string(),
                    retryable: true,
                })?;
        }
        // Publish the mode the user just chose before the runtime moves.
        // The restart is asynchronous, so a snapshot taken here would still
        // describe the previous binding - and the settings panel seeds itself
        // from that snapshot, which is how an applied manual selection flipped
        // back to automatic for a second.
        if let Ok(mut state) = self.state.lock() {
            state.selection_mode = selection.mode.as_str().into();
            state.address_lost = false;
        }
        self.hub.bump_snapshot();
        Ok(())
    }

    fn startup_identity(&self) -> Result<(AppConfig, fluxy_core::Identity, TlsIdentity), String> {
        let engine = self
            .engine
            .lock()
            .map_err(|_| "engine state poisoned".to_string())?;
        Ok((
            engine.config().clone(),
            engine.identity().clone(),
            engine.tls().clone(),
        ))
    }

    fn network_identity(
        &self,
    ) -> Result<(fluxy_core::Identity, TlsIdentity, TrustStore, Uuid), (String, String)> {
        let engine = self
            .engine
            .lock()
            .map_err(|_| ("internal".into(), "engine state poisoned".into()))?;
        Ok((
            engine.identity().clone(),
            engine.tls().clone(),
            engine.trust_snapshot(),
            engine.identity().device_id(),
        ))
    }

    fn set_state(&self, state: NetworkState) {
        let state_for_event = state.clone();
        if let Ok(mut current) = self.state.lock() {
            *current = state;
        }
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Engine {
            data: EngineEvent::NetworkChanged {
                state: state_for_event.state,
                detail: state_for_event.detail,
            },
        });
    }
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
mod tests {
    use super::interface::{choose_binding, choose_startup_binding};
    use super::*;
    use fluxy_net::interface::{InterfaceInfo, IpPreference};

    fn interface(
        name: &str,
        index: u32,
        kind: fluxy_net::interface::InterfaceKind,
        addresses: &[&str],
    ) -> InterfaceInfo {
        InterfaceInfo {
            name: name.to_string(),
            label: name.to_string(),
            description: None,
            index,
            kind,
            up: true,
            addresses: addresses
                .iter()
                .map(|text| fluxy_net::interface::AddressInfo::new(text.parse().expect("address")))
                .collect(),
        }
    }

    fn wifi() -> InterfaceInfo {
        interface(
            "Wi-Fi",
            12,
            fluxy_net::interface::InterfaceKind::Wireless,
            &["192.168.1.20"],
        )
    }

    fn ethernet() -> InterfaceInfo {
        interface(
            "Ethernet",
            7,
            fluxy_net::interface::InterfaceKind::Ethernet,
            &["10.0.0.5"],
        )
    }

    fn peer(port: u16, last_seen_ms: i64) -> NearbyPeer {
        NearbyPeer {
            device_id: Uuid::nil(),
            name: "Laptop".into(),
            platform: "windows".into(),
            manufacturer: "Microsoft".into(),
            model: "Surface".into(),
            os_version: "11".into(),
            addresses: vec!["192.168.1.20".parse().expect("address")],
            port,
            cert_fingerprint: [0; 32],
            last_seen_ms,
            interface: Some("Wi-Fi".into()),
            source: DiscoverySource::Gateway,
        }
    }

    #[test]
    fn a_repeated_announcement_is_not_a_change() {
        let first = peer(5000, 1);
        // last_seen moves on every probe and must not count as news: it would
        // make the page refetch a full snapshot every probe interval.
        assert!(first.same_appearance(&peer(5000, 99)));
        assert!(!first.same_appearance(&peer(5001, 1)));
        let mut renamed = peer(5000, 1);
        renamed.name = "Other".into();
        assert!(!first.same_appearance(&renamed));
    }

    fn selection(interface: InterfaceInfo, address: &str) -> Selection {
        Selection {
            interface,
            address: address.parse().expect("address"),
            source: fluxy_net::interface::SelectionSource::DefaultRoute,
        }
    }

    /// A manual pick on a machine with more than one NIC binds that NIC. The
    /// platform facts are ignored, which is what failed on the car head unit:
    /// the Android branch used the plugin address and the chosen one never
    /// reached the listener.
    #[test]
    fn a_manual_pick_beats_the_platform_address() {
        let config = AppConfig {
            network: fluxy_app::NetworkPreference {
                mode: SelectionMode::Manual,
                interface_id: Some("Ethernet".into()),
                address: Some("10.0.0.5".into()),
            },
            ..AppConfig::default()
        };
        let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
            gateway: None,
            interface: Some("wlan0".into()),
            addresses: vec!["192.168.43.4".into()],
            wifi: true,
            hotspot: false,
        };

        let binding = choose_binding(&config, &[wifi(), ethernet()], None, Some(&platform))
            .expect("the table answers");

        assert_eq!(binding.selection.address.to_string(), "10.0.0.5");
        assert_eq!(binding.selection.interface.name, "Ethernet");
        assert_eq!(binding.mode, SelectionMode::Manual);
    }

    /// Without a table the platform address is all there is, so a manual pick
    /// is an error rather than a silent bind of something else.
    #[test]
    fn a_manual_pick_without_a_table_is_refused() {
        let config = AppConfig {
            network: fluxy_app::NetworkPreference {
                mode: SelectionMode::Manual,
                interface_id: Some("eth0".into()),
                address: Some("192.168.195.2".into()),
            },
            ..AppConfig::default()
        };
        let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
            gateway: None,
            interface: Some("wlan0".into()),
            addresses: vec!["192.168.43.4".into()],
            wifi: true,
            hotspot: false,
        };

        let result = choose_binding(&config, &[], None, Some(&platform));
        assert!(
            result.is_err(),
            "a manual pick must not bind another address"
        );
    }

    /// With no table and automatic mode, the platform link is the answer.
    #[test]
    fn automatic_mode_falls_back_to_the_platform_address() {
        let config = AppConfig::default();
        let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
            gateway: None,
            interface: Some("wlan0".into()),
            addresses: vec!["192.168.43.4".into()],
            wifi: true,
            hotspot: false,
        };

        let binding = choose_binding(&config, &[], None, Some(&platform)).expect("platform");
        assert_eq!(binding.selection.address.to_string(), "192.168.43.4");
        assert_eq!(binding.selection.interface.name, "wlan0");
    }
    #[test]
    fn automatic_mode_follows_a_better_interface() {
        let current = selection(wifi(), "192.168.1.20");
        // The same table keeps the same address.
        assert_eq!(
            reconcile(
                &[wifi(), ethernet()],
                Some("Wi-Fi"),
                SelectionMode::Auto,
                &current,
                false,
                IpPreference::Ipv4
            ),
            Reconcile::Keep
        );
        // The default route moved to Ethernet: the listener follows it.
        match reconcile(
            &[wifi(), ethernet()],
            Some("Ethernet"),
            SelectionMode::Auto,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Rebind(next) => {
                assert_eq!(next.interface.name, "Ethernet");
                assert_eq!(next.address.to_string(), "10.0.0.5");
            }
            other => panic!("expected a rebind, got {other:?}"),
        }
    }

    #[test]
    fn ipv6_preference_changes_the_auto_pick_and_the_chooser_order() {
        let wifi = interface(
            "Wi-Fi",
            12,
            fluxy_net::interface::InterfaceKind::Wireless,
            &["192.168.1.20", "2001:db8::20", "fe80::20"],
        );
        let interfaces = vec![ethernet(), wifi];
        let v4 = choose_binding(&AppConfig::default(), &interfaces, Some("Wi-Fi"), None)
            .expect("IPv4 first");
        assert_eq!(v4.selection.interface.name, "Wi-Fi");
        assert_eq!(v4.selection.address.to_string(), "192.168.1.20");

        let config = AppConfig {
            ip_preference: IpPreference::Ipv6,
            ..AppConfig::default()
        };
        let v6 = choose_binding(&config, &interfaces, Some("Wi-Fi"), None).expect("IPv6 first");
        assert_eq!(v6.selection.interface.name, "Wi-Fi");
        assert_eq!(v6.selection.address.to_string(), "2001:db8::20");

        let options = interface_options(
            &interfaces,
            Some("Wi-Fi"),
            Some(&v6.selection.interface.name),
            IpPreference::Ipv6,
        );
        assert_eq!(options[0].name, "Wi-Fi");
        assert!(options[0].recommended);
        assert_eq!(options[0].addresses[0], "2001:db8::20");
        assert!(
            !options[0]
                .addresses
                .iter()
                .any(|address| address.contains("fe80"))
        );

        // The default-route adapter still wins: IPv6 first does not move to a
        // non-default adapter that alone has an IPv6 address.
        let still_default = choose_binding(&config, &interfaces, Some("Ethernet"), None)
            .expect("default route still wins");
        assert_eq!(still_default.selection.interface.name, "Ethernet");
        assert_eq!(still_default.selection.address.to_string(), "10.0.0.5");
    }

    #[test]
    fn a_link_local_only_interface_is_not_a_candidate() {
        let only_link_local = interface(
            "Wi-Fi",
            12,
            fluxy_net::interface::InterfaceKind::Wireless,
            &["fe80::20", "169.254.12.3"],
        );
        assert!(choose_binding(&AppConfig::default(), &[only_link_local], None, None).is_err());
    }

    #[test]
    fn automatic_mode_reports_a_missing_network() {
        let current = selection(wifi(), "192.168.1.20");
        match reconcile(
            &[],
            None,
            SelectionMode::Auto,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Lost(detail) => assert!(detail.contains("connect Ethernet or Wi-Fi")),
            other => panic!("expected a loss, got {other:?}"),
        }
    }

    #[test]
    fn a_replaced_manual_choice_is_not_the_stale_one() {
        let wifi_choice =
            fluxy_net::NetworkSelection::manual("Wi-Fi", "192.168.1.20".parse().unwrap(), 53000);
        assert!(is_still_manual_choice(
            &wifi_choice,
            &selection(wifi(), "192.168.1.20")
        ));
        // The same interface with a new DHCP address is a different choice.
        assert!(!is_still_manual_choice(
            &wifi_choice,
            &selection(wifi(), "192.168.1.99")
        ));
        // A newer manual selection elsewhere must win over a stale tick.
        let ethernet_choice =
            fluxy_net::NetworkSelection::manual("Ethernet", "10.0.0.5".parse().unwrap(), 53000);
        assert!(is_still_manual_choice(
            &ethernet_choice,
            &selection(ethernet(), "10.0.0.5")
        ));
        assert!(!is_still_manual_choice(
            &ethernet_choice,
            &selection(wifi(), "192.168.1.20")
        ));
        // Automatic selection is never the stale manual choice.
        let automatic = fluxy_net::NetworkSelection::auto(53000, false);
        assert!(!is_still_manual_choice(
            &automatic,
            &selection(wifi(), "192.168.1.20")
        ));
    }

    #[test]
    fn manual_mode_falls_back_to_automatic_when_the_address_is_gone() {
        let current = selection(wifi(), "192.168.1.20");
        // Still there: keep.
        assert_eq!(
            reconcile(
                &[wifi(), ethernet()],
                Some("Ethernet"),
                SelectionMode::Manual,
                &current,
                false,
                IpPreference::Ipv4
            ),
            Reconcile::Keep
        );
        // A better interface appearing does not move a manual choice.
        assert_eq!(
            reconcile(
                &[wifi(), ethernet()],
                Some("Ethernet"),
                SelectionMode::Manual,
                &current,
                false,
                IpPreference::Ipv4
            ),
            Reconcile::Keep
        );
        // Gone: the automatic pick takes over instead of holding a dead IP.
        match reconcile(
            &[ethernet()],
            None,
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Fallback(next) => {
                assert_eq!(next.interface.name, "Ethernet");
                assert_eq!(next.address.to_string(), "10.0.0.5");
            }
            other => panic!("expected a fallback, got {other:?}"),
        }
        // A disabled adapter keeps the name but loses the address; the healthy
        // interface still takes over.
        let mut down = wifi();
        down.up = false;
        assert!(matches!(
            reconcile(
                &[down, ethernet()],
                None,
                SelectionMode::Manual,
                &current,
                false,
                IpPreference::Ipv4
            ),
            Reconcile::Fallback(_)
        ));
        // The interface may stay while DHCP hands it a different address.
        let moved = interface(
            "Wi-Fi",
            12,
            fluxy_net::interface::InterfaceKind::Wireless,
            &["192.168.1.99"],
        );
        match reconcile(
            &[moved],
            None,
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Fallback(next) => assert_eq!(next.address.to_string(), "192.168.1.99"),
            other => panic!("expected a fallback, got {other:?}"),
        }
        // No candidate at all: report the loss with the address named.
        match reconcile(
            &[],
            None,
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Lost(detail) => {
                assert!(detail.contains("192.168.1.20"), "{detail}");
                assert!(detail.contains("Wi-Fi"), "{detail}");
            }
            other => panic!("expected a loss, got {other:?}"),
        }
    }

    #[test]
    fn manual_mode_rebinds_when_the_index_changes() {
        let current = selection(wifi(), "192.168.1.20");
        let mut renumbered = wifi();
        renumbered.index = 99;
        match reconcile(
            &[renumbered, ethernet()],
            None,
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4,
        ) {
            Reconcile::Rebind(next) => assert_eq!(next.interface.index, 99),
            other => panic!("expected a rebind, got {other:?}"),
        }
    }

    #[test]
    fn the_interface_options_mark_the_recommendation() {
        let interfaces = vec![ethernet(), wifi()];
        let options = interface_options(
            &interfaces,
            Some("Wi-Fi"),
            Some("Ethernet"),
            IpPreference::Ipv4,
        );
        assert_eq!(options.len(), 2);
        // The default-route interface comes first in the list, while the
        // recommendation can be a different interface (here a manual pick).
        assert_eq!(options[0].name, "Wi-Fi");
        assert!(options[0].default_route);
        assert!(!options[0].recommended);
        assert_eq!(options[1].name, "Ethernet");
        assert!(options[1].recommended);
        assert!(!options[1].default_route);
        assert_eq!(options[1].kind, "ethernet");
        assert_eq!(options[1].addresses, vec!["10.0.0.5".to_string()]);
    }

    #[test]
    fn the_chooser_lists_down_adapters_after_the_usable_ones() {
        let mut down = interface(
            "Ethernet 2",
            15,
            fluxy_net::interface::InterfaceKind::Ethernet,
            &["169.254.1.1", "192.168.50.5"],
        );
        down.up = false;
        let interfaces = vec![ethernet(), wifi(), down];
        let options = interface_options(&interfaces, Some("Ethernet"), None, IpPreference::Ipv4);
        let names = options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, vec!["Ethernet", "Wi-Fi", "Ethernet 2"]);
        let listed = options
            .iter()
            .find(|option| option.name == "Ethernet 2")
            .expect("down adapter in the chooser");
        assert!(!listed.up);
        assert_eq!(listed.addresses, vec!["192.168.50.5".to_string()]);
        let binding = choose_binding(&AppConfig::default(), &interfaces, Some("Ethernet"), None)
            .expect("the automatic pick");
        assert_eq!(binding.selection.interface.name, "Ethernet");
    }

    #[test]
    fn a_manual_binding_uses_the_chosen_address() {
        let config = AppConfig {
            network: fluxy_app::NetworkPreference::manual("Wi-Fi", "192.168.1.20"),
            ..AppConfig::default()
        };
        let binding = choose_binding(&config, &[wifi(), ethernet()], Some("Ethernet"), None)
            .expect("a manual binding");
        assert_eq!(binding.selection.interface.name, "Wi-Fi");
        assert_eq!(binding.selection.address.to_string(), "192.168.1.20");
        assert_eq!(binding.mode, SelectionMode::Manual);
        assert!(!binding.loopback());
        assert_eq!(binding.interface().as_deref(), Some("Wi-Fi"));
    }

    #[test]
    fn a_stale_manual_choice_falls_back_to_automatic_at_startup() {
        let stale = AppConfig {
            network: fluxy_app::NetworkPreference::manual("Ethernet 2", "10.0.0.9"),
            ..AppConfig::default()
        };
        let startup = choose_startup_binding(&stale, &[wifi(), ethernet()], Some("Ethernet"), None)
            .expect("the automatic pick is usable");
        assert!(startup.fell_back);
        assert_eq!(startup.binding.mode, SelectionMode::Auto);
        assert_eq!(startup.binding.selection.interface.name, "Ethernet");
        assert_eq!(startup.binding.selection.address.to_string(), "10.0.0.5");

        // A manual choice that still exists binds as chosen, without a fallback.
        let valid = AppConfig {
            network: fluxy_app::NetworkPreference::manual("Wi-Fi", "192.168.1.20"),
            ..AppConfig::default()
        };
        let startup =
            choose_startup_binding(&valid, &[wifi(), ethernet()], Some("Ethernet"), None).unwrap();
        assert!(!startup.fell_back);
        assert_eq!(startup.binding.mode, SelectionMode::Manual);
        assert_eq!(
            startup.binding.selection.address.to_string(),
            "192.168.1.20"
        );

        // When the table exists but has no usable candidate either, its error is
        // reported instead (an empty table takes the platform-address path).
        let unusable = interface(
            "Wi-Fi",
            12,
            fluxy_net::interface::InterfaceKind::Wireless,
            &[],
        );
        let error =
            choose_startup_binding(&stale, &[unusable], None, None).expect_err("no address");
        let error: fluxy_core::Error = error.into();
        assert_eq!(error.code_number, 2003);
    }

    #[test]
    fn a_manual_binding_for_a_missing_interface_is_2003() {
        let config = AppConfig {
            network: fluxy_app::NetworkPreference::manual("Ethernet 2", "10.0.0.9"),
            ..AppConfig::default()
        };
        let error =
            choose_binding(&config, &[wifi()], None, None).expect_err("a missing interface");
        let error: fluxy_core::Error = error.into();
        assert_eq!(error.code_number, 2003);
        assert!(error.message.contains("Ethernet 2"));
    }

    #[test]
    fn an_automatic_binding_follows_the_default_route() {
        let config = AppConfig::default();
        let binding = choose_binding(&config, &[wifi(), ethernet()], Some("Wi-Fi"), None)
            .expect("an automatic binding");
        assert_eq!(binding.selection.interface.name, "Wi-Fi");
        assert_eq!(binding.mode, SelectionMode::Auto);
        assert!(!binding.local_addresses.is_empty());
    }

    #[test]
    fn nearby_peer_address_follows_the_family_preference() {
        let peer = NearbyPeer {
            device_id: Uuid::now_v7(),
            name: "peer".into(),
            platform: "test".into(),
            manufacturer: String::new(),
            model: String::new(),
            os_version: String::new(),
            addresses: vec![
                "fe80::1".parse().unwrap(),
                "192.168.1.20".parse().unwrap(),
                "2001:db8::5".parse().unwrap(),
            ],
            port: 4242,
            cert_fingerprint: [7; 32],
            last_seen_ms: 0,
            interface: Some("test".into()),
            source: DiscoverySource::Mdns,
        };
        assert_eq!(
            peer.socket_addr_for(IpPreference::Ipv4),
            Some(SocketAddr::new("192.168.1.20".parse().unwrap(), 4242))
        );
        assert_eq!(
            peer.socket_addr_for(IpPreference::Ipv6),
            Some(SocketAddr::new("2001:db8::5".parse().unwrap(), 4242))
        );
    }

    #[test]
    fn nearby_peer_never_prefers_loopback() {
        let peer = NearbyPeer {
            device_id: Uuid::now_v7(),
            name: "peer".into(),
            platform: "test".into(),
            manufacturer: String::new(),
            model: String::new(),
            os_version: String::new(),
            addresses: vec!["127.0.0.1".parse().unwrap(), "fd00::2".parse().unwrap()],
            port: 4242,
            cert_fingerprint: [8; 32],
            last_seen_ms: 0,
            interface: Some("test".into()),
            source: DiscoverySource::Mdns,
        };
        assert_eq!(
            peer.socket_addr_for(IpPreference::Ipv4),
            Some(SocketAddr::new("fd00::2".parse().unwrap(), 4242))
        );
    }

    #[test]
    fn mdns_is_preferred_over_the_gateway_fallback() {
        assert!(keeps_mdns(
            Some(DiscoverySource::Mdns),
            DiscoverySource::Gateway
        ));
        assert!(!keeps_mdns(
            Some(DiscoverySource::Gateway),
            DiscoverySource::Mdns
        ));
        assert!(!keeps_mdns(
            Some(DiscoverySource::Gateway),
            DiscoverySource::Gateway
        ));
        assert!(!keeps_mdns(None, DiscoverySource::Gateway));
    }
}
