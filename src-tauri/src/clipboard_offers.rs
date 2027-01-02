//! Clipboard offer creation, receipt, acceptance and rejection flows.

use super::clipboard_manual::manual_sensitive_report;
use super::*;

fn outgoing_too_large(max_bytes: usize) -> IpcError {
    IpcError {
        code: "clipboard_too_large".into(),
        code_number: 4303,
        message: format!("clipboard text exceeds the {max_bytes} byte limit"),
        retryable: false,
    }
}

fn outgoing_duplicate() -> IpcError {
    IpcError {
        code: "clipboard_duplicate".into(),
        code_number: 4305,
        message: "this clipboard content was already received recently".into(),
        retryable: false,
    }
}

/// Validate the outgoing text before any classification or state changes.
fn validate_outgoing_text(text: &str, max_bytes: usize) -> Result<(), IpcError> {
    if text.is_empty() {
        return Err(IpcError {
            code: "clipboard_empty".into(),
            code_number: 4302,
            message: "the system clipboard does not contain text".into(),
            retryable: false,
        });
    }
    if text.len() > max_bytes {
        return Err(outgoing_too_large(max_bytes));
    }
    Ok(())
}

/// Classifier choice for an outgoing value: manual override first, then the
/// content/custom rules, with a platform source marker filling remaining gaps.
fn outgoing_report(
    text: &str,
    detect: bool,
    source_mark: ClipboardSourceMark,
    manual_mark: Option<ClipboardManualMark>,
    rules: &[CustomRule],
    high_entropy: bool,
) -> SensitivityReport {
    if !detect {
        return SensitivityReport::default();
    }
    match manual_mark {
        Some(ClipboardManualMark::NotSensitive) => SensitivityReport::default(),
        Some(ClipboardManualMark::Sensitive) => manual_sensitive_report(text),
        None if source_mark.is_marked() => classify_with_options(text, rules, true, high_entropy),
        None => classify_with_options(text, rules, false, high_entropy),
    }
}

fn outgoing_raw_preview(
    text: &str,
    masked_preview: &str,
    sensitive: bool,
    content_redacted: bool,
) -> Option<String> {
    if !sensitive || content_redacted {
        return None;
    }
    let raw = preview(text);
    (raw != masked_preview).then_some(raw)
}

impl ClipboardState {
    /// Legacy test helper with the default policy and no custom rules.
    /// Production shares use [`Self::begin_outgoing_with_context`] so the
    /// user's rules reach classification.
    pub fn begin_outgoing(
        &self,
        device_id: Uuid,
        text: String,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        self.begin_outgoing_with_policy(
            device_id,
            text,
            fluxy_net::MAX_CLIPBOARD_BYTES,
            true,
            false,
        )
    }

    /// Like `begin_outgoing`, but with the payload budget the peer negotiated.
    /// Uses the default policy: detect sensitive content, do not redact the
    /// payload, and no custom rules. The chat path calls
    /// [`Self::begin_outgoing_with_context`] with the user's current settings.
    pub fn begin_outgoing_with_limit(
        &self,
        device_id: Uuid,
        text: String,
        max_bytes: usize,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        self.begin_outgoing_with_policy(device_id, text, max_bytes, true, false)
    }

    /// Build an outgoing offer.
    ///
    /// With `detect` on, the text is classified locally. Sensitive spans are
    /// masked in the display preview; the raw preview is kept only when the
    /// payload is not redacted and the masked preview differs, so the receiver
    /// can reveal it. With `redact` on (and detection on), the payload itself
    /// is the masked text: the raw text never enters pending state or the wire.
    /// With detection off, both flags are ignored and the offer is the plain
    /// pre-feature shape.
    ///
    /// Legacy/test helper: custom rules are empty here. Production callers
    /// must use [`Self::begin_outgoing_with_context`].
    pub fn begin_outgoing_with_policy(
        &self,
        device_id: Uuid,
        text: String,
        max_bytes: usize,
        detect: bool,
        redact: bool,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        self.begin_outgoing_with_context(
            device_id,
            text,
            max_bytes,
            OutgoingPolicy {
                detect,
                redact,
                high_entropy: false,
                source_mark: ClipboardSourceMark::None,
                rules: &[],
            },
        )
    }

    /// Like `begin_outgoing_with_policy`, but with the platform source marker
    /// captured when the clipboard was read. A manual mark saved for this exact
    /// text overrides both the marker and the content rules.
    ///
    /// Legacy/test helper: custom rules are empty here. Production callers
    /// must use [`Self::begin_outgoing_with_context`].
    pub fn begin_outgoing_with_source_mark(
        &self,
        device_id: Uuid,
        text: String,
        max_bytes: usize,
        detect: bool,
        redact: bool,
        source_mark: ClipboardSourceMark,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        self.begin_outgoing_with_context(
            device_id,
            text,
            max_bytes,
            OutgoingPolicy {
                detect,
                redact,
                high_entropy: false,
                source_mark,
                rules: &[],
            },
        )
    }

