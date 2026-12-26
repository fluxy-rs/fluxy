//! NetworkRuntime construction, lifecycle controls and pairing gate.

use super::*;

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

    pub(super) fn run_rebind_hook(&self) {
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
            let rebind_count = state.rebind_count;
            let last_rebind_ms = state.last_rebind_ms;
            let mut next = NetworkState::starting(state.dev_loopback, state.discovery_port);
            next.selection_mode = chosen.as_str().into();
            // Diagnostics must survive the restart a rebind itself triggers;
            // otherwise they always read "never rebound".
            next.rebind_count = rebind_count;
            next.last_rebind_ms = last_rebind_ms;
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
    pub(super) fn spawn_start_retry(self: &Arc<Self>, mut shutdown: watch::Receiver<bool>) {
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
}
