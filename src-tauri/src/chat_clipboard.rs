//! ChatRuntime clipboard flows: limit, sharing, watcher and policy decisions.

use super::*;

impl ChatRuntime {
    /// Act on a clipboard offer that arrived on a session.
    ///
    /// Returns the acknowledgement to send, or `None` when none is needed:
    /// the offer was ignored, is waiting for the user, or was surfaced by an
    /// auto-accept. A decline that the user never sees must not keep or show
    /// the preview, because for short text the preview is the whole body.
    pub(super) fn handle_clipboard_offer(
        &self,
        peer_name: &str,
        device_id: Uuid,
        offer: IncomingClipboardOffer,
    ) -> Result<Option<ClipboardAckDraft>, IpcError> {
        let local_id = self.identity().ok().map(|identity| identity.device_id());
        let echo = offer.origin_id.is_some() && offer.origin_id == local_id;
        let duplicate = self.clipboard.is_recent_applied(&offer.digest);
        let policy = self.clipboard_policy(device_id);
        match decide_offer(policy, echo, duplicate) {
            OfferDecision::Reject { code, message } => {
                Ok(self
                    .clipboard
                    .decline_offer(offer.offer_id, offer.size_bytes, code, message))
            }
            decision @ (OfferDecision::Ask | OfferDecision::Auto) => {
                let events = self.clipboard.receive_offer(
                    device_id,
                    offer.offer_id,
                    offer.size_bytes,
                    offer.digest,
                    offer.preview,
                    offer.ttl_ms,
                );
                if events.is_empty() {
                    return Ok(None);
                }
                for event in events {
                    self.emit_clipboard(event);
                }
                if decision == OfferDecision::Ask {
                    self.notifier.notify_clipboard_offer(peer_name);
                    return Ok(None);
                }
                let (ack, event) = self.clipboard.accept(device_id, offer.offer_id)?;
                self.emit_clipboard(event);
                Ok(Some(ack))
            }
        }
    }

    /// The clipboard payload budget this peer negotiated in the handshake.
    /// Falls back to the protocol default before the first session exists.
    fn clipboard_limit_for(&self, device_id: Uuid) -> usize {
        self.sessions
            .lock()
            .ok()
            .and_then(|sessions| {
                sessions
                    .get(&device_id)
                    .and_then(|entry| entry.capabilities.as_ref())
                    .map(|caps| caps.clipboard_max_bytes as usize)
            })
            .filter(|limit| *limit > 0)
            .unwrap_or(fluxy_net::MAX_CLIPBOARD_BYTES)
    }

    pub fn clipboard_snapshot(&self) -> ClipboardSnapshot {
        self.clipboard.snapshot()
    }

    pub async fn share_clipboard(
        self: &Arc<Self>,
        peer: ChatPeer,
    ) -> Result<ClipboardShareView, IpcError> {
        let text = self.clipboard.read_local_text()?;
        self.share_clipboard_text(peer, text).await
    }

    /// One tick of the automatic clipboard watcher. Returns the text to send
    /// when a fresh, stable, locally-authored value is on the clipboard.
    ///
    /// Content that arrived from a peer is filtered by the applied-digest ring,
    /// so it is never offered back. Together with the origin/hop fields on the
    /// wire that is what makes a loop between two watching devices impossible.
    pub fn clipboard_watch_tick(
        &self,
        watcher: &mut ClipboardWatcher,
        cache: &mut ClipboardWatchCache,
        token: Option<u64>,
        now: Instant,
    ) -> Option<String> {
        let recent = |digest: &[u8; 32]| self.clipboard.is_recent_applied(digest);
        if let Some((digest, text)) = cache.reusable(token) {
            return watcher.poll_known(digest, text, now, &recent);
        }
        let text = self.clipboard.read_local_text().ok()?;
        // Without a platform counter the text is read every tick anyway;
        // comparing it to the last read skips the hash, not the read.
        if token.is_none()
            && let Some(digest) = cache.digest_if_unchanged(&text)
        {
            return watcher.poll_known(digest, &text, now, &recent);
        }
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        if text.len() <= fluxy_net::MAX_CLIPBOARD_BYTES {
            cache.record(token, digest, &text);
        } else if token.is_some() {
            // Too large to send, but the token still says "unchanged": keep
            // it so the next tick skips the read, with an empty body the
            // watcher rejects without hashing.
            cache.record(token, digest, "");
        }
        watcher.poll_known(digest, &text, now, &recent)
    }