    /// Like `begin_outgoing_with_source_mark`, with the user's custom rules
    /// applied after the built-in rules (and before source-marker gaps).
    pub fn begin_outgoing_with_context(
        &self,
        device_id: Uuid,
        text: String,
        max_bytes: usize,
        policy: OutgoingPolicy<'_>,
    ) -> Result<ClipboardOfferDraft, IpcError> {
        let OutgoingPolicy {
            detect,
            redact,
            high_entropy,
            source_mark,
            rules,
        } = policy;
        let max_bytes = max_bytes.clamp(1, fluxy_net::MAX_CLIPBOARD_BYTES);
        validate_outgoing_text(&text, max_bytes)?;
        let manual_mark = if detect {
            self.manual_mark_for_text(&text)
        } else {
            None
        };
        let report = outgoing_report(&text, detect, source_mark, manual_mark, rules, high_entropy);
        let sensitive = detect && report.is_sensitive();
        let masked = if sensitive {
            apply_masks(&text, &report)
        } else {
            text.clone()
        };
        let content_redacted = sensitive && redact;
        let masked_preview = preview(&masked);
        let raw_preview = outgoing_raw_preview(&text, &masked_preview, sensitive, content_redacted);
        let preview = masked_preview;
        let payload = if content_redacted { masked } else { text };
        if payload.len() > max_bytes {
            // Masks can be longer than the text they replace. Reject the
            // expanded payload before creating pending state or a share that
            // the command worker would only reject later.
            return Err(outgoing_too_large(max_bytes));
        }
        let digest = *blake3::hash(payload.as_bytes()).as_bytes();
        if self.is_recent_applied(&digest) {
            return Err(outgoing_duplicate());
        }
        let now = now_ms();
        let expires_at_ms = now + OFFER_TTL_MS;
        let offer_id = Uuid::now_v7();
        let size_bytes = payload.len() as u64;
        let sensitivity: ClipboardSensitivity = report.level.into();
        let sensitivity_kinds: Vec<ClipboardSensitivityKind> =
            report.kinds.iter().map(|kind| (*kind).into()).collect();
        let view = ClipboardShareView {
            offer_id: offer_id.to_string(),
            device_id: device_id.to_string(),
            direction: ClipboardDirection::Sent,
            state: ClipboardShareState::Offered,
            preview: preview.clone(),
            raw_preview: raw_preview.clone(),
            sensitivity,
            sensitivity_kinds: sensitivity_kinds.clone(),
            content_redacted,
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
                    text: payload,
                },
            );
        self.push_share(view.clone());
        self.record_share_provenance(
            offer_id,
            ShareProvenance {
                source_mark,
                manual_mark,
            },
        );
        self.trim_pending();
        Ok(ClipboardOfferDraft {
            offer_id,
            size_bytes,
            digest,
            preview,
            raw_preview,
            sensitivity: report.level,
            sensitivity_kinds: report.kinds,
            content_redacted,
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
    ///
    /// This legacy-shaped entry point takes a raw or already-masked preview
    /// without metadata: it classifies the preview locally (the old-sender
    /// fallback) and then delegates to [`Self::receive_offer_with_meta`]. It is
    /// kept for tests and carries no custom rules; production receive paths
    /// classify with the current rules before calling
    /// [`Self::receive_offer_with_meta`].
    pub fn receive_offer(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
        size_bytes: u64,
        digest: [u8; 32],
        preview: String,
        ttl_ms: u64,
    ) -> Vec<ClipboardEvent> {
        let (masked, meta) = IncomingOfferMeta::classify_legacy_preview(&preview, &[], false);
        self.receive_offer_with_meta(
            device_id,
            IncomingOffer {
                offer_id,
                size_bytes,
                digest,
                preview: masked,
                ttl_ms,
                meta,
            },
        )
    }

    /// Receive an offer whose display preview and sensitivity metadata were
    /// decided by the sender (or by the old-sender fallback).
    ///
    /// `preview` is always the default display-safe string. `meta.raw_preview`
    /// is stored only when the content was not redacted and differs from the
    /// display preview, for explicit reveal.
    pub fn receive_offer_with_meta(
        &self,
        device_id: Uuid,
        offer: IncomingOffer,
    ) -> Vec<ClipboardEvent> {
        let IncomingOffer {
            offer_id,
            size_bytes,
            digest,
            preview,
            ttl_ms,
            meta,
        } = offer;
        if self.shares_contains(offer_id) {
            return Vec::new();
        }
        if size_bytes > fluxy_net::MAX_CLIPBOARD_BYTES as u64 {
            return Vec::new();
        }
        let ttl_ms = (ttl_ms as i64).clamp(MIN_OFFER_TTL_MS, MAX_OFFER_TTL_MS);
        let now = now_ms();
        let expires_at_ms = now + ttl_ms;
        let preview = clamp_preview(&preview);
        let raw_preview = if meta.content_redacted {
            None
        } else {
            meta.raw_preview
                .map(|raw| clamp_preview(&raw))
                .filter(|raw| raw != &preview)
        };
        let mut sensitivity_kinds: Vec<SensitivityKind> = Vec::new();
        for kind in meta.sensitivity_kinds {
            if kind != SensitivityKind::Unspecified && !sensitivity_kinds.contains(&kind) {
                sensitivity_kinds.push(kind);
            }
            if sensitivity_kinds.len() >= 32 {
                break;
            }
        }
        let sensitivity = if meta.sensitivity == SensitivityLevel::Unspecified {
            SensitivityLevel::Normal
        } else {
            meta.sensitivity
        };
        let sensitivity: ClipboardSensitivity = sensitivity.into();
        let sensitivity_kinds: Vec<ClipboardSensitivityKind> = sensitivity_kinds
            .iter()
            .map(|kind| (*kind).into())
            .collect();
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
            raw_preview: raw_preview.clone(),
            sensitivity,
            sensitivity_kinds: sensitivity_kinds.clone(),
            content_redacted: meta.content_redacted,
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
            raw_preview,
            sensitivity,
            sensitivity_kinds,
            content_redacted: meta.content_redacted,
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
