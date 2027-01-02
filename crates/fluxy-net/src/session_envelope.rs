//! Per-envelope control-message decoding and session event dispatch.

use std::collections::{HashSet, VecDeque};

use fluxy_core::Identity;
use fluxy_proto::{
    ChatText, ClipboardAck, ClipboardOffer, ClipboardText, Envelope, Error as WireError,
    MessageAck, MessageKind, decode_payload, encode_payload,
};
use fluxy_sensitive::{SensitivityKind, SensitivityLevel};
use quinn::SendStream;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::session_transfer::handle_transfer_envelope;
use super::{MAX_CLIPBOARD_HOP, PeerSession, SessionEvent, make_envelope, write_envelope};

/// The reader records why the *stream* ended; this records why the *frame*
/// did, and the two are different diagnoses: a refused frame leaves the
/// connection healthy, while a failed write means the peer is gone.
#[derive(Clone, Copy)]
pub(super) enum StopReason {
    /// The frame itself was refused: wrong session or device, oversized text.
    Rejected,
    /// Writing the reply to the peer failed.
    WriteFailed,
    /// The local event consumer is gone, so nothing can act on this session.
    EventsClosed,
    /// The handler already queued the Disconnected event for this stop.
    AlreadyAnnounced,
}

#[allow(clippy::too_many_arguments)]
// Exception to the 100-line limit: this is the single-pass envelope dispatcher
// for every message kind, and all arms share the same session/seen/event/stop
// state and validation/return rules. Extracting an arm would thread a dozen
// borrowed parameters and duplicate those rules, making ordering and stop
// semantics harder to audit. This change only replaced the kind-decoding
// expression inside the clipboard arm.
pub(super) async fn handle_envelope(
    send: &mut SendStream,
    identity: &Identity,
    peer: &PeerSession,
    envelope: Envelope,
    seen: &mut VecDeque<Uuid>,
    seen_set: &mut HashSet<Uuid>,
    seen_limit: usize,
    max_text_bytes: usize,
    max_clipboard_bytes: usize,
    events: &mpsc::Sender<SessionEvent>,
    stop: &mut Option<StopReason>,
) -> bool {
    if envelope.session_id.as_slice() != peer.session_id.as_bytes()
        || envelope.source_device_id.as_slice() != peer.device_id.as_bytes()
    {
        // Closing the control stream over a mismatched envelope is correct, but
        // without this line the reason is invisible: the caller only logs
        // "control stream closed", which says nothing about why.
        tracing::warn!(
            envelope_session = %Uuid::from_slice(&envelope.session_id).unwrap_or(Uuid::nil()),
            expected_session = %peer.session_id,
            envelope_device = %Uuid::from_slice(&envelope.source_device_id).unwrap_or(Uuid::nil()),
            expected_device = %peer.device_id,
            kind = envelope.kind,
            "control envelope rejected: session or device mismatch"
        );
        *stop = Some(StopReason::Rejected);
        return false;
    }
    match MessageKind::try_from(envelope.kind) {
        Ok(MessageKind::Ping) => {
            let pong = make_envelope(
                MessageKind::Pong,
                identity,
                Some(peer.session_id),
                Vec::new(),
            );
            if write_envelope(send, &pong).await.is_ok() {
                true
            } else {
                *stop = Some(StopReason::WriteFailed);
                false
            }
        }
        Ok(MessageKind::Pong) => true,
        Ok(MessageKind::ChatText) => {
            let Ok(chat) = decode_payload::<ChatText>(&envelope.payload) else {
                return true;
            };
            if chat.text.len() > max_text_bytes {
                *stop = Some(StopReason::Rejected);
                return false;
            }
            let message_id = Uuid::from_slice(&envelope.message_id).unwrap_or(Uuid::nil());
            let fresh = seen_set.insert(message_id);
            if fresh {
                seen.push_back(message_id);
                if seen.len() > seen_limit
                    && let Some(old) = seen.pop_front()
                {
                    seen_set.remove(&old);
                }
            }
            if fresh
                && events
                    .send(SessionEvent::Message {
                        message_id,
                        text: chat.text,
                        sequence: chat.sequence,
                        copy_hint: chat.copy_hint,
                    })
                    .await
                    .is_err()
            {
                *stop = Some(StopReason::EventsClosed);
                return false;
            }
            let ack = MessageAck {
                message_id: envelope.message_id,
                delivered: true,
            };
            let envelope = make_envelope(
                MessageKind::MessageAck,
                identity,
                Some(peer.session_id),
                encode_payload(&ack),
            );
            if write_envelope(send, &envelope).await.is_ok() {
                true
            } else {
                *stop = Some(StopReason::WriteFailed);
                false
            }
        }
        Ok(MessageKind::MessageAck) => {
            if let Ok(ack) = decode_payload::<MessageAck>(&envelope.payload) {
                let id = Uuid::from_slice(&ack.message_id).unwrap_or(Uuid::nil());
                let _ = events
                    .send(SessionEvent::Ack {
                        message_id: id,
                        delivered: ack.delivered,
                    })
                    .await;
            }
            true
        }
        Ok(MessageKind::ClipboardOffer) => {
            let Ok(offer) = decode_payload::<ClipboardOffer>(&envelope.payload) else {
                return true;
            };
            let Ok(offer_id) = Uuid::from_slice(&envelope.message_id) else {
                return true;
            };
            let Ok(digest) = <[u8; 32]>::try_from(offer.digest.as_slice()) else {
                return true;
            };
            if offer.preview.len() > 4096
                || offer.raw_preview.len() > 4096
                || offer.ttl_ms == 0
                || offer.hop > MAX_CLIPBOARD_HOP
            {
                return true;
            }
            let sensitivity = SensitivityLevel::try_from(offer.sensitivity)
                .unwrap_or(SensitivityLevel::Unspecified);
            let sensitivity_kinds = decode_sensitivity_kinds(&offer.sensitivity_kinds);
            // A redacted offer has no raw preview to reveal, whatever a
            // malformed or malicious sender put in the field.
            let raw_preview = if offer.content_redacted {
                String::new()
            } else {
                offer.raw_preview
            };
            let origin_id = if offer.origin_id.is_empty() {
                None
            } else {
                let Ok(origin) = Uuid::from_slice(&offer.origin_id) else {
                    return true;
                };
                Some(origin)
            };
            let _ = events
                .send(SessionEvent::ClipboardOffer {
                    offer_id,
                    size_bytes: offer.size_bytes,
                    digest,
                    preview: offer.preview,
                    sequence: offer.sequence,
                    ttl_ms: offer.ttl_ms,
                    origin_id,
                    hop: offer.hop,
                    sensitivity,
                    sensitivity_kinds,
                    content_redacted: offer.content_redacted,
                    raw_preview,
                })
                .await;
            true
        }
        Ok(MessageKind::ClipboardText) => {
            let Ok(clipboard) = decode_payload::<ClipboardText>(&envelope.payload) else {
                return true;
            };
            let Ok(offer_id) = Uuid::from_slice(&clipboard.offer_id) else {
                return true;
            };
            let Ok(digest) = <[u8; 32]>::try_from(clipboard.digest.as_slice()) else {
                return true;
            };
            if clipboard.text.len() > max_clipboard_bytes {
                *stop = Some(StopReason::Rejected);
                return false;
            }
            let _ = events
                .send(SessionEvent::ClipboardText {
                    offer_id,
                    text: clipboard.text,
                    digest,
                })
                .await;
            true
        }
        Ok(MessageKind::ClipboardAck) => {
            let Ok(ack) = decode_payload::<ClipboardAck>(&envelope.payload) else {
                return true;
            };
            let Ok(offer_id) = Uuid::from_slice(&ack.offer_id) else {
                return true;
            };
            if ack.code.len() > 128 || ack.message.len() > 1024 {
                return true;
            }
            let _ = events
                .send(SessionEvent::ClipboardAck {
                    offer_id,
                    accepted: ack.accepted,
                    applied: ack.applied,
                    code: ack.code,
                    message: ack.message,
                })
                .await;
            true
        }
        Ok(
            kind @ (MessageKind::TransferOffer
            | MessageKind::TransferAccept
            | MessageKind::TransferReject
            | MessageKind::TransferProgress
            | MessageKind::TransferComplete
            | MessageKind::TransferDuplicate
            | MessageKind::TransferError
            | MessageKind::TransferPause
            | MessageKind::TransferCancel
            | MessageKind::TransferResume),
        ) => handle_transfer_envelope(kind, &envelope, events, stop).await,
        Ok(MessageKind::Error) => {
            if let Ok(error) = decode_payload::<WireError>(&envelope.payload) {
                let _ = events
                    .send(SessionEvent::Disconnected {
                        reason: format!("peer error {}: {}", error.code, error.message),
                    })
                    .await;
            }
            *stop = Some(StopReason::AlreadyAnnounced);
            false
        }
        _ => true,
    }
}

