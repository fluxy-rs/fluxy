//! ChatRuntime connection lifecycle: accept, run loops, command handling and reconnect marking.

use super::*;

impl ChatRuntime {
    /// Adopt a trusted incoming control connection. The caller has already
    /// completed the signed resume handshake.
    pub fn accept(self: &Arc<Self>, connection: quinn::Connection, peer: PeerSession) {
        // Every early return here closes the connection, and without a log the
        // peer only sees "control stream closed" with no way to tell why.
        tracing::info!(peer = %peer.device_id, "chat: accepting an inbound session");
        if self.check_trusted(peer.device_id).is_err() {
            tracing::warn!(peer = %peer.device_id, "chat: inbound rejected, peer is not trusted");
            connection.close(0u32.into(), b"untrusted");
            return;
        }
        let local_id = match self.identity() {
            Ok(identity) => identity.device_id(),
            Err(_) => {
                tracing::warn!("chat: inbound rejected, identity unavailable");
                connection.close(0u32.into(), b"identity-unavailable");
                return;
            }
        };
        let (sender, receiver) = mpsc::channel(32);
        let generation = self.next_generation.fetch_add(1, Ordering::SeqCst);
        let replaced = {
            let mut sessions = match self.sessions.lock() {
                Ok(sessions) => sessions,
                Err(_) => {
                    connection.close(0u32.into(), b"chat-unavailable");
                    return;
                }
            };
            // Two desktops may open outbound sessions at the same time. The
            // lexicographically smaller device keeps its outbound session; the
            // larger one accepts the inbound connection and replaces its own
            // outbound attempt.
            // Only defer to an outbound session that is actually alive. A dead
            // one - its worker gone after a heartbeat failure - used to win this
            // check forever, so the smaller-id side kept rejecting the inbound
            // connection while holding a session that no longer existed, and the
            // two peers could never meet again.
            let incumbent_alive = sessions
                .get(&peer.device_id)
                .is_some_and(|entry| !entry.sender.is_closed());
            if local_id < peer.device_id && incumbent_alive {
                tracing::info!(
                    peer = %peer.device_id,
                    "chat: inbound deferred, this device keeps its outbound session"
                );
                drop(sessions);
                connection.close(0u32.into(), b"chat-session-active");
                return;
            }
            let replaced = sessions.remove(&peer.device_id);
            sessions.insert(
                peer.device_id,
                SessionEntry {
                    generation,
                    connected: false,
                    sender,
                    peer: ChatPeer {
                        device_id: peer.device_id,
                        name: peer.name.clone(),
                        platform: peer.platform.clone(),
                        // connection.remote_address() is the peer's *ephemeral*
                        // source port, not the port it listens on. Recording it
                        // meant the next outbound dial went to a dead socket:
                        // the session looked live and every message vanished.
                        // Discovery knows the real listening port, so prefer it.
                        addr: self.freshest(&peer.device_id, connection.remote_address()),
                    },
                    control: Mutex::new(None),
                    connection: Mutex::new(None),
                    session_id: Mutex::new(None),
                    capabilities: None,
                },
            );
            replaced
        };
        if let Some(old) = replaced {
            let sender = old.sender;
            tauri::async_runtime::spawn(async move {
                let _ = sender.send(ChatCommand::Close).await;
            });
            self.fail_pending(
                peer.device_id,
                "session_replaced",
                "the chat session was replaced by an inbound connection",
                true,
            );
            self.emit(ChatEvent::Disconnected {
                device_id: peer.device_id.to_string(),
                reason: "session replaced by inbound connection".into(),
                at_ms: now_ms(),
            });
        }
        self.emit(ChatEvent::Connecting {
            device_id: peer.device_id.to_string(),
        });
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            runtime
                .run_accepted(connection, peer, receiver, generation)
                .await;
        });
    }

    pub fn revoke(&self, device_id: Uuid) {
        let entry = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut sessions| sessions.remove(&device_id));
        if let Some(entry) = entry {
            let sender = entry.sender;
            tauri::async_runtime::spawn(async move {
                let _ = sender.send(ChatCommand::Close).await;
            });
        }
        self.fail_pending(
            device_id,
            "trust_removed",
            "trust was removed for this device",
            false,
        );
        self.clipboard.revoke(device_id);
        self.emit(ChatEvent::Disconnected {
            device_id: device_id.to_string(),
            reason: "trust removed".into(),
            at_ms: now_ms(),
        });
    }

    /// Drain every session and return the device ids that were closed. Callers
    /// that keep the transcript need the ids to settle the unacknowledged
    /// messages of exactly the sessions that stopped.
    pub fn stop(&self) -> Vec<Uuid> {
        let entries = self
            .sessions
            .lock()
            .map(|mut sessions| sessions.drain().collect::<Vec<_>>())
            .unwrap_or_default();
        let device_ids = entries.iter().map(|(device_id, _)| *device_id).collect();
        for (_, entry) in entries {
            tauri::async_runtime::spawn(async move {
                let _ = entry.sender.send(ChatCommand::Close).await;
            });
        }
        device_ids
    }

    /// End sessions and clear transient clipboard state while keeping the
    /// memory-only chat transcript. A listener rebind or address-family change
    /// does not invalidate the conversation, so restarts use this instead of
    /// `reset`.
    pub fn reset_connections(&self) {
        // `stop` drains the session map; the workers then see `removed == false`
        // in end_session and never call fail_pending, which would leave an
        // unacknowledged message in `Sending` forever (not retryable). Settle
        // only the sessions this stop drained: a concurrent `chat_send` can
        // add a new session after the drain, and its message must stay live.
        let device_ids = self.stop();
        for device_id in device_ids {
            self.fail_pending(
                device_id,
                "connection_lost",
                "the message was not acknowledged before the session ended",
                true,
            );
        }
        self.clipboard.reset();
        self.hub.bump_snapshot();
    }

    /// Stop every session and discard the memory-only transcript. Used when
    /// the network identity is rotated: old trust no longer authorizes those
    /// peers.
    pub fn reset(&self) {
        self.stop();
        if let Ok(mut messages) = self.messages.lock() {
            messages.clear();
        }
        self.clipboard.reset();
        self.hub.bump_snapshot();
    }

    pub fn known_peer(&self, device_id: Uuid) -> Option<ChatPeer> {
        // Discovery first: a session stores the name and address it was opened
        // with, both of which go stale when the peer renames or restarts. Every
        // consumer of this - the transfer record's device name, the address a
        // dial uses - wants the current values, not the historical ones.
        let discovered = self
            .address_book
            .lock()
            .ok()
            .and_then(|book| book.as_ref().and_then(|resolve| resolve(device_id)));
        if discovered.is_some() {
            return discovered;
        }
        // Nothing in discovery (a share into a cold app, or a peer that stopped
        // advertising): fall back to whatever the session remembers.
        self.sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&device_id).map(|entry| entry.peer.clone()))
    }

    /// Keep a live session pointed at the address the peer currently answers on.
    /// A session outlives the connection it was opened with, and the other side
    /// rebinds its QUIC socket on every restart, so the stored address goes stale
    /// while discovery keeps learning the new one.
    pub fn update_peer_addr(&self, device_id: Uuid, addr: SocketAddr) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        let Some(entry) = sessions.get_mut(&device_id) else {
            return;
        };
        if entry.peer.addr == addr {
            return;
        }
        tracing::info!(%device_id, old = %entry.peer.addr, new = %addr, "peer moved; updating the chat session address");
        entry.peer.addr = addr;
        // The live connection is bound to the old socket; tear it down so the
        // next command dials the address discovery just learned. Without this the
        // session keeps writing to a port nobody owns and the peer never sees it.
        if let Ok(mut slot) = entry.connection.lock()
            && let Some(connection) = slot.take()
        {
            connection.close(0u32.into(), b"peer-moved");
        }
    }

    pub(super) fn ensure_session(
        self: &Arc<Self>,
        peer: ChatPeer,
    ) -> Result<mpsc::Sender<ChatCommand>, IpcError> {
        // Discovery wins over whatever address the caller carried in.
        let peer = ChatPeer {
            addr: self.freshest(&peer.device_id, peer.addr),
            ..peer
        };
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| IpcError::internal("chat session registry unavailable"))?;
        // A session whose worker has exited keeps its entry until end_session
        // runs; reusing that dead sender silently drops every command, and the
        // caller then waits for a connection that will never be opened.
        let dead = sessions
            .get(&peer.device_id)
            .map(|entry| entry.sender.is_closed())
            .unwrap_or(false);
        if dead {
            sessions.remove(&peer.device_id);
        }
        if let Some(entry) = sessions.get(&peer.device_id) {
            return Ok(entry.sender.clone());
        }
        let (sender, receiver) = mpsc::channel(32);
        let generation = self.next_generation.fetch_add(1, Ordering::SeqCst);
        sessions.insert(
            peer.device_id,
            SessionEntry {
                generation,
                connected: false,
                sender: sender.clone(),
                peer: peer.clone(),
                control: Mutex::new(None),
                connection: Mutex::new(None),
                session_id: Mutex::new(None),
                capabilities: None,
            },
        );
        drop(sessions);
        self.emit(ChatEvent::Connecting {
            device_id: peer.device_id.to_string(),
        });
        let runtime = self.clone();
        tauri::async_runtime::spawn(async move {
            runtime.run_outbound(peer, receiver, generation).await;
        });
        Ok(sender)
    }

    async fn run_outbound(
        self: Arc<Self>,
        peer: ChatPeer,
        receiver: mpsc::Receiver<ChatCommand>,
        generation: u64,
    ) {
        let result = async {
            let (identity, tls, mut trust) = self.identity_and_trust()?;
            if !trust.is_trusted(&peer.device_id) {
                return Err("peer is no longer trusted".to_string());
            }
            for attempt in 0..REDIAL_ATTEMPTS {
                // Discovery may have learned a newer address between session
                // creation and this connect; the registry copy is the fresh one.
                let addr = self
                    .sessions
                    .lock()
                    .ok()
                    .and_then(|sessions| sessions.get(&peer.device_id).map(|entry| entry.peer.addr))
                    .unwrap_or(peer.addr);
                // Without this the whole connect path is silent: a refused dial,
                // a failed handshake and a healthy session all look the same from
                // the outside, and the command queue simply never gets read.
                tracing::info!(
                    device_id = %peer.device_id,
                    %addr,
                    attempt,
                    "chat session: dialling"
                );
                let binding = self.outbound_binding();
                let session = connect_trusted_bound(
                    addr,
                    peer.device_id,
                    &identity,
                    &tls,
                    &mut trust,
                    binding.as_ref(),
                )
                .await
                .map_err(|error| {
                    tracing::warn!(
                        device_id = %peer.device_id,
                        %addr,
                        attempt,
                        message = %error,
                        "chat session: connect failed"
                    );
                    error.to_string()
                })?;
                tracing::info!(
                    device_id = %peer.device_id,
                    %addr,
                    attempt,
                    "chat session: connected"
                );
                // The peer can move again while the handshake is in flight. A
                // connection to the port it just left looks healthy and silently
                // swallows everything written to it, so check before trusting it.
                let live = self.sessions.lock().ok().and_then(|sessions| {
                    sessions.get(&peer.device_id).map(|entry| entry.peer.addr)
                });
                if live.is_none_or(|live| live == addr) {
                    return Ok(session);
                }
                tracing::info!(%addr, "the peer moved while dialling; redialling");
                session.connection().close(0u32.into(), b"peer-moved");
                if attempt + 1 == REDIAL_ATTEMPTS {
                    return Err("the peer kept moving while dialling".to_string());
                }
            }
            Err("unreachable".to_string())
        }
        .await;
        match result {
            Ok(session) => {
                self.run_connected(peer.device_id, session, receiver, generation)
                    .await;
            }
            Err(reason) => self.end_session(
                peer.device_id,
                generation,
                &format!("chat connect failed: {reason}"),
            ),
        }
    }

    async fn run_accepted(
        self: Arc<Self>,
        connection: quinn::Connection,
        peer: PeerSession,
        receiver: mpsc::Receiver<ChatCommand>,
        generation: u64,
    ) {
        let identity = match self.identity() {
            Ok(identity) => identity,
            Err(reason) => {
                tracing::warn!(reason = %reason, "chat: inbound identity unavailable");
                connection.close(0u32.into(), b"identity-unavailable");
                self.end_session(peer.device_id, generation, &reason);
                return;
            }
        };
        // Three statements sit between here and the first log inside
        // ControlSession::accept, so an entry/exit pair is enough to tell a
        // blocked accept_bi apart from a hang before it.
        tracing::info!(peer = %peer.device_id, "chat: waiting for the inbound control stream");
        match ControlSession::accept(&connection, &identity, &peer).await {
            Ok(session) => {
                tracing::info!(peer = %peer.device_id, "chat: inbound control stream accepted");
                self.run_connected(peer.device_id, session, receiver, generation)
                    .await;
            }
            Err(error) => {
                tracing::warn!(peer = %peer.device_id, message = %error, "chat: inbound accept failed");
                self.end_session(
                    peer.device_id,
                    generation,
                    &format!("chat accept failed: {error}"),
                );
            }
        }
    }

    async fn run_connected(
        self: Arc<Self>,
        device_id: Uuid,
        mut session: ControlSession,
        receiver: mpsc::Receiver<ChatCommand>,
        generation: u64,
    ) {
        let session_id = session.session_id().to_string();
        // The session carries the name the peer used when it was opened, which
        // is stale after a rename. Prefer what discovery reports now; the
        // session value is only a fallback for a peer that stopped advertising.
        let peer_name = self
            .known_peer(device_id)
            .map(|peer| peer.name)
            .unwrap_or_else(|| session.peer().name.clone());
        // Two peers dialling each other at the same time can end up each holding
        // a different connection; the id says which one this is.
        tracing::info!(
            %device_id,
            connection = session.connection().stable_id(),
            remote = %session.connection().remote_address(),
            "chat session live"
        );
        if !self.mark_connected(device_id, generation, &session_id, &session) {
            session.close().await;
            return;
        }
        let sender = session.sender();
        let clipboard_feature = session
            .peer()
            .capabilities
            .features
            .iter()
            .any(|feature| feature == "clipboard");
        let negotiated_clipboard = session.peer().capabilities.clipboard_max_bytes as usize;
        let clipboard_limit = if negotiated_clipboard == 0 {
            fluxy_net::MAX_CLIPBOARD_BYTES
        } else {
            negotiated_clipboard.min(fluxy_net::MAX_CLIPBOARD_BYTES)
        };
        let command_runtime = self.clone();
        let command_task = tokio::spawn(async move {
            command_runtime
                .run_commands(sender, receiver, clipboard_feature, clipboard_limit)
                .await;
        });

        let mut reason = "control session ended".to_string();
        while let Some(event) = session.next_event().await {
            match event {
                SessionEvent::Message {
                    message_id,
                    text,
                    sequence,
                    copy_hint,
                } => self.record_incoming(device_id, message_id, text, sequence, copy_hint),
                SessionEvent::Ack {
                    message_id,
                    delivered,
                } => self.record_ack(device_id, message_id, delivered),
                SessionEvent::ClipboardOffer {
                    offer_id,
                    size_bytes,
                    digest,
                    preview,
                    sequence: _,
                    ttl_ms,
                    origin_id,
                    hop: _hop,
                } => {
                    let local_id = self.identity().ok().map(|identity| identity.device_id());
                    let echo = origin_id.is_some() && origin_id == local_id;
                    let duplicate = self.clipboard.is_recent_applied(&digest);
                    let policy = self.clipboard_policy(device_id);
                    let events = self
                        .clipboard
                        .receive_offer(device_id, offer_id, size_bytes, digest, preview, ttl_ms);
                    let pending = !events.is_empty();
                    for event in events {
                        self.emit_clipboard(event);
                    }
                    if !pending {
                        continue;
                    }
                    let decision = decide_offer(policy, echo, duplicate);
                    if decision == OfferDecision::Ask {
                        self.notifier.notify_clipboard_offer(&peer_name);
                    }
                    let action = match decision {
                        OfferDecision::Ask => continue,
                        OfferDecision::Auto => self.clipboard.accept(device_id, offer_id),
                        OfferDecision::Reject { code, message } => self
                            .clipboard
                            .reject(device_id, offer_id)
                            .map(|(ack, event)| {
                                let ack = crate::clipboard::ClipboardAckDraft {
                                    code: code.into(),
                                    message: message.into(),
                                    ..ack
                                };
                                (ack, event)
                            }),
                    };
                    let (ack, event) = match action {
                        Ok(value) => value,
                        Err(error) => {
                            reason = format!("clipboard policy action failed: {}", error.message);
                            break;
                        }
                    };
                    self.emit_clipboard(event);
                    if let Err(error) = session
                        .sender()
                        .send_clipboard_ack(
                            ack.offer_id,
                            ack.accepted,
                            ack.applied,
                            ack.code,
                            ack.message,
                        )
                        .await
                    {
                        reason = format!("clipboard policy acknowledgement failed: {error}");
                        break;
                    }
                }
                SessionEvent::ClipboardText {
                    offer_id,
                    text,
                    digest,
                } => {
                    let (events, ack) =
                        self.clipboard.apply_text(device_id, offer_id, text, digest);
                    let applied = ack.applied;
                    for event in events {
                        self.emit_clipboard(event);
                    }
                    if let Err(error) = session
                        .sender()
                        .send_clipboard_ack(
                            ack.offer_id,
                            ack.accepted,
                            ack.applied,
                            ack.code,
                            ack.message,
                        )
                        .await
                    {
                        reason = format!("clipboard acknowledgement failed: {error}");
                        break;
                    }
                    if applied {
                        self.notifier.notify_clipboard_applied(&peer_name);
                    }
                }
                SessionEvent::ClipboardAck {
                    offer_id,
                    accepted,
                    applied,
                    code,
                    message,
                } => {
                    let (events, follow_up) = self
                        .clipboard
                        .receive_ack(device_id, offer_id, accepted, applied, code, message);
                    for event in events {
                        self.emit_clipboard(event);
                    }
                    match follow_up {
                        Some(ClipboardFollowUp::SendText {
                            offer_id,
                            text,
                            digest,
                        }) => {
                            if let Err(error) = session
                                .sender()
                                .send_clipboard_text(offer_id, text, digest)
                                .await
                            {
                                let event = self.clipboard.mark_failed(
                                    offer_id,
                                    session_error_code(&error),
                                    &error.to_string(),
                                );
                                self.emit_clipboard(event);
                                reason = format!("clipboard text send failed: {error}");
                                break;
                            }
                        }
                        Some(ClipboardFollowUp::SendAck(ack)) => {
                            let _ = session
                                .sender()
                                .send_clipboard_ack(
                                    ack.offer_id,
                                    ack.accepted,
                                    ack.applied,
                                    ack.code,
                                    ack.message,
                                )
                                .await;
                        }
                        None => {}
                    }
                }
                event @ (SessionEvent::TransferOffer { .. }
                | SessionEvent::TransferAccept { .. }
                | SessionEvent::TransferReject { .. }
                | SessionEvent::TransferProgress { .. }
                | SessionEvent::TransferComplete { .. }
                | SessionEvent::TransferDuplicate { .. }
                | SessionEvent::TransferError { .. }
                | SessionEvent::TransferPause { .. }
                | SessionEvent::TransferCancel { .. }
                | SessionEvent::TransferResume { .. }) => {
                    if let Some(transfer) = self.transfer()
                        && let Some(session) = self.transfer_session(device_id)
                    {
                        transfer.handle_peer_event(device_id, &peer_name, session, event);
                    }
                }
                SessionEvent::Disconnected { reason: detail } => {
                    reason = detail;
                    break;
                }
                SessionEvent::Reconnected { .. } => {}
            }
        }
        command_task.abort();
        session.close().await;
        self.end_session(device_id, generation, &reason);
    }

    async fn run_commands(
        self: Arc<Self>,
        sender: ControlSender,
        mut receiver: mpsc::Receiver<ChatCommand>,
        clipboard_feature: bool,
        clipboard_limit: usize,
    ) {
        while let Some(command) = receiver.recv().await {
            match command {
                ChatCommand::Close => {
                    let _ = sender.close().await;
                    break;
                }
                ChatCommand::Send { message_id, text } => {
                    match sender.send_text_with_id(message_id, text).await {
                        Ok(_) => {}
                        // The call answers within five seconds, but the write
                        // itself is not cancelled by that deadline: a peer that
                        // was suspended still reads the frame when it wakes.
                        // Declaring failure here told the sender "not
                        // delivered" about a message the other side was about
                        // to display. Leave it sending - the acknowledgement
                        // completes it, and a session that really ends fails it
                        // through `fail_pending`.
                        Err(SessionError::Timeout) => {
                            tracing::info!(%message_id, "chat: the write is still in flight");
                        }
                        Err(error) => {
                            let retryable = error.is_retryable();
                            self.mark_failed(
                                message_id,
                                session_error_code(&error),
                                &error.to_string(),
                                retryable,
                            );
                            // A failed write leaves the control stream in an
                            // unknown state; close it so the event loop reports
                            // a disconnect and pending messages fail
                            // consistently.
                            let _ = sender.close().await;
                            break;
                        }
                    }
                }
                ChatCommand::ClipboardOffer {
                    offer_id,
                    size_bytes,
                    digest,
                    preview,
                    ttl_ms,
                    origin_id,
                    hop,
                } => {
                    if !clipboard_feature {
                        let event = self.clipboard.mark_failed(
                            offer_id,
                            "unsupported_feature",
                            "the peer does not support clipboard sharing",
                        );
                        self.emit_clipboard(event);
                        continue;
                    }
                    if size_bytes > clipboard_limit as u64 {
                        // The early check only knew the default before the
                        // handshake; recheck against the negotiated budget before
                        // sending an offer the actor would reject anyway.
                        let event = self.clipboard.mark_failed(
                            offer_id,
                            "clipboard_too_large",
                            &format!(
                                "clipboard text exceeds the negotiated limit of {clipboard_limit} bytes"
                            ),
                        );
                        self.emit_clipboard(event);
                        continue;
                    }
                    let offer = ClipboardShareOffer {
                        offer_id,
                        size_bytes,
                        digest,
                        preview,
                        ttl_ms,
                        origin_id,
                        hop,
                    };
                    // The command loop had no logging at all: a command that was
                    // never queued and one that was queued but whose send failed
                    // looked identical from the outside.
                    tracing::info!(%offer_id, bytes = size_bytes, "clipboard: sending an offer");
                    if let Err(error) = sender.send_clipboard_offer(offer).await {
                        tracing::warn!(%offer_id, message = %error, "clipboard: offer send failed");
                        let event = self.clipboard.mark_failed(
                            offer_id,
                            session_error_code(&error),
                            &error.to_string(),
                        );
                        self.emit_clipboard(event);
                        let _ = sender.close().await;
                        break;
                    }
                    tracing::info!(%offer_id, "clipboard: offer sent");
                }
                ChatCommand::ClipboardAck {
                    offer_id,
                    accepted,
                    applied,
                    code,
                    message,
                } => {
                    if let Err(error) = sender
                        .send_clipboard_ack(offer_id, accepted, applied, code, message)
                        .await
                    {
                        let event = self.clipboard.mark_failed(
                            offer_id,
                            session_error_code(&error),
                            &error.to_string(),
                        );
                        self.emit_clipboard(event);
                        let _ = sender.close().await;
                        break;
                    }
                }
            }
        }
    }

    fn mark_connected(
        &self,
        device_id: Uuid,
        generation: u64,
        session_id: &str,
        session: &ControlSession,
    ) -> bool {
        let connected = self
            .sessions
            .lock()
            .map(|mut sessions| {
                let Some(entry) = sessions.get_mut(&device_id) else {
                    return false;
                };
                if entry.generation != generation {
                    return false;
                }
                entry.connected = true;
                entry.capabilities = Some(session.peer().capabilities.clone());
                if let Ok(mut slot) = entry.control.lock() {
                    *slot = Some(session.sender());
                }
                if let Ok(mut slot) = entry.connection.lock() {
                    *slot = Some(session.connection());
                }
                if let Ok(mut slot) = entry.session_id.lock() {
                    *slot = Some(session.session_id());
                }
                true
            })
            .unwrap_or(false);
        if connected {
            self.emit(ChatEvent::Connected {
                device_id: device_id.to_string(),
                session_id: session_id.to_string(),
                connected_at_ms: now_ms(),
            });
        }
        connected
    }
}
