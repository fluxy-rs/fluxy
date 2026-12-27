//! NetworkRuntime startup, discovery loop and selection rebinding loop.

use super::*;

impl NetworkRuntime {
    pub(super) async fn run(self: Arc<Self>, shutdown: watch::Receiver<bool>) {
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
        #[cfg(not(target_os = "android"))]
        let default_gateway = default_gateway();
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
        // Outbound chat/transfer dials use the same chosen adapter as the listener.
        self.chat
            .set_outbound_binding(Some(binding.selection.binding()));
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
        let gateway = {
            // Eligibility is a property of the chosen adapter, not of how it
            // was chosen: manually picking the default-route adapter must keep
            // the gateway probe that its hotspot setup depends on.
            let is_default_interface = default_route
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(&binding.selection.interface.name));
            if is_default_interface {
                default_gateway
            } else {
                None
            }
        };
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
        let fallback_binding = interface.as_ref().map(|_| binding.selection.binding());
        let fallback_config = FallbackConfig {
            bind_port: config.discovery_port,
            interface,
            binding: fallback_binding,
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
}
