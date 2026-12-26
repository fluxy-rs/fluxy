//! AppState pairing, trust, clipboard policy, auto-accept and identity rotation flows.

use super::*;

impl AppState {
    /// Devices discovery has seen, with the trusted flag so the UI can offer a
    /// pair button only where it makes sense.
    pub fn nearby_peers(&self) -> Vec<NearbyPeerView> {
        let trusted: Vec<String> = self
            .engine
            .lock()
            .map(|engine| {
                engine
                    .trusted_devices()
                    .iter()
                    .map(|entry| entry.device_id.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let preference = self
            .engine
            .lock()
            .map(|engine| engine.config().ip_preference)
            .unwrap_or_default();
        self.network
            .nearby_snapshot()
            .into_iter()
            .map(|peer| {
                let device_id = peer.device_id.to_string();
                let address = peer
                    .socket_addr_for(preference)
                    .map(|address| address.ip().to_string());
                NearbyPeerView {
                    trusted: trusted.contains(&device_id),
                    device_id,
                    name: peer.name,
                    platform: peer.platform,
                    manufacturer: peer.manufacturer,
                    model: peer.model,
                    os_version: peer.os_version,
                    // The same family preference as the listener and the dial
                    // address; link-local addresses are not dialable without a
                    // scope id.
                    address,
                    port: peer.port,
                }
            })
            .collect()
    }

    pub fn pair_start(&self, device_id: &str) -> Result<PairingChallengeView, IpcError> {
        let peer = self.network.nearby_peer(device_id)?;
        let expected_identity = self.lock_engine()?.identity().device_id();
        let (challenge_id, confirmation) = self.network.begin_outbound(&peer)?;
        let view = PairingChallengeView {
            challenge_id: challenge_id.clone(),
            peer_device_id: peer.device_id.to_string(),
            peer_name: peer.name.clone(),
            direction: "initiator".into(),
        };
        let state = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = state
                .network
                .clone()
                .pair_outbound(peer, challenge_id.clone(), confirmation)
                .await;
            match result {
                Ok(session) => {
                    state
                        .network
                        .complete_success(&challenge_id, &session, expected_identity);
                }
                Err(error) => state.network.fail_pairing(&challenge_id, &error),
            }
        });
        Ok(view)
    }

    /// Pair with an address the user typed instead of a discovered peer. This is
    /// the path a NATed emulator or a multicast-filtered network needs.
    pub fn pair_manual(
        &self,
        address: String,
        fingerprint: String,
    ) -> Result<PairingChallengeView, IpcError> {
        // The address arrives as "host:port" (that is what the UI shows and
        // what a pairing code carries), but parse_address() only accepts a
        // bare IP. Splitting the port off first is what makes both forms -
        // "host:port" and a bare "host" that then fails for want of a port -
        // follow one path instead of contradicting each other.
        let (host, port_text) = match address.rsplit_once(':') {
            Some((host, port)) => {
                // Bracketed IPv6: [::1]:8080.
                let host = host.trim_start_matches('[').trim_end_matches(']');
                (host.to_string(), Some(port.to_string()))
            }
            None => (address.clone(), None),
        };
        let (ip, scope) = fluxy_net::interface::parse_address(&host).map_err(|error| IpcError {
            code: "network_unavailable".into(),
            code_number: 2003,
            message: format!("the address is not usable: {error}"),
            retryable: true,
        })?;
        if fluxy_net::interface::AddressInfo::new(ip).link_local {
            return Err(IpcError {
                code: "network_unavailable".into(),
                code_number: 2003,
                message: "link-local addresses are not used for LAN transfers".into(),
                retryable: true,
            });
        }
        let Some(port) = port_text.and_then(|port| port.parse::<u16>().ok()) else {
            return Err(IpcError {
                code: "network_unavailable".into(),
                code_number: 2003,
                message: "the address needs a port".into(),
                retryable: true,
            });
        };
        let _ = scope;
        let address = std::net::SocketAddr::new(ip, port);
        let trimmed = fingerprint.trim();
        if trimmed.len() != 64 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(IpcError {
                code: "protocol".into(),
                code_number: 1001,
                message: "the fingerprint must be 64 hex characters".into(),
                retryable: true,
            });
        }
        let mut cert_fingerprint = [0u8; 32];
        for (index, byte) in cert_fingerprint.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&trimmed[index * 2..index * 2 + 2], 16)
                .map_err(|_| IpcError::internal("invalid fingerprint"))?;
        }
        let fingerprint = cert_fingerprint;
        let peer = crate::network::NearbyPeer::manual(address, fingerprint);
        let expected_identity = self.lock_engine()?.identity().device_id();
        let (challenge_id, confirmation) = self.network.begin_outbound(&peer)?;
        let view = PairingChallengeView {
            challenge_id: challenge_id.clone(),
            peer_device_id: peer.device_id.to_string(),
            peer_name: peer.name.clone(),
            direction: "initiator".into(),
        };
        let state = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = state
                .network
                .clone()
                .pair_outbound(peer, challenge_id.clone(), confirmation)
                .await;
            match result {
                Ok(session) => {
                    state
                        .network
                        .complete_success(&challenge_id, &session, expected_identity)
                }
                Err(error) => state.network.fail_pairing(&challenge_id, &error),
            }
        });
        Ok(view)
    }

    pub fn pair_confirm(&self, challenge_id: &str, accepted: bool) -> Result<(), IpcError> {
        self.network.confirm(challenge_id, accepted)
    }

    pub fn pair_cancel(&self, challenge_id: &str) -> Result<(), IpcError> {
        self.network.cancel(challenge_id)
    }

    pub fn trust_remove(&self, device_id: &str) -> Result<bool, IpcError> {
        let id = Uuid::parse_str(device_id).map_err(|_| IpcError::internal("invalid device id"))?;
        let removed = self.lock_engine()?.remove_trust(&id)?;
        if removed {
            self.chat.revoke(id);
            // A transfer record outlives the pairing otherwise: the checkpoint
            // is reloaded at start-up and the shell then counts a transfer that
            // has no device row and no conversation to open it from.
            let forgotten = self.transfer.forget_device(id);
            if forgotten > 0 {
                tracing::info!(
                    count = forgotten,
                    "forgot transfers for an untrusted device"
                );
            }
            self.hub.bump_snapshot();
            self.hub.emit(AppEvent::Trust {
                data: TrustEvent::Removed {
                    device_id: id.to_string(),
                },
            });
        }
        Ok(removed)
    }

    pub fn clipboard_set_policy(
        &self,
        device_id: &str,
        policy: ClipboardReceivePolicy,
    ) -> Result<(), IpcError> {
        let id = Uuid::parse_str(device_id).map_err(|_| IpcError::internal("invalid device id"))?;
        let entry = {
            let mut engine = self.lock_engine()?;
            let previous = engine.set_clipboard_policy(&id, policy.into())?;
            if previous.is_none() {
                return Err(IpcError {
                    code: "not_trusted".into(),
                    code_number: 4202,
                    message: "device is not trusted".into(),
                    retryable: false,
                });
            }
            engine
                .trusted_devices()
                .into_iter()
                .find(|entry| entry.device_id == id)
                .ok_or_else(|| IpcError::internal("trust entry disappeared"))?
        };
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Trust {
            data: TrustEvent::Updated {
                peer: PeerSummary::from(&entry),
            },
        });
        Ok(())
    }

    /// Set or clear the per-device automatic acceptance of incoming files.
    ///
    /// `Inherit` is stored rather than resolved here, so a later change to the
    /// global switch reaches every device that never overrode it.
    pub fn device_set_auto_accept(
        &self,
        device_id: &str,
        policy: DeviceAutoAccept,
    ) -> Result<(), IpcError> {
        let id = Uuid::parse_str(device_id).map_err(|_| IpcError::internal("invalid device id"))?;
        let entry = {
            let mut engine = self.lock_engine()?;
            let previous = engine.set_auto_accept_policy(&id, policy.into())?;
            if previous.is_none() {
                return Err(IpcError {
                    code: "not_trusted".into(),
                    code_number: 4202,
                    message: "device is not trusted".into(),
                    retryable: false,
                });
            }
            engine
                .trusted_devices()
                .into_iter()
                .find(|entry| entry.device_id == id)
                .ok_or_else(|| IpcError::internal("trust entry disappeared"))?
        };
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Trust {
            data: TrustEvent::Updated {
                peer: PeerSummary::from(&entry),
            },
        });
        Ok(())
    }

    pub fn rotate_identity(&self) -> Result<EngineStatusView, IpcError> {
        if self.network.pairing_in_progress() {
            return Err(IpcError {
                code: "pairing_busy".into(),
                code_number: 4105,
                message: "finish or cancel the current pairing before rotating identity".into(),
                retryable: true,
            });
        }
        // Rotating replaces the identity and restarts every connection. Pause
        // first so in-flight transfers keep their checkpoints instead of failing
        // inside the network shutdown.
        self.transfer.pause_active();
        let (status, removed) = {
            let mut engine = self.lock_engine()?;
            let removed: Vec<String> = engine
                .trusted_devices()
                .iter()
                .map(|entry| entry.device_id.to_string())
                .collect();
            engine.rotate_identity()?;
            (EngineStatusView::from(engine.status()), removed)
        };

        self.hub.bump_snapshot();
        for device_id in removed {
            if let Ok(id) = Uuid::parse_str(&device_id) {
                // Old-device transfer records and their checkpoints were
                // restored on the next start just like after trust_remove;
                // the new identity has no conversation to reach them from.
                let forgotten = self.transfer.forget_device(id);
                if forgotten > 0 {
                    tracing::info!(
                        count = forgotten,
                        "forgot transfers for a rotated-away device"
                    );
                }
            }
            self.hub.emit(AppEvent::Trust {
                data: TrustEvent::Removed { device_id },
            });
        }
        self.network.restart();
        Ok(status)
    }
}
