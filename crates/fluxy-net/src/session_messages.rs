//! Session wire payload structs shared by the control loop and its callers.

use fluxy_sensitive::{SensitivityKind, SensitivityLevel};
use uuid::Uuid;

/// Everything needed to send one clipboard offer. Keeping this in one struct
/// avoids an unwieldy argument list and makes the wire fields explicit.
#[derive(Debug, Clone)]
pub struct ClipboardShareOffer {
    pub offer_id: Uuid,
    pub size_bytes: u64,
    pub digest: [u8; 32],
    pub preview: String,
    pub ttl_ms: u64,
    pub origin_id: Uuid,
    pub hop: u32,
    /// Classified sensitivity of the original text. UNSPECIFIED means an
    /// older sender that did not classify it.
    pub sensitivity: SensitivityLevel,
    pub sensitivity_kinds: Vec<SensitivityKind>,
    /// True when the sender masked the payload (and the preview) before
    /// sending; the receiver must not offer a reveal and cannot recover the
    /// original.
    pub content_redacted: bool,
    /// Raw, unredacted preview kept for explicit reveal. Empty when
    /// content_redacted is true, when the text is not sensitive, or when the
    /// sender is old.
    pub raw_preview: String,
}

/// Everything needed to offer one file transfer. The manifest travels as
/// encoded bytes so the receiver can validate every block before accepting.
#[derive(Debug, Clone)]
pub struct TransferOfferDraft {
    pub transfer_id: Uuid,
    pub file_name: String,
    pub file_size: u64,
    pub block_size: u32,
    pub root_hash: [u8; 32],
    pub manifest_digest: [u8; 32],
    pub total_files: u32,
    pub total_bytes: u64,
    pub manifest: Vec<u8>,
    /// Set for a sub-transfer of a folder batch.
    pub batch_id: Option<Uuid>,
    /// Display name of the batch root, sent with the first offer only.
    pub root_name: Option<String>,
    /// This file's path inside the batch root, always '/'-separated.
    pub relative_path: Option<String>,
    /// The batch entry list; only the first offer of a batch carries it.
    pub entries: Vec<BatchEntryWire>,
}

/// One entry of a folder batch, as it travels on the control stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchEntryWire {
    pub relative_path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub is_dir: bool,
}

impl TransferOfferDraft {
    /// A single-file offer, which is what every pre-batch sender produced.
    pub fn file(
        transfer_id: Uuid,
        file_name: String,
        file_size: u64,
        block_size: u32,
        root_hash: [u8; 32],
        manifest_digest: [u8; 32],
        manifest: Vec<u8>,
    ) -> Self {
        Self {
            transfer_id,
            file_name,
            file_size,
            block_size,
            root_hash,
            manifest_digest,
            total_files: 1,
            total_bytes: file_size,
            manifest,
            batch_id: None,
            root_name: None,
            relative_path: None,
            entries: Vec::new(),
        }
    }
}

/// One transfer control frame. Keeping every variant in one enum lets the
/// actor loop encode them in a single place.
#[derive(Debug, Clone)]
pub enum TransferMessage {
    Offer(Box<TransferOfferDraft>),
    Accept {
        transfer_id: Uuid,
    },
    Reject {
        transfer_id: Uuid,
        code: String,
        message: String,
    },
    Progress {
        transfer_id: Uuid,
        bytes_done: u64,
        bytes_total: u64,
    },
    /// The receiver already holds this content, keyed by the offer root hash.
    Duplicate {
        transfer_id: Uuid,
    },
    Complete {
        transfer_id: Uuid,
    },
    Error {
        transfer_id: Uuid,
        code: String,
        message: String,
        retryable: bool,
    },
    Pause {
        transfer_id: Uuid,
    },
    Cancel {
        transfer_id: Uuid,
    },
    Resume {
        transfer_id: Uuid,
    },
}
