//! Pairing challenges: the outbound request, the responder prompt, and the
//! trust entry both sides record once the SAS matches.
//!
//! A challenge is constructed in the accept path and resolved here; keeping the
//! registry in one module is what makes expiry and cancellation reviewable.

use super::*;

#[derive(Debug)]
pub(super) struct PendingPairing {
    challenge_id: String,
    peer_device_id: String,
    peer_name: String,
    peer_platform: String,
    direction: String,
    sas: Option<String>,
    expires_at: Option<Instant>,
    sender: Option<oneshot::Sender<bool>>,
}

impl NetworkRuntime {
    /// Release the busy flag only if no newer challenge owns it. A late
    /// fail/success callback after cancel used to clear the flag for the next
    /// pairing, allowing two pairings at once.
    fn release_pairing_active_if_idle(&self) {
        if self
            .challenges
            .lock()
            .map(|c| c.is_empty())
            .unwrap_or(false)
        {
            self.pairing_active.store(false, Ordering::SeqCst);
        }
    }

    pub fn begin_outbound(
        &self,
        peer: &NearbyPeer,
    ) -> Result<(String, oneshot::Receiver<bool>), IpcError> {
        if self
            .pairing_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(IpcError {
                code: "pairing_busy".into(),
                code_number: 4105,
                message: "another pairing is already in progress".into(),
                retryable: true,
            });
        }
        let challenge_id = Uuid::now_v7().to_string();
        let (sender, receiver) = oneshot::channel();
        let pending = PendingPairing {
            challenge_id: challenge_id.clone(),
            peer_device_id: peer.device_id.to_string(),
            peer_name: peer.name.clone(),
            peer_platform: peer.platform.clone(),
            direction: "initiator".into(),
            sas: None,
            expires_at: None,
            sender: Some(sender),
        };
        let mut challenges = match self.challenges.lock() {
            Ok(challenges) => challenges,
            Err(_) => {
                self.pairing_active.store(false, Ordering::SeqCst);
                return Err(IpcError::internal("pairing registry unavailable"));
            }
        };
        challenges.insert(challenge_id.clone(), pending);
        Ok((challenge_id, receiver))
    }

    pub fn confirm(&self, challenge_id: &str, accepted: bool) -> Result<(), IpcError> {
        let mut challenges = self
            .challenges
            .lock()
            .map_err(|_| IpcError::internal("pairing registry unavailable"))?;
        let Some(pending) = challenges.get_mut(challenge_id) else {
            return Err(IpcError {
                code: "pairing_unknown".into(),
                code_number: 4106,
                message: "pairing challenge is no longer active".into(),
                retryable: true,
            });
        };
        if pending
            .expires_at
            .is_some_and(|expires| Instant::now() >= expires)
        {
            return Err(IpcError {
                code: "pairing_expired".into(),
                code_number: 4107,
                message: "pairing challenge expired".into(),
                retryable: true,
            });
        }
        let Some(sender) = pending.sender.take() else {
            return Err(IpcError {
                code: "pairing_already_answered".into(),
                code_number: 4108,
                message: "pairing challenge was already answered".into(),
                retryable: false,
            });
        };
        let _ = sender.send(accepted);
        Ok(())
    }

    pub fn cancel(&self, challenge_id: &str) -> Result<(), IpcError> {
        let pending = self
            .challenges
            .lock()
            .map_err(|_| IpcError::internal("pairing registry unavailable"))?
            .remove(challenge_id);
        let Some(mut pending) = pending else {
            return Ok(());
        };
        if let Some(sender) = pending.sender.take() {
            let _ = sender.send(false);
        }
        self.release_pairing_active_if_idle();
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Pairing {
            data: PairingEvent::Cancelled {
                challenge_id: pending.challenge_id,
            },
        });
        Ok(())
    }

    pub async fn pair_outbound(
        self: Arc<Self>,
        peer: NearbyPeer,
        challenge_id: String,
        confirmation: oneshot::Receiver<bool>,
    ) -> Result<PeerSession, (String, String)> {
        let preference = self
            .engine
            .lock()
            .map(|engine| engine.config().ip_preference)
            .unwrap_or_default();
        let Some(address) = peer.socket_addr_for(preference) else {
            return Err(("peer_not_found".into(), "peer has no usable address".into()));
        };
        let (identity, tls, trust, _) = self.network_identity()?;
        let local_ip: IpAddr = if address.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        };
        let binding = self.chat.outbound_binding();
        let endpoint = client_endpoint_bound(
            SocketAddr::new(local_ip, 0),
            &tls,
            peer.cert_fingerprint,
            binding.as_ref(),
        )
        .await
        .map_err(|error| ("connect_failed".into(), error.to_string()))?;
        tracing::info!(%address, "dialling a peer for pairing");
        let connection = connect(&endpoint, address).await.map_err(|error| {
            tracing::warn!(%address, %error, "pairing connection failed");
            ("connect_failed".into(), error.to_string())
        })?;
        tracing::info!("pairing connection established");
        let receiver = Arc::new(AsyncMutex::new(Some(confirmation)));
        let runtime = self.clone();
        let challenge_for_confirm = challenge_id.clone();
        let mut trust = trust;
        let result = client_pair_async(&connection, &identity, &tls, &mut trust, move |prompt| {
            let runtime = runtime.clone();
            let challenge = challenge_for_confirm.clone();
            let receiver = receiver.clone();
            async move {
                if !runtime.ready(&challenge, &prompt) {
                    return false;
                }
                let mut guard = receiver.lock().await;
                match guard.take() {
                    Some(receiver) => receiver.await.unwrap_or(false),
                    None => false,
                }
            }
        })
        .await
        .map_err(handshake_failure);
        // Give the peer a moment to consume PairReply or PairRejection before the
        // QUIC close frame. A close immediately after the final stream write can
        // race the peer's read and turn a clean outcome into "connection lost".
        tokio::time::sleep(Duration::from_millis(150)).await;
        connection.close(0u32.into(), b"pair-finished");
        endpoint.wait_idle().await;
        result
    }

    pub(super) fn ready(&self, challenge_id: &str, prompt: &PairingPrompt) -> bool {
        let mut challenges = match self.challenges.lock() {
            Ok(value) => value,
            Err(_) => return false,
        };
        let Some(pending) = challenges.get_mut(challenge_id) else {
            tracing::warn!(%challenge_id, "pairing challenge disappeared before the code was ready");
            return false;
        };
        let expires = Instant::now() + PAIRING_TTL;
        pending.sas = Some(prompt.sas.clone());
        pending.expires_at = Some(expires);
        let expires_at_ms = now_ms() + PAIRING_TTL.as_millis() as i64;
        tracing::info!(%challenge_id, "pairing code is ready; waiting for the user");
        let event = PairingEvent::SasReady {
            challenge_id: challenge_id.to_string(),
            peer_device_id: pending.peer_device_id.clone(),
            peer_name: pending.peer_name.clone(),
            peer_platform: pending.peer_platform.clone(),
            direction: pending.direction.clone(),
            sas: prompt.sas.clone(),
            expires_at_ms,
        };
        drop(challenges);
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Pairing { data: event });
        true
    }

    pub(crate) fn complete_success(
        &self,
        challenge_id: &str,
        session: &PeerSession,
        identity_id: Uuid,
    ) {
        let pending = self
            .challenges
            .lock()
            .ok()
            .and_then(|mut challenges| challenges.remove(challenge_id));
        let Some(pending) = pending else {
            self.release_pairing_active_if_idle();
            return;
        };
        let entry = session.trust_entry();
        let result = self
            .engine
            .lock()
            .map_err(|_| "engine state poisoned".to_string())
            .and_then(|mut engine| {
                if engine.identity().device_id() != identity_id {
                    return Err("identity changed during pairing".to_string());
                }
                engine
                    .insert_trust(entry.clone())
                    .map_err(|error| error.message)
            });
        self.release_pairing_active_if_idle();
        match result {
            Ok(()) => {
                self.hub.bump_snapshot();
                let summary = PeerSummary {
                    trusted: true,
                    online: true,
                    ..PeerSummary::from(&entry)
                };
                self.hub.emit(AppEvent::Trust {
                    data: crate::contract::TrustEvent::Added {
                        peer: summary.clone(),
                    },
                });
                self.hub.emit(AppEvent::Peer {
                    data: PeerEvent::Updated { peer: summary },
                });
                self.hub.emit(AppEvent::Pairing {
                    data: PairingEvent::Succeeded {
                        challenge_id: challenge_id.to_string(),
                        device_id: entry.device_id.to_string(),
                        device_name: entry.name,
                    },
                });
            }
            Err(message) => {
                self.hub.bump_snapshot();
                self.hub.emit(AppEvent::Pairing {
                    data: PairingEvent::Failed {
                        challenge_id: challenge_id.to_string(),
                        device_id: pending.peer_device_id,
                        code: "trust_write_failed".into(),
                        message,
                    },
                });
            }
        }
    }

    pub(crate) fn fail_pairing(&self, challenge_id: &str, failure: &(String, String)) {
        let pending = self
            .challenges
            .lock()
            .ok()
            .and_then(|mut challenges| challenges.remove(challenge_id));
        self.release_pairing_active_if_idle();
        let Some(pending) = pending else {
            return;
        };
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Pairing {
            data: PairingEvent::Failed {
                challenge_id: challenge_id.to_string(),
                device_id: pending.peer_device_id,
                code: failure.0.clone(),
                message: failure.1.clone(),
            },
        });
    }

    pub(super) fn start_incoming_challenge(
        &self,
        prompt: &PairingPrompt,
    ) -> Option<(String, oneshot::Receiver<bool>)> {
        let challenge_id = Uuid::now_v7().to_string();
        let (sender, receiver) = oneshot::channel();
        let pending = PendingPairing {
            challenge_id: challenge_id.clone(),
            peer_device_id: prompt.peer_device_id.to_string(),
            peer_name: prompt.peer_name.clone(),
            peer_platform: prompt.peer_platform.clone(),
            direction: "responder".into(),
            sas: None,
            expires_at: None,
            sender: Some(sender),
        };
        self.challenges
            .lock()
            .ok()?
            .insert(challenge_id.clone(), pending);
        Some((challenge_id, receiver))
    }
}
