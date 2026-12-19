//! The TLS accept loop and the inbound pairing handshake it serves.
//!
//! The accept loop is the only place a peer connection is admitted; keeping it
//! apart from the runtime makes the pairing state machine the next thing to
//! move without dragging the endpoint along.

use super::*;

impl NetworkRuntime {
    pub(super) fn spawn_accept(
        self: &Arc<Self>,
        endpoint: quinn::Endpoint,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            tracing::info!("the accept loop is running");
            loop {
                tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            tracing::info!("the accept loop stopping");
                            break;
                        }
                    }
                    connection = accept(&endpoint) => {
                        match connection {
                            Ok(connection) => {
                                tracing::info!(
                                    remote = %connection.remote_address(),
                                    "the accept loop took a connection"
                                );
                                let runtime = runtime.clone();
                                tauri::async_runtime::spawn(async move {
                                    runtime.handle_incoming(connection).await;
                                });
                            }
                            Err(error) => {
                                tracing::info!(%error, "incoming connection was not accepted");
                                // A closed endpoint never recovers; looping here would
                                // spin forever and every later dial would time out with
                                // no explanation.
                                if error.to_string().contains("endpoint closed") {
                                    tracing::warn!("the accept loop stopped: the endpoint is closed");
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    async fn handle_incoming(self: Arc<Self>, connection: quinn::Connection) {
        tracing::info!("incoming pairing connection accepted");
        if self
            .pairing_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            tracing::warn!("incoming connection rejected: another pairing is active");
            connection.close(0u32.into(), b"pairing-busy");
            return;
        }
        let (identity, tls, trust, identity_id) = match self.network_identity() {
            Ok(value) => value,
            Err((code, message)) => {
                self.pairing_active.store(false, Ordering::SeqCst);
                tracing::warn!(%code, %message, "incoming pairing could not read identity");
                connection.close(0u32.into(), b"engine-unavailable");
                return;
            }
        };
        let mut trust = trust;
        let mut limiter = self.limiter.lock().await;
        let challenge_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let receiver_slot: Arc<AsyncMutex<Option<oneshot::Receiver<bool>>>> =
            Arc::new(AsyncMutex::new(None));
        // Show the code as soon as the handshake derives it, not when the other
        // side acknowledges: both screens then display the same six digits and a
        // person can actually compare them.
        let on_code = {
            let runtime = self.clone();
            let challenge_id = challenge_id.clone();
            let receiver_slot = receiver_slot.clone();
            move |prompt: &PairingPrompt| {
                let Some((id, receiver)) = runtime.start_incoming_challenge(prompt) else {
                    return;
                };
                if !runtime.ready(&id, prompt) {
                    return;
                }
                if let Ok(mut slot) = challenge_id.lock() {
                    *slot = Some(id);
                }
                if let Ok(mut slot) = receiver_slot.try_lock() {
                    *slot = Some(receiver);
                }
            }
        };
        let confirm = {
            let receiver_slot = receiver_slot.clone();
            move |_prompt: PairingPrompt| {
                let receiver_slot = receiver_slot.clone();
                async move {
                    let receiver = receiver_slot.lock().await.take();
                    match receiver {
                        Some(receiver) => receiver.await.unwrap_or(false),
                        None => false,
                    }
                }
            }
        };
        let result = server_pair_async(
            &connection,
            &identity,
            &tls,
            &mut trust,
            &mut limiter,
            on_code,
            confirm,
        )
        .await;
        drop(limiter);

        let challenge = challenge_id.lock().ok().and_then(|slot| slot.clone());
        match result {
            Ok(session) if challenge.is_none() => {
                // A trusted resume continues on this connection as a chat
                // session; there is no pairing transcript to close.
                self.pairing_active.store(false, Ordering::SeqCst);
                self.chat.accept(connection, session);
                return;
            }
            Ok(session) => {
                if let Some(challenge) = challenge {
                    self.complete_success(&challenge, &session, identity_id);
                }
            }
            Err(error) => {
                tracing::warn!(error = %error, "incoming handshake failed");
                if let Some(challenge) = challenge {
                    self.fail_pairing(&challenge, &handshake_failure(error));
                } else {
                    self.pairing_active.store(false, Ordering::SeqCst);
                }
            }
        }
        // PairReply or PairRejection is the last stream write. Wait briefly so
        // the peer can read it before the QUIC close frame races in.
        tokio::time::sleep(Duration::from_millis(150)).await;
        connection.close(0u32.into(), b"pair-finished");
    }

    fn start_incoming_challenge(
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
