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
                let offer_id = offer.offer_id;
                let (detect, _) = self.clipboard_sensitivity_policy();
                let events = self.receive_incoming_offer(device_id, offer, detect);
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
                let (ack, event) = self.clipboard.accept(device_id, offer_id)?;
                self.emit_clipboard(event);
                Ok(Some(ack))
            }
        }
    }

    /// Decide what the local display should keep for an incoming offer.
    ///
    /// The local detection switch is the user's choice for this device:
    /// - off: no local classification or masking. Show the sender's raw
    ///   preview when it is available; a sender that redacted its payload
    ///   still has no raw text, so keep the masked preview and its redaction
    ///   notice without a sensitivity label.
    /// - on: trust a sender's sensitive metadata, but classify the preview
    ///   locally when the sender reports Normal or is old. That keeps this
    ///   device's preview masked even if the peer turned detection off.
    fn receive_incoming_offer(
        &self,
        device_id: Uuid,
        offer: IncomingClipboardOffer,
        detect: bool,
    ) -> Vec<ClipboardEvent> {
        if !detect {
            let (preview, content_redacted) = if offer.content_redacted {
                (offer.preview, true)
            } else if !offer.raw_preview.is_empty() {
                (offer.raw_preview, false)
            } else {
                (offer.preview, false)
            };
            return self.clipboard.receive_offer_with_meta(
                device_id,
                IncomingOffer {
                    offer_id: offer.offer_id,
                    size_bytes: offer.size_bytes,
                    digest: offer.digest,
                    preview,
                    ttl_ms: offer.ttl_ms,
                    meta: IncomingOfferMeta {
                        sensitivity: SensitivityLevel::Normal,
                        sensitivity_kinds: Vec::new(),
                        raw_preview: None,
                        content_redacted,
                    },
                },
            );
        }
        let rules = self.clipboard_custom_rules();
        let high_entropy = self.clipboard_high_entropy_detection();
        if offer.sensitivity == SensitivityLevel::Unspecified {
            if offer.content_redacted {
                // Unknown or absent sensitivity must not clear the sender's
                // redaction flag: the receiver still gets only masked text and
                // must not be offered a raw preview.
                return self.clipboard.receive_offer_with_meta(
                    device_id,
                    IncomingOffer {
                        offer_id: offer.offer_id,
                        size_bytes: offer.size_bytes,
                        digest: offer.digest,
                        preview: offer.preview,
                        ttl_ms: offer.ttl_ms,
                        meta: IncomingOfferMeta {
                            sensitivity: SensitivityLevel::Normal,
                            sensitivity_kinds: offer.sensitivity_kinds,
                            raw_preview: None,
                            content_redacted: true,
                        },
                    },
                );
            }
            // Older sender: no metadata. Classify its raw preview locally and
            // mask the display preview; keep the raw preview for explicit
            // reveal when it differs.
            let (masked, meta) =
                IncomingOfferMeta::classify_legacy_preview(&offer.preview, &rules, high_entropy);
            return self.clipboard.receive_offer_with_meta(
                device_id,
                IncomingOffer {
                    offer_id: offer.offer_id,
                    size_bytes: offer.size_bytes,
                    digest: offer.digest,
                    preview: masked,
                    ttl_ms: offer.ttl_ms,
                    meta,
                },
            );
        }
        if offer.sensitivity == SensitivityLevel::Normal && !offer.content_redacted {
            // A normal sender may still have detection off. Classify the
            // received preview locally so this device's masking still applies.
            let (masked, meta) =
                IncomingOfferMeta::classify_legacy_preview(&offer.preview, &rules, high_entropy);
            return self.clipboard.receive_offer_with_meta(
                device_id,
                IncomingOffer {
                    offer_id: offer.offer_id,
                    size_bytes: offer.size_bytes,
                    digest: offer.digest,
                    preview: masked,
                    ttl_ms: offer.ttl_ms,
                    meta,
                },
            );
        }
        let raw_preview = if offer.content_redacted || offer.raw_preview.is_empty() {
            None
        } else {
            Some(offer.raw_preview)
        };
        self.clipboard.receive_offer_with_meta(
            device_id,
            IncomingOffer {
                offer_id: offer.offer_id,
                size_bytes: offer.size_bytes,
                digest: offer.digest,
                preview: offer.preview,
                ttl_ms: offer.ttl_ms,
                meta: IncomingOfferMeta {
                    sensitivity: offer.sensitivity,
                    sensitivity_kinds: offer.sensitivity_kinds,
                    raw_preview,
                    content_redacted: offer.content_redacted,
                },
            },
        )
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
        let content = self.clipboard.read_local_content()?;
        self.share_clipboard_content(peer, content).await
    }

    /// Apply a manual sensitivity mark to the value currently on the clipboard.
    pub fn mark_clipboard_current(&self, mark: ClipboardManualMark) -> Result<(), IpcError> {
        self.clipboard.mark_current_clipboard(mark)
    }

    /// Apply a manual override to one retained share and announce the updated
    /// view so other views and in-flight snapshot refreshes see it too.
    pub fn mark_clipboard_share(
        &self,
        offer_id: &str,
        mark: ClipboardManualMark,
    ) -> Result<ClipboardShareView, IpcError> {
        let share = self.clipboard.mark_share_by_id(offer_id, mark)?;
        self.emit_clipboard(ClipboardEvent::Updated {
            share: share.clone(),
        });
        Ok(share)
    }

    /// Where a retained share's sensitivity came from, for report metadata.
    pub fn clipboard_provenance(&self, offer_id: &str) -> ShareProvenance {
        Uuid::parse_str(offer_id)
            .map(|id| self.clipboard.share_provenance(id))
            .unwrap_or_default()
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
    ) -> Option<ClipboardCandidate> {
        // Evaluate both checks every tick so a self-written slot is cleared as
        // soon as the clipboard content moves on, even while a recent digest
        // would short-circuit a combined expression.
        let ignored = |digest: &[u8; 32]| {
            let recent = self.clipboard.is_recent_applied(digest);
            let self_written = self.clipboard.is_self_written_current(digest);
            recent || self_written
        };
        if let Some((digest, text, source_mark)) = cache.reusable(token) {
            return watcher
                .poll_known(digest, text, now, &ignored)
                .map(|text| ClipboardCandidate { text, source_mark });
        }
        let content = self.clipboard.read_local_content().ok()?;
        let source_mark = content.source_mark;
        let text = content.text;
        // Without a platform counter the text is read every tick anyway;
        // comparing it to the last read skips the hash, not the read.
        if token.is_none()
            && let Some(digest) = cache.digest_if_unchanged(&text)
        {
            return watcher
                .poll_known(digest, &text, now, &ignored)
                .map(|text| ClipboardCandidate { text, source_mark });
        }
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        if text.len() <= fluxy_net::MAX_CLIPBOARD_BYTES {
            cache.record(token, digest, &text, source_mark);
        } else if token.is_some() {
            // Too large to send, but the token still says "unchanged": keep
            // it so the next tick skips the read, with an empty body the
            // watcher rejects without hashing.
            cache.record(token, digest, "", source_mark);
        }
        watcher
            .poll_known(digest, &text, now, &ignored)
            .map(|text| ClipboardCandidate { text, source_mark })
    }

    /// Record what is already on the clipboard when the watcher is switched on,
    /// so enabling does not send content the user copied before deciding.
    pub fn prime_clipboard_watch(&self, watcher: &mut ClipboardWatcher) {
        if let Ok(text) = self.clipboard.read_local_text() {
            watcher.prime(&text);
        }
    }

    /// Offer an explicit text value with no platform marker. Kept for callers
    /// that already hold text without the clipboard read beside it.
    pub async fn share_clipboard_text(
        self: &Arc<Self>,
        peer: ChatPeer,
        text: String,
    ) -> Result<ClipboardShareView, IpcError> {
        self.share_clipboard_content(
            peer,
            ClipboardContent {
                text,
                source_mark: ClipboardSourceMark::None,
            },
        )
        .await
    }

    /// Offer a value plus the source marker captured when it was read. The
    /// automatic watcher uses this so the value and marker it validated are
    /// the ones offered.
    pub async fn share_clipboard_content(
        self: &Arc<Self>,
        peer: ChatPeer,
        content: ClipboardContent,
    ) -> Result<ClipboardShareView, IpcError> {
        let ClipboardContent { text, source_mark } = content;
        self.check_trusted(peer.device_id)?;
        let origin_id = self
            .identity()
            .map_err(|error| IpcError::internal(format!("identity unavailable: {error}")))?
            .device_id();
        let clipboard_limit = self.clipboard_limit_for(peer.device_id);
        let (detect, redact) = self.clipboard_sensitivity_policy();
        let rules = self.clipboard_custom_rules();
        let high_entropy = self.clipboard_high_entropy_detection();
        let draft = self.clipboard.begin_outgoing_with_context(
            peer.device_id,
            text,
            clipboard_limit,
            OutgoingPolicy {
                detect,
                redact,
                high_entropy,
                source_mark,
                rules: &rules,
            },
        )?;
        self.emit_clipboard(ClipboardEvent::Offered {
            offer_id: draft.offer_id.to_string(),
            device_id: peer.device_id.to_string(),
            preview: draft.preview.clone(),
            raw_preview: draft.view.raw_preview.clone(),
            sensitivity: draft.view.sensitivity,
            sensitivity_kinds: draft.view.sensitivity_kinds.clone(),
            content_redacted: draft.view.content_redacted,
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
                raw_preview: draft.raw_preview.unwrap_or_default(),
                sensitivity: draft.sensitivity,
                sensitivity_kinds: draft.sensitivity_kinds,
                content_redacted: draft.content_redacted,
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
        // A local mark can land between the Offered event and this command
        // response. Return the retained share so the response cannot roll the
        // newer preview back to the draft's original fields.
        Ok(self.clipboard.share(draft.offer_id).unwrap_or(draft.view))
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
