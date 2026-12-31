//! Clipboard offer creation, receipt, acceptance and rejection flows.

use super::*;

impl ClipboardState {
    pub fn begin_outgoing(
        &self,
        device_id: Uuid,
        text: String,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        self.begin_outgoing_with_limit(device_id, text, fluxy_net::MAX_CLIPBOARD_BYTES)
    }

    /// Like `begin_outgoing`, but with the payload budget the peer negotiated.
    pub fn begin_outgoing_with_limit(
        &self,
        device_id: Uuid,
        text: String,
        max_bytes: usize,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        let max_bytes = max_bytes.clamp(1, fluxy_net::MAX_CLIPBOARD_BYTES);
        if text.is_empty() {
            return Err(IpcError {
                code: "clipboard_empty".into(),
                code_number: 4302,
                message: "the system clipboard does not contain text".into(),
                retryable: false,
            });
        }
        if text.len() > max_bytes {
            return Err(IpcError {
                code: "clipboard_too_large".into(),
                code_number: 4303,
                message: format!("clipboard text exceeds the {max_bytes} byte limit"),
                retryable: false,
            });
        }
        let digest = *blake3::hash(text.as_bytes()).as_bytes();
        if self.is_recent_applied(&digest) {
            return Err(IpcError {
                code: "clipboard_duplicate".into(),
                code_number: 4305,
                message: "this clipboard content was already received recently".into(),
                retryable: false,
            });
        }
        let now = now_ms();
        let expires_at_ms = now + OFFER_TTL_MS;
        let offer_id = Uuid::now_v7();
        let preview = preview(&text);
        let size_bytes = text.len() as u64;
        let view = ClipboardShareView {
            offer_id: offer_id.to_string(),
            device_id: device_id.to_string(),
            direction: ClipboardDirection::Sent,
            state: ClipboardShareState::Offered,
            preview: preview.clone(),
            size_bytes,
            created_at_ms: now,
            expires_at_ms,
            error_code: None,
            error_message: None,
        };
        self.outgoing
            .lock()
            .map_err(|_| IpcError::internal("clipboard state unavailable"))?
            .insert(
                offer_id,
                PendingOutgoing {
                    device_id,
                    digest,
                    text,
                },
            );
        self.push_share(view.clone());
        self.trim_pending();
        Ok(ClipboardOfferDraft {
            offer_id,
            size_bytes,
            digest,
            preview,
            ttl_ms: OFFER_TTL_MS as u64,
            view,
        })
    }

    /// Receive an offer that will be shown to the user or auto-accepted.
    ///
    /// Offers the receiver has already decided to reject must go through
    /// [`Self::decline_offer`] instead: this retains the preview for the
    /// offer card and the share history, and for short text the preview is
    /// the whole body.
    pub fn receive_offer(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
        size_bytes: u64,
        digest: [u8; 32],
        preview: String,
        ttl_ms: u64,
    ) -> Vec<ClipboardEvent> {
        if self.shares_contains(offer_id) {
            return Vec::new();
        }
        if size_bytes > fluxy_net::MAX_CLIPBOARD_BYTES as u64 {
            return Vec::new();
        }
        let ttl_ms = (ttl_ms as i64).clamp(MIN_OFFER_TTL_MS, MAX_OFFER_TTL_MS);
        let now = now_ms();
        let expires_at_ms = now + ttl_ms;
        let preview = preview.chars().take(MAX_PREVIEW_CHARS).collect::<String>();
        if self
            .incoming
            .lock()
            .map(|incoming| incoming.len() >= MAX_PENDING_OFFERS)
            .unwrap_or(false)
        {
            return Vec::new();
        }
        self.incoming
            .lock()
            .expect("clipboard incoming state")
            .insert(
                offer_id,
                PendingIncoming {
                    device_id,
                    digest,
                    size_bytes,
                    expires_at_ms,
                    accepted: false,
                },
            );
        self.push_share(ClipboardShareView {
            offer_id: offer_id.to_string(),
            device_id: device_id.to_string(),
            direction: ClipboardDirection::Received,
            state: ClipboardShareState::Offered,
            preview: preview.clone(),
            size_bytes,
            created_at_ms: now,
            expires_at_ms,
            error_code: None,
            error_message: None,
        });
        vec![ClipboardEvent::OfferReceived {
            offer_id: offer_id.to_string(),
            device_id: device_id.to_string(),
            text_preview: preview,
            size_bytes,
            expires_at_ms,
        }]
    }

    /// Decline an offer without keeping it, its preview, or a share entry.
    ///
    /// The connection decides rejections the user never sees - the per-device
    /// policy, an echo, or already-applied content - before the offer can be
    /// received. For text of 160 characters or fewer the preview is the whole
    /// body, so retaining it here would expose content the user never agreed
    /// to see. Returns `None` for an offer that would have been ignored
    /// anyway, so the caller sends no acknowledgement.
    pub fn decline_offer(
        &self,
        offer_id: Uuid,
        size_bytes: u64,
        code: &str,
        message: &str,
    ) -> Option<ClipboardAckDraft> {
        if size_bytes > fluxy_net::MAX_CLIPBOARD_BYTES as u64 || self.shares_contains(offer_id) {
            return None;
        }
        Some(ClipboardAckDraft {
            offer_id,
            accepted: false,
            applied: false,
            code: code.into(),
            message: message.into(),
        })
    }

    pub fn accept(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
    ) -> Result<(ClipboardAckDraft, ClipboardEvent), IpcError> {
        self.expire_stale();
        let mut incoming = self
            .incoming
            .lock()
            .map_err(|_| IpcError::internal("clipboard state unavailable"))?;
        let Some(pending) = incoming.get_mut(&offer_id) else {
            return Err(offer_expired());
        };
        if pending.device_id != device_id {
            return Err(IpcError::internal(
                "clipboard offer belongs to another device",
            ));
        }
        if pending.expires_at_ms <= now_ms() {
            return Err(offer_expired());
        }
        pending.accepted = true;
        drop(incoming);
        self.update_share(offer_id, |share| {
            share.state = ClipboardShareState::Accepted;
        });
        Ok((
            ClipboardAckDraft {
                offer_id,
                accepted: true,
                applied: false,
                code: String::new(),
                message: String::new(),
            },
            ClipboardEvent::Accepted {
                offer_id: offer_id.to_string(),
                device_id: device_id.to_string(),
            },
        ))
    }

    pub fn reject(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
    ) -> Result<(ClipboardAckDraft, ClipboardEvent), IpcError> {
        let removed = self
            .incoming
            .lock()
            .map_err(|_| IpcError::internal("clipboard state unavailable"))?
            .remove(&offer_id);
        let Some(pending) = removed else {
            return Err(offer_expired());
        };
        if pending.device_id != device_id {
            return Err(IpcError::internal(
                "clipboard offer belongs to another device",
            ));
        }
        self.update_share(offer_id, |share| {
            share.state = ClipboardShareState::Rejected;
        });
        Ok((
            ClipboardAckDraft {
                offer_id,
                accepted: false,
                applied: false,
                code: "rejected".into(),
                message: "the receiver rejected the clipboard offer".into(),
            },
            ClipboardEvent::Rejected {
                offer_id: offer_id.to_string(),
                device_id: device_id.to_string(),
            },
        ))
    }
}
