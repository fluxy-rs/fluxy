//! Clipboard text application and acknowledgement state transitions.

use super::*;

impl ClipboardState {
    pub fn apply_text(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
        text: String,
        digest: [u8; 32],
    ) -> (Vec<ClipboardEvent>, ClipboardAckDraft) {
        self.expire_stale();
        let pending = self.incoming.lock().ok().and_then(|incoming| {
            incoming.get(&offer_id).map(|pending| {
                (
                    pending.device_id,
                    pending.digest,
                    pending.size_bytes,
                    pending.expires_at_ms,
                    pending.accepted,
                )
            })
        });
        let Some((pending_device, pending_digest, pending_size, expires_at, accepted)) = pending
        else {
            return (
                Vec::new(),
                failure_ack(
                    offer_id,
                    "offer_not_pending",
                    "clipboard offer is no longer pending",
                ),
            );
        };
        if pending_device != device_id || !accepted {
            return (
                Vec::new(),
                failure_ack(
                    offer_id,
                    "offer_not_accepted",
                    "clipboard offer was not accepted on this device",
                ),
            );
        }
        if expires_at <= now_ms() {
            if let Ok(mut incoming) = self.incoming.lock() {
                incoming.remove(&offer_id);
            }
            return (
                Vec::new(),
                failure_ack(offer_id, "offer_expired", "clipboard offer expired"),
            );
        }
        if let Ok(mut incoming) = self.incoming.lock() {
            incoming.remove(&offer_id);
        }
        if pending_size != text.len() as u64 {
            self.mark_share_failed(
                offer_id,
                "size_mismatch",
                "clipboard text size did not match",
            );
            return (
                vec![ClipboardEvent::ApplyFailed {
                    offer_id: offer_id.to_string(),
                    device_id: device_id.to_string(),
                    code: "size_mismatch".into(),
                    message: "clipboard text size did not match the offer".into(),
                }],
                failure_ack(
                    offer_id,
                    "size_mismatch",
                    "clipboard text size did not match",
                ),
            );
        }
        if *blake3::hash(text.as_bytes()).as_bytes() != digest || digest != pending_digest {
            self.mark_share_failed(
                offer_id,
                "digest_mismatch",
                "clipboard text digest did not match",
            );
            return (
                vec![ClipboardEvent::ApplyFailed {
                    offer_id: offer_id.to_string(),
                    device_id: device_id.to_string(),
                    code: "digest_mismatch".into(),
                    message: "clipboard text digest did not match the offer".into(),
                }],
                failure_ack(
                    offer_id,
                    "digest_mismatch",
                    "clipboard text digest did not match",
                ),
            );
        }
        if !self.try_claim_new_applied(digest) {
            self.mark_share_failed(
                offer_id,
                "duplicate_content",
                "this clipboard content was already applied recently",
            );
            return (
                vec![ClipboardEvent::ApplyFailed {
                    offer_id: offer_id.to_string(),
                    device_id: device_id.to_string(),
                    code: "duplicate_content".into(),
                    message: "this clipboard content was already applied recently".into(),
                }],
                failure_ack(
                    offer_id,
                    "duplicate_content",
                    "this clipboard content was already applied recently",
                ),
            );
        }
        let _gate = self.lock_write_gate();
        let seq = self.begin_self_written(digest);
        match self.backend.write_text(&text) {
            Ok(()) => {
                self.settle_self_written(seq, digest);
                self.complete_applied(digest, true);
                self.update_share(offer_id, |share| {
                    share.state = ClipboardShareState::Applied;
                    share.error_code = None;
                    share.error_message = None;
                });
                (
                    vec![ClipboardEvent::Applied {
                        offer_id: offer_id.to_string(),
                        device_id: device_id.to_string(),
                    }],
                    ClipboardAckDraft {
                        offer_id,
                        accepted: true,
                        applied: true,
                        code: String::new(),
                        message: String::new(),
                    },
                )
            }
            Err(error) => {
                self.complete_applied(digest, false);
                self.handle_self_written_error(seq, &error);
                self.mark_share_failed(offer_id, "clipboard_write_failed", &error);
                (
                    vec![ClipboardEvent::ApplyFailed {
                        offer_id: offer_id.to_string(),
                        device_id: device_id.to_string(),
                        code: "clipboard_write_failed".into(),
                        message: error.clone(),
                    }],
                    failure_ack(offer_id, "clipboard_write_failed", &error),
                )
            }
        }
    }

    pub fn receive_ack(
        &self,
        device_id: Uuid,
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: String,
        message: String,
    ) -> (Vec<ClipboardEvent>, Option<ClipboardFollowUp>) {
        self.expire_stale();
        let pending_device = self
            .outgoing
            .lock()
            .ok()
            .and_then(|outgoing| outgoing.get(&offer_id).map(|pending| pending.device_id));
        let Some(pending_device) = pending_device else {
            return (Vec::new(), None);
        };
        if pending_device != device_id {
            return (Vec::new(), None);
        }
        if !accepted {
            self.remove_outgoing(offer_id);
            self.update_share(offer_id, |share| {
                share.state = ClipboardShareState::Rejected;
            });
            return (
                vec![ClipboardEvent::Rejected {
                    offer_id: offer_id.to_string(),
                    device_id: device_id.to_string(),
                }],
                None,
            );
        }
        if applied {
            self.remove_outgoing(offer_id);
            let failed = !code.is_empty();
            self.update_share(offer_id, |share| {
                share.state = if failed {
                    ClipboardShareState::Failed
                } else {
                    ClipboardShareState::Applied
                };
                share.error_code = failed.then(|| code.clone());
                share.error_message = failed.then(|| message.clone());
            });
            return (
                vec![if failed {
                    ClipboardEvent::ApplyFailed {
                        offer_id: offer_id.to_string(),
                        device_id: device_id.to_string(),
                        code,
                        message,
                    }
                } else {
                    ClipboardEvent::Applied {
                        offer_id: offer_id.to_string(),
                        device_id: device_id.to_string(),
                    }
                }],
                None,
            );
        }
        if code.is_empty() {
            self.update_share(offer_id, |share| {
                share.state = ClipboardShareState::Sending;
            });
            let text = self.outgoing.lock().ok().and_then(|outgoing| {
                outgoing
                    .get(&offer_id)
                    .map(|item| (item.text.clone(), item.digest))
            });
            return (
                vec![ClipboardEvent::Accepted {
                    offer_id: offer_id.to_string(),
                    device_id: device_id.to_string(),
                }],
                text.map(|(text, digest)| ClipboardFollowUp::SendText {
                    offer_id,
                    text,
                    digest,
                }),
            );
        }
        self.remove_outgoing(offer_id);
        self.mark_share_failed(offer_id, &code, &message);
        (
            vec![ClipboardEvent::ApplyFailed {
                offer_id: offer_id.to_string(),
                device_id: device_id.to_string(),
                code,
                message,
            }],
            None,
        )
    }
}
