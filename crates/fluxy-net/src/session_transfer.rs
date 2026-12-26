//! Transfer-message wire encode/decode for the control session.

use tokio::sync::mpsc;
use uuid::Uuid;

use fluxy_proto::{
    BatchEntry as WireBatchEntry, Envelope, MessageKind, TransferAccept, TransferCancel,
    TransferComplete, TransferDuplicate, TransferError, TransferOffer, TransferPause,
    TransferProgress, TransferReject, TransferResume, decode_payload, encode_payload,
};

use super::{BatchEntryWire, SessionEvent, StopReason, TransferMessage};

pub(super) fn encode_transfer(message: &TransferMessage) -> (MessageKind, Vec<u8>) {
    match message {
        TransferMessage::Offer(offer) => (
            MessageKind::TransferOffer,
            encode_payload(&TransferOffer {
                transfer_id: offer.transfer_id.as_bytes().to_vec(),
                file_name: offer.file_name.clone(),
                file_size: offer.file_size,
                block_size: offer.block_size,
                root_hash: offer.root_hash.to_vec(),
                manifest_digest: offer.manifest_digest.to_vec(),
                total_files: offer.total_files,
                total_bytes: offer.total_bytes,
                manifest: offer.manifest.clone(),
                batch_id: offer
                    .batch_id
                    .map(|id| id.as_bytes().to_vec())
                    .unwrap_or_default(),
                root_name: offer.root_name.clone().unwrap_or_default(),
                relative_path: offer.relative_path.clone().unwrap_or_default(),
                entries: offer
                    .entries
                    .iter()
                    .map(|entry| WireBatchEntry {
                        relative_path: entry.relative_path.clone(),
                        size: entry.size,
                        mtime_ms: entry.mtime_ms,
                        is_dir: entry.is_dir,
                    })
                    .collect(),
            }),
        ),
        TransferMessage::Accept { transfer_id } => (
            MessageKind::TransferAccept,
            encode_payload(&TransferAccept {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
        TransferMessage::Reject {
            transfer_id,
            code,
            message,
        } => (
            MessageKind::TransferReject,
            encode_payload(&TransferReject {
                transfer_id: transfer_id.as_bytes().to_vec(),
                code: code.clone(),
                message: message.clone(),
            }),
        ),
        TransferMessage::Progress {
            transfer_id,
            bytes_done,
            bytes_total,
        } => (
            MessageKind::TransferProgress,
            encode_payload(&TransferProgress {
                transfer_id: transfer_id.as_bytes().to_vec(),
                bytes_done: *bytes_done,
                bytes_total: *bytes_total,
            }),
        ),
        TransferMessage::Complete { transfer_id } => (
            MessageKind::TransferComplete,
            encode_payload(&TransferComplete {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
        TransferMessage::Duplicate { transfer_id } => (
            MessageKind::TransferDuplicate,
            encode_payload(&TransferDuplicate {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
        TransferMessage::Error {
            transfer_id,
            code,
            message,
            retryable,
        } => (
            MessageKind::TransferError,
            encode_payload(&TransferError {
                transfer_id: transfer_id.as_bytes().to_vec(),
                code: code.clone(),
                message: message.clone(),
                retryable: *retryable,
            }),
        ),
        TransferMessage::Pause { transfer_id } => (
            MessageKind::TransferPause,
            encode_payload(&TransferPause {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
        TransferMessage::Cancel { transfer_id } => (
            MessageKind::TransferCancel,
            encode_payload(&TransferCancel {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
        TransferMessage::Resume { transfer_id } => (
            MessageKind::TransferResume,
            encode_payload(&TransferResume {
                transfer_id: transfer_id.as_bytes().to_vec(),
            }),
        ),
    }
}

fn uuid_from(bytes: &[u8]) -> Option<Uuid> {
    Uuid::from_slice(bytes).ok()
}

fn fixed_32(bytes: &[u8]) -> Option<[u8; 32]> {
    bytes.try_into().ok()
}

/// Parse one transfer frame. A malformed frame is ignored rather than treated
/// as a session failure, matching the compatibility rule for unknown kinds.
pub(super) async fn handle_transfer_envelope(
    kind: MessageKind,
    envelope: &Envelope,
    events: &mpsc::Sender<SessionEvent>,
    stop: &mut Option<StopReason>,
) -> bool {
    let event = match kind {
        MessageKind::TransferOffer => {
            let Ok(offer) = decode_payload::<TransferOffer>(&envelope.payload) else {
                return true;
            };
            let (Some(transfer_id), Some(root_hash), Some(manifest_digest)) = (
                uuid_from(&offer.transfer_id),
                fixed_32(&offer.root_hash),
                fixed_32(&offer.manifest_digest),
            ) else {
                return true;
            };
            SessionEvent::TransferOffer {
                transfer_id,
                file_name: offer.file_name,
                file_size: offer.file_size,
                block_size: offer.block_size,
                root_hash,
                manifest_digest,
                total_files: offer.total_files,
                total_bytes: offer.total_bytes,
                manifest: offer.manifest,
                batch_id: uuid_from(&offer.batch_id),
                root_name: (!offer.root_name.is_empty()).then_some(offer.root_name),
                relative_path: (!offer.relative_path.is_empty()).then_some(offer.relative_path),
                entries: offer
                    .entries
                    .into_iter()
                    .map(|entry| BatchEntryWire {
                        relative_path: entry.relative_path,
                        size: entry.size,
                        mtime_ms: entry.mtime_ms,
                        is_dir: entry.is_dir,
                    })
                    .collect(),
            }
        }
        MessageKind::TransferAccept => {
            let Ok(accept) = decode_payload::<TransferAccept>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&accept.transfer_id) else {
                return true;
            };
            SessionEvent::TransferAccept { transfer_id }
        }
        MessageKind::TransferReject => {
            let Ok(reject) = decode_payload::<TransferReject>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&reject.transfer_id) else {
                return true;
            };
            SessionEvent::TransferReject {
                transfer_id,
                code: reject.code,
                message: reject.message,
            }
        }
        MessageKind::TransferProgress => {
            let Ok(progress) = decode_payload::<TransferProgress>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&progress.transfer_id) else {
                return true;
            };
            SessionEvent::TransferProgress {
                transfer_id,
                bytes_done: progress.bytes_done,
                bytes_total: progress.bytes_total,
            }
        }
        MessageKind::TransferComplete => {
            let Ok(complete) = decode_payload::<TransferComplete>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&complete.transfer_id) else {
                return true;
            };
            SessionEvent::TransferComplete { transfer_id }
        }
        MessageKind::TransferDuplicate => {
            let Ok(duplicate) = decode_payload::<TransferDuplicate>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&duplicate.transfer_id) else {
                return true;
            };
            SessionEvent::TransferDuplicate { transfer_id }
        }
        MessageKind::TransferError => {
            let Ok(error) = decode_payload::<TransferError>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&error.transfer_id) else {
                return true;
            };
            SessionEvent::TransferError {
                transfer_id,
                code: error.code,
                message: error.message,
                retryable: error.retryable,
            }
        }
        MessageKind::TransferPause => {
            let Ok(pause) = decode_payload::<TransferPause>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&pause.transfer_id) else {
                return true;
            };
            SessionEvent::TransferPause { transfer_id }
        }
        MessageKind::TransferCancel => {
            let Ok(cancel) = decode_payload::<TransferCancel>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&cancel.transfer_id) else {
                return true;
            };
            SessionEvent::TransferCancel { transfer_id }
        }
        MessageKind::TransferResume => {
            let Ok(resume) = decode_payload::<TransferResume>(&envelope.payload) else {
                return true;
            };
            let Some(transfer_id) = uuid_from(&resume.transfer_id) else {
                return true;
            };
            SessionEvent::TransferResume { transfer_id }
        }
        _ => return true,
    };
    if events.send(event).await.is_ok() {
        true
    } else {
        *stop = Some(StopReason::EventsClosed);
        false
    }
}