    /// Record what is already on the clipboard when the watcher is switched on,
    /// so enabling does not send content the user copied before deciding.
    pub fn prime_clipboard_watch(&self, watcher: &mut ClipboardWatcher) {
        if let Ok(text) = self.clipboard.read_local_text() {
            watcher.prime(&text);
        }
    }

    /// Offer an explicit text value to one peer. The automatic watcher uses
    /// this so the value it validated is the value that is offered.
    pub async fn share_clipboard_text(
        self: &Arc<Self>,
        peer: ChatPeer,
        text: String,
    ) -> Result<ClipboardShareView, IpcError> {
        self.check_trusted(peer.device_id)?;
        let origin_id = self
            .identity()
            .map_err(|error| IpcError::internal(format!("identity unavailable: {error}")))?
            .device_id();
        let clipboard_limit = self.clipboard_limit_for(peer.device_id);
        let draft =
            self.clipboard
                .begin_outgoing_with_limit(peer.device_id, text, clipboard_limit)?;
        self.emit_clipboard(ClipboardEvent::Offered {
            offer_id: draft.offer_id.to_string(),
            device_id: peer.device_id.to_string(),
            preview: draft.preview.clone(),
            size_bytes: draft.size_bytes,
            expires_at_ms: draft.view.expires_at_ms,
        });
        let sender = match self.ensure_session(peer.clone()) {
            Ok(sender) => sender,
            Err(error) => {
                let event = self
                    .clipboard
                    .mark_failed(draft.offer_id, &error.code, &error.message);
                self.emit_clipboard(event);
                return Err(error);
            }
        };
        if sender
            .send(ChatCommand::ClipboardOffer {
                offer_id: draft.offer_id,
                size_bytes: draft.size_bytes,
                digest: draft.digest,
                preview: draft.preview,
                ttl_ms: draft.ttl_ms,
                origin_id,
                hop: 0,
            })
            .await
            .is_err()
        {
            let event = self.clipboard.mark_failed(
                draft.offer_id,
                "session_closed",
                "the chat session closed before the clipboard offer was queued",
            );
            self.emit_clipboard(event);
            return Err(IpcError {
                code: "session_closed".into(),
                code_number: 4206,
                message: "the chat session closed before the clipboard offer was queued".into(),
                retryable: true,
            });
        }
        Ok(draft.view)
    }

    pub async fn accept_clipboard(
        self: &Arc<Self>,
        peer: ChatPeer,
        offer_id: Uuid,
    ) -> Result<ClipboardShareView, IpcError> {
        self.check_trusted(peer.device_id)?;
        let (ack, event) = self.clipboard.accept(peer.device_id, offer_id)?;
        self.emit_clipboard(event);
        let sender = match self.ensure_session(peer.clone()) {
            Ok(sender) => sender,
            Err(error) => {
                let event = self
                    .clipboard
                    .mark_failed(offer_id, &error.code, &error.message);
                self.emit_clipboard(event);
                return Err(error);
            }
        };
        if sender
            .send(ChatCommand::ClipboardAck {
                offer_id: ack.offer_id,
                accepted: ack.accepted,
                applied: ack.applied,
                code: ack.code,
                message: ack.message,
            })
            .await
            .is_err()
        {
            let event = self.clipboard.mark_failed(
                offer_id,
                "session_closed",
                "the chat session closed before the clipboard decision was queued",
            );
            self.emit_clipboard(event);
            return Err(IpcError {
                code: "session_closed".into(),
                code_number: 4206,
                message: "the chat session closed before the clipboard decision was queued".into(),
                retryable: true,
            });
        }
        self.clipboard
            .share(offer_id)
            .ok_or_else(|| IpcError::internal("clipboard offer disappeared after it was accepted"))
    }

    pub async fn reject_clipboard(
        self: &Arc<Self>,
        peer: ChatPeer,
        offer_id: Uuid,
    ) -> Result<ClipboardShareView, IpcError> {
        self.check_trusted(peer.device_id)?;
        let (ack, event) = self.clipboard.reject(peer.device_id, offer_id)?;
        self.emit_clipboard(event);
        let sender = self.ensure_session(peer.clone())?;
        let _ = sender
            .send(ChatCommand::ClipboardAck {
                offer_id: ack.offer_id,
                accepted: ack.accepted,
                applied: ack.applied,
                code: ack.code,
                message: ack.message,
            })
            .await;
        self.clipboard
            .share(offer_id)
            .ok_or_else(|| IpcError::internal("clipboard offer disappeared after it was rejected"))
    }
}
