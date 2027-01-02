//! ChatRuntime message bookkeeping, failure/state helpers and identity/emit accessors.

use super::*;

impl ChatRuntime {
    pub(super) fn peer_display_name(&self, device_id: Uuid) -> String {
        self.sessions
            .lock()
            .ok()
            .and_then(|sessions| {
                sessions
                    .get(&device_id)
                    .map(|entry| entry.peer.name.clone())
            })
            .unwrap_or_default()
    }

    pub(super) fn record_incoming(
        &self,
        device_id: Uuid,
        message_id: Uuid,
        text: String,
        sequence: u64,
        copy_hint: bool,
    ) {
        let id = message_id.to_string();
        let message = ChatMessageView {
            message_id: id.clone(),
            device_id: device_id.to_string(),
            direction: ChatDirection::Received,
            text: text.clone(),
            state: ChatMessageState::Received,
            created_at_ms: now_ms(),
            sequence,
            copy_hint,
            error_code: None,
            error_message: None,
            retryable: false,
        };
        let fresh = self
            .messages
            .lock()
            .map(|mut messages| {
                if messages.iter().any(|existing| existing.message_id == id) {
                    return false;
                }
                messages.push_back(message);
                while messages.len() > MAX_MESSAGES {
                    messages.pop_front();
                }
                true
            })
            .unwrap_or(false);
        if fresh {
            // A text message exists so the receiver can paste it. Copy it before
            // anything else looks at the message; a failure is logged but never
            // turns a delivered message into an error.
            match self.clipboard.write_local_nowait(&text) {
                Ok(()) => {
                    tracing::info!(bytes = text.len(), "received text queued for the clipboard")
                }
                Err(error) => tracing::warn!(
                    code = %error.code,
                    message = %error.message,
                    "the received text could not be copied to the clipboard"
                ),
            }
            self.notifier
                .notify_chat(&device_id.to_string(), &self.peer_display_name(device_id));
            self.emit(ChatEvent::Received {
                message_id: id,
                device_id: device_id.to_string(),
                text,
                copy_hint,
                received_at_ms: now_ms(),
            });
        }
    }

    pub(super) fn record_ack(&self, device_id: Uuid, message_id: Uuid, delivered: bool) {
        if delivered {
            let changed = self
                .messages
                .lock()
                .map(|mut messages| {
                    if let Some(message) = messages
                        .iter_mut()
                        .find(|message| message.message_id == message_id.to_string())
                        && matches!(message.state, ChatMessageState::Sending)
                    {
                        message.state = ChatMessageState::Delivered;
                        message.error_code = None;
                        message.error_message = None;
                        message.retryable = false;
                        return true;
                    }
                    false
                })
                .unwrap_or(false);
            if changed {
                self.emit(ChatEvent::Delivered {
                    message_id: message_id.to_string(),
                    device_id: device_id.to_string(),
                    delivered_at_ms: now_ms(),
                });
            }
        } else {
            self.mark_failed(
                message_id,
                "not_delivered",
                "the peer did not accept the message",
                true,
            );
        }
    }

    pub(super) fn mark_failed(
        &self,
        message_id: Uuid,
        code: &str,
        message: &str,
        retryable: bool,
    ) -> bool {
        let changed = self.update_state(
            message_id,
            ChatMessageState::Failed,
            Some(code.into()),
            Some(message.into()),
            retryable,
        );
        if changed {
            self.emit(ChatEvent::Failed {
                message_id: message_id.to_string(),
                device_id: self
                    .message(message_id)
                    .map(|message| message.device_id)
                    .unwrap_or_default(),
                code: code.into(),
                message: message.into(),
                retryable,
            });
        }
        changed
    }

    pub(super) fn fail_pending(&self, device_id: Uuid, code: &str, message: &str, retryable: bool) {
        let failed = self
            .messages
            .lock()
            .map(|mut messages| {
                let mut failed = Vec::new();
                for item in messages.iter_mut() {
                    if item.device_id == device_id.to_string()
                        && matches!(item.state, ChatMessageState::Sending)
                    {
                        item.state = ChatMessageState::Failed;
                        item.error_code = Some(code.into());
                        item.error_message = Some(message.into());
                        item.retryable = retryable;
                        failed.push(item.message_id.clone());
                    }
                }
                failed
            })
            .unwrap_or_default();
        for message_id in failed {
            self.emit(ChatEvent::Failed {
                message_id,
                device_id: device_id.to_string(),
                code: code.into(),
                message: message.into(),
                retryable,
            });
        }
    }

