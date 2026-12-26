//! NetworkRuntime status, trusted-peer and nearby snapshots.

use super::*;

impl NetworkRuntime {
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
    pub(super) async fn mobile_network_info(
        &self,
    ) -> Option<tauri_plugin_fluxy_mobile::LocalNetworkInfo> {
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
    pub(super) async fn mobile_network_gateway(&self) -> Option<std::net::Ipv4Addr> {
        self.mobile_network_info()
            .await
            .and_then(|info| info.gateway)
            .and_then(|text| text.parse::<std::net::Ipv4Addr>().ok())
    }
}