/// Local sensitivity kinds for the wire values a peer sent.
///
/// Unknown discriminants (for example from a newer peer) are dropped instead
/// of failing the whole offer, and at most 32 kinds are kept. New kinds are
/// appended to the proto enum, so older values keep their numbers and old
/// peers simply ignore the ones they do not know.
fn decode_sensitivity_kinds(raw: &[i32]) -> Vec<SensitivityKind> {
    raw.iter()
        .filter_map(|kind| SensitivityKind::try_from(*kind).ok())
        .take(32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluxy_proto::SensitivityKind as ProtoKind;

    #[test]
    fn local_and_proto_kind_numbers_match_for_every_kind() {
        let pairs = [
            (SensitivityKind::Unspecified, ProtoKind::Unspecified),
            (SensitivityKind::Password, ProtoKind::Password),
            (SensitivityKind::ApiKey, ProtoKind::ApiKey),
            (SensitivityKind::PrivateKey, ProtoKind::PrivateKey),
            (SensitivityKind::Jwt, ProtoKind::Jwt),
            (SensitivityKind::Otp, ProtoKind::Otp),
            (SensitivityKind::BankCard, ProtoKind::BankCard),
            (SensitivityKind::NationalId, ProtoKind::NationalId),
            (SensitivityKind::CredentialUrl, ProtoKind::CredentialUrl),
            (
                SensitivityKind::SecretAssignment,
                ProtoKind::SecretAssignment,
            ),
            (SensitivityKind::Custom, ProtoKind::Custom),
            (SensitivityKind::Other, ProtoKind::Other),
            (SensitivityKind::Iban, ProtoKind::Iban),
            (SensitivityKind::HighEntropy, ProtoKind::HighEntropy),
        ];
        for (local, proto) in pairs {
            assert_eq!(local as i32, proto as i32, "{local:?} vs {proto:?}");
        }
    }

    #[test]
    fn new_kinds_decode_and_unknown_wire_values_are_skipped() {
        let raw = [11, 12, 13, 14, -1, 0, 12];
        assert_eq!(
            decode_sensitivity_kinds(&raw),
            vec![
                SensitivityKind::Other,
                SensitivityKind::Iban,
                SensitivityKind::HighEntropy,
                SensitivityKind::Unspecified,
                SensitivityKind::Iban,
            ]
        );
    }

    #[test]
    fn decoded_kind_list_is_capped_at_thirty_two() {
        let raw = vec![12; 40];
        let decoded = decode_sensitivity_kinds(&raw);
        assert_eq!(decoded.len(), 32);
        assert!(decoded.iter().all(|kind| *kind == SensitivityKind::Iban));
    }
}