    pub(super) fn update_state(
        &self,
        message_id: Uuid,
        state: ChatMessageState,
        code: Option<String>,
        message: Option<String>,
        retryable: bool,
    ) -> bool {
        self.messages
            .lock()
            .map(|mut messages| {
                let Some(item) = messages
                    .iter_mut()
                    .find(|item| item.message_id == message_id.to_string())
                else {
                    return false;
                };
                item.state = state;
                item.error_code = code;
                item.error_message = message;
                item.retryable = retryable;
                true
            })
            .unwrap_or(false)
    }

    pub(super) fn push_message(&self, message: ChatMessageView) {
        if let Ok(mut messages) = self.messages.lock() {
            messages.push_back(message);
            while messages.len() > MAX_MESSAGES {
                messages.pop_front();
            }
        }
        self.hub.bump_snapshot();
    }

    pub(super) fn message(&self, message_id: Uuid) -> Option<ChatMessageView> {
        self.messages.lock().ok().and_then(|messages| {
            messages
                .iter()
                .find(|message| message.message_id == message_id.to_string())
                .cloned()
        })
    }

    pub(super) fn clipboard_policy(&self, device_id: Uuid) -> ClipboardReceivePolicy {
        self.engine
            .lock()
            .ok()
            .and_then(|engine| engine.clipboard_policy(&device_id))
            .map(ClipboardReceivePolicy::from)
            .unwrap_or(ClipboardReceivePolicy::Reject)
    }

    /// The current clipboard sensitivity settings: (detect, redact). Falls back
    /// to the safe defaults (detection on, payload redaction off) if the
    /// engine lock is unavailable or the config cannot be read.
    pub(super) fn clipboard_sensitivity_policy(&self) -> (bool, bool) {
        self.engine
            .lock()
            .ok()
            .map(|engine| {
                let config = engine.config();
                (
                    config.clipboard_detect_sensitive,
                    config.clipboard_redact_sensitive,
                )
            })
            .unwrap_or((true, false))
    }

    /// The user's enabled and disabled custom clipboard rules. Falls back to
    /// none if the engine lock is unavailable; classification then uses built-in
    /// rules only rather than failing the send.
    pub fn clipboard_custom_rules(&self) -> Vec<fluxy_sensitive::CustomRule> {
        self.engine
            .lock()
            .ok()
            .map(|engine| engine.config().clipboard_custom_rules.clone())
            .unwrap_or_default()
    }

    /// Write app-generated text to the local clipboard while marking its
    /// digest as self-written, so the auto-clipboard watcher does not offer this
    /// copy back to peers while it remains on the clipboard. The rule-export
    /// Copy action uses this; it is not treated as received content, so a manual
    /// share of the same text is still allowed and it does not expire with the
    /// recent-digest cache.
    pub fn copy_clipboard_text(&self, text: &str) -> Result<(), IpcError> {
        self.clipboard.write_local_suppressed(text)
    }

    /// Whether the opt-in high-entropy heuristic is enabled. Falls back to off
    /// when the engine lock is unavailable, matching the config default.
    pub fn clipboard_high_entropy_detection(&self) -> bool {
        self.engine
            .lock()
            .ok()
            .map(|engine| engine.config().clipboard_high_entropy_detection)
            .unwrap_or(false)
    }

    /// One share record, for the local false-positive report command.
    pub fn clipboard_share(&self, offer_id: &str) -> Option<ClipboardShareView> {
        Uuid::parse_str(offer_id)
            .ok()
            .and_then(|id| self.clipboard.share(id))
    }

    pub(super) fn check_trusted(&self, device_id: Uuid) -> Result<(), IpcError> {
        let trusted = self
            .engine
            .lock()
            .map_err(|_| IpcError::internal("engine state poisoned"))?
            .trusted_devices();
        if trusted.iter().any(|entry| entry.device_id == device_id) {
            Ok(())
        } else {
            Err(chat_error(
                "not_trusted",
                4202,
                "device is not trusted for chat",
                false,
            ))
        }
    }

    pub(super) fn identity_and_trust(
        &self,
    ) -> Result<(Identity, fluxy_net::TlsIdentity, TrustStore), String> {
        let engine = self
            .engine
            .lock()
            .map_err(|_| "engine state poisoned".to_string())?;
        Ok((
            engine.identity().clone(),
            engine.tls().clone(),
            engine.trust_snapshot(),
        ))
    }

    pub(super) fn identity(&self) -> Result<Identity, String> {
        self.engine
            .lock()
            .map(|engine| engine.identity().clone())
            .map_err(|_| "engine state poisoned".to_string())
    }

    pub(super) fn emit(&self, event: ChatEvent) {
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Chat { data: event });
    }

    pub(super) fn emit_clipboard(&self, event: ClipboardEvent) {
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Clipboard { data: event });
    }
}
