//! The three discovery transports and the merge they feed.
//!
//! mDNS is preferred, the UDP gateway is a fallback and the Android plugin is
//! the only source when the platform hides the interface table. Keeping the
//! merge in one place is what makes a repeated announcement a no-op.

use super::*;

/// Merge an announcement's addresses with the previous record for the same peer.
///
/// Only the gateway probe reports a partial set (its UDP source address), so it
/// keeps the previous addresses. mDNS and Android's Nsd report the peer's
/// current addresses; keeping an old family there would let a peer that switched
/// families be dialled at an address it no longer has.
fn merged_addresses(
    mut addresses: Vec<IpAddr>,
    previous: &[IpAddr],
    source: DiscoverySource,
) -> Vec<IpAddr> {
    if source == DiscoverySource::Gateway {
        addresses.extend(previous.iter().copied());
    }
    addresses.sort();
    addresses.dedup();
    addresses
}

impl NetworkRuntime {
    pub(super) fn spawn_discovery(
        self: &Arc<Self>,
        mut discovery: MdnsDiscovery,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                    event = discovery.next_event() => {
                        match event {
                            Some(DiscoveryEvent::Found(record)) => {
                                tracing::info!(
                                    peer = %record.name,
                                    platform = %record.platform,
                                    addresses = ?record.addresses,
                                    "mDNS discovered a peer"
                                );
                                let _ = runtime.upsert_nearby(*record, DiscoverySource::Mdns);
                            }
                            Some(DiscoveryEvent::Lost(device_id)) => {
                                runtime.remove_nearby_from(device_id, DiscoverySource::Mdns)
                            }
                            None => break,
                        }
                    }
                }
            }
        });
    }

    /// Poll the platform resolver and feed the same nearby table mDNS feeds.
    #[cfg(target_os = "android")]
    pub(super) fn spawn_platform_discovery(
        self: &Arc<Self>,
        port: u16,
        shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            let Some(handle) = runtime.mobile.get().cloned() else {
                return;
            };
            let Some((device_id, name, fingerprint)) = runtime.identity_for_discovery() else {
                return;
            };
            // The local network permission is answered after this task starts, so
            // a refusal is retried instead of being final; the plugin asks for it
            // again on every attempt.
            let mut logged = false;
            loop {
                match handle
                    .discovery_start(port, device_id.clone(), name.clone(), fingerprint.clone())
                    .await
                {
                    Ok(true) => {
                        tracing::info!("NsdManager discovery started");
                        break;
                    }
                    Ok(false) => {
                        if !logged {
                            tracing::info!(
                                "waiting for the local network permission before discovery starts"
                            );
                            logged = true;
                        }
                    }
                    Err(error) => {
                        if !logged {
                            tracing::warn!(%error, "NsdManager discovery failed to start");
                            logged = true;
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
            let mut shutdown = shutdown;
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(2));
            loop {
                tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        match handle.discovery_peers().await {
                            Ok(peers) => {
                                for peer in peers {
                                    // NsdManager also resolves this device's own
                                    // service, and offering to pair with yourself
                                    // is not a feature.
                                    if peer.device_id == device_id {
                                        continue;
                                    }
                                    if let Some(record) = peer_record(&peer) {
                                        runtime.upsert_nearby(record, DiscoverySource::Nsd);
                                    }
                                }
                            }
                            Err(error) => tracing::warn!(%error, "could not read discovered peers"),
                        }
                    }
                }
            }
            let _ = handle.discovery_stop().await;
        });
    }

    /// Identity fields NsdManager needs for its TXT records.
    #[cfg(target_os = "android")]
    fn identity_for_discovery(&self) -> Option<(String, String, String)> {
        let guard = self.engine.lock().ok()?;
        Some((
            guard.identity().device_id().to_string(),
            guard.config().device_name.clone(),
            guard
                .tls()
                .fingerprint
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
        ))
    }

    pub(super) fn spawn_fallback(
        self: &Arc<Self>,
        mut discovery: FallbackDiscovery,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                    event = discovery.next_event() => {
                        match event {
                            Some(FallbackEvent::Found(record)) => {
                                let name = record.name.clone();
                                let platform = record.platform.clone();
                                // Every probe round hears the same peer again. Log
                                // only actual changes: 98.5% of the release log was
                                // this one line repeated every ~5 seconds.
                                if runtime.upsert_nearby(*record, DiscoverySource::Gateway) {
                                    tracing::info!(
                                        peer = %name,
                                        platform = %platform,
                                        "UDP fallback discovered a peer"
                                    );
                                }
                            }
                            Some(FallbackEvent::Lost(device_id)) => {
                                runtime.remove_nearby_from(device_id, DiscoverySource::Gateway)
                            }
                            None => break,
                        }
                    }
                }
            }
        });
    }

    /// Returns whether a Peer event was emitted (the discovery log can then be
    /// emitted only for news instead of once per probe round).
    fn upsert_nearby(&self, record: PeerRecord, source: DiscoverySource) -> bool {
        let now = now_ms();
        let preference = self
            .engine
            .lock()
            .map(|engine| engine.config().ip_preference)
            .unwrap_or_default();
        let peer = NearbyPeer {
            device_id: record.device_id,
            name: record.name,
            platform: record.platform,
            manufacturer: record.manufacturer,
            model: record.model,
            os_version: record.os_version,
            addresses: record.addresses,
            port: record.port,
            cert_fingerprint: record.cert_fingerprint,
            last_seen_ms: now,
            interface: record.interface,
            source,
        };
        let mut existed = false;
        let mut summary = None;
        if let Ok(mut peers) = self.nearby.lock() {
            if keeps_mdns(peers.get(&peer.device_id).map(|peer| peer.source), source) {
                // mDNS owns the address, but a cached record may predate the
                // hardware fields and nothing refreshes them. The gateway packet
                // is the only other source, so absorb what it knows instead of
                // discarding the whole update - which is what left a phone
                // showing nothing but "windows" for a Windows 11 laptop.
                if let Some(existing) = peers.get_mut(&peer.device_id)
                    && existing.manufacturer.is_empty()
                    && !peer.manufacturer.is_empty()
                {
                    existing.manufacturer.clone_from(&peer.manufacturer);
                    existing.model.clone_from(&peer.model);
                    existing.os_version.clone_from(&peer.os_version);
                    summary = Some(existing.summary());
                    existed = true;
                }
            } else {
                let mut peer = peer;
                let previous = peers.get(&peer.device_id).cloned();
                if let Some(previous) = &previous {
                    // A resolver caches what a previous instance of the peer
                    // advertised; the UDP probe hears the current port every two
                    // seconds, so its value wins when the two disagree.
                    if previous.source == DiscoverySource::Gateway
                        && source != DiscoverySource::Gateway
                    {
                        peer.port = previous.port;
                    }
                    peer.addresses = merged_addresses(peer.addresses, &previous.addresses, source);
                    // A resolver can hold an advertisement from before the
                    // hardware fields existed, and an empty value must never
                    // erase one that is already known.
                    if peer.manufacturer.is_empty() {
                        peer.manufacturer.clone_from(&previous.manufacturer);
                        peer.model.clone_from(&previous.model);
                        peer.os_version.clone_from(&previous.os_version);
                    }
                }
                // Discovery is the only thing that knows where the peer lives
                // right now, and a chat session may still hold the address from
                // before the peer restarted and rebound its socket. Pick the
                // same family preference the listener uses.
                if let Some(addr) = peer.socket_addr_for(preference) {
                    self.chat.update_peer_addr(peer.device_id, addr);
                }
                // An announcement that changes nothing the device list can show
                // is not news. Emitting it cost a Peer::Updated event and, in
                // the page, a whole state snapshot - once every probe interval
                // for as long as the app ran.
                let changed = previous
                    .as_ref()
                    .is_none_or(|previous| !previous.same_appearance(&peer));
                summary = Some(peer.summary());
                existed = previous.is_some();
                peers.insert(peer.device_id, peer);
                if !changed {
                    return false;
                }
            }
        }
        // In the keeps_mdns branch only a hardware-field backfill produces a
        // summary (mDNS stays the address owner). It used to return above and
        // never emit that update, which is why the phone kept saying "windows".
        let Some(summary) = summary else {
            return false;
        };
        self.hub.emit(AppEvent::Peer {
            data: if existed {
                PeerEvent::Updated { peer: summary }
            } else {
                PeerEvent::Discovered { peer: summary }
            },
        });
        true
    }

    fn remove_nearby_from(&self, device_id: Uuid, source: DiscoverySource) {
        let removed = self
            .nearby
            .lock()
            .map(|mut peers| {
                if peers.get(&device_id).map(|peer| peer.source) != Some(source) {
                    return false;
                }
                peers.remove(&device_id).is_some()
            })
            .unwrap_or(false);
        if removed {
            self.hub.emit(AppEvent::Peer {
                data: PeerEvent::Lost {
                    device_id: device_id.to_string(),
                },
            });
        }
    }

    pub(super) fn clear_nearby(&self) {
        let removed = self
            .nearby
            .lock()
            .map(|mut peers| std::mem::take(&mut *peers))
            .unwrap_or_default();
        for device_id in removed.keys() {
            self.hub.emit(AppEvent::Peer {
                data: PeerEvent::Lost {
                    device_id: device_id.to_string(),
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_gateway_probe_unions_old_addresses() {
        let old: Vec<IpAddr> = vec!["192.168.1.20".parse().unwrap()];
        let new: Vec<IpAddr> = vec!["2001:db8::20".parse().unwrap()];
        assert_eq!(
            merged_addresses(new.clone(), &old, DiscoverySource::Mdns),
            new
        );
        assert_eq!(
            merged_addresses(new.clone(), &old, DiscoverySource::Nsd),
            new
        );
        assert_eq!(
            merged_addresses(new.clone(), &old, DiscoverySource::Gateway),
            vec![
                "192.168.1.20".parse::<IpAddr>().unwrap(),
                "2001:db8::20".parse::<IpAddr>().unwrap(),
            ]
        );
    }
}
