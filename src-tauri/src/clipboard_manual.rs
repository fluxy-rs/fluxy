//! Manual sensitivity marks: per-share overrides and pre-send clipboard marks.

use super::*;

/// Where one retained share's sensitivity came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShareProvenance {
    /// A platform clipboard marker seen when the local text was read.
    pub source_mark: ClipboardSourceMark,
    /// The last manual mark applied to this share, if any.
    pub manual_mark: Option<ClipboardManualMark>,
}

pub(crate) fn mark_unavailable() -> IpcError {
    IpcError {
        code: "clipboard_mark_unavailable".into(),
        code_number: 4307,
        message: "sensitive-content detection is off; manual marking is unavailable".into(),
        retryable: false,
    }
}

fn mark_redacted() -> IpcError {
    IpcError {
        code: "clipboard_mark_redacted".into(),
        code_number: 4307,
        message: "the sender already redacted this content; it cannot be shown as not sensitive"
            .into(),
        retryable: false,
    }
}

fn share_missing() -> IpcError {
    IpcError {
        code: "clipboard_share_missing".into(),
        code_number: 4306,
        message: "the clipboard share is no longer available".into(),
        retryable: false,
    }
}

fn clipboard_empty() -> IpcError {
    IpcError {
        code: "clipboard_empty".into(),
        code_number: 4302,
        message: "the system clipboard does not contain text".into(),
        retryable: false,
    }
}

/// A whole-value report for a user who marked text sensitive by hand.
pub(super) fn manual_sensitive_report(text: &str) -> SensitivityReport {
    if text.is_empty() {
        return SensitivityReport::default();
    }
    SensitivityReport {
        level: SensitivityLevel::Secret,
        kinds: vec![SensitivityKind::Custom],
        spans: vec![SensitiveSpan {
            start: 0,
            end: text.len(),
            kind: SensitivityKind::Custom,
        }],
    }
}

impl ClipboardState {
    /// Remember a manual mark for the value currently on the clipboard. The
    /// mark is keyed by digest, so replacing the clipboard does not inherit it.
    pub fn mark_current_clipboard(&self, mark: ClipboardManualMark) -> Result<(), IpcError> {
        let content = self.read_local_content()?;
        if content.text.is_empty() {
            return Err(clipboard_empty());
        }
        self.remember_manual_mark(&content.text, mark);
        Ok(())
    }

    /// Apply a manual override by string offer id, as commands carry it.
    pub fn mark_share_by_id(
        &self,
        offer_id: &str,
        mark: ClipboardManualMark,
    ) -> Result<ClipboardShareView, IpcError> {
        let Ok(id) = Uuid::parse_str(offer_id) else {
            return Err(share_missing());
        };
        self.mark_share(id, mark)
    }

    /// Apply a manual override to one retained share and return its new view.
    pub fn mark_share(
        &self,
        offer_id: Uuid,
        mark: ClipboardManualMark,
    ) -> Result<ClipboardShareView, IpcError> {
        let mut shares = self
            .shares
            .lock()
            .map_err(|_| IpcError::internal("clipboard state unavailable"))?;
        let Some(share) = shares
            .iter_mut()
            .find(|share| share.offer_id == offer_id.to_string())
        else {
            return Err(share_missing());
        };
        match mark {
            ClipboardManualMark::Sensitive => mark_share_sensitive(share),
            ClipboardManualMark::NotSensitive => mark_share_not_sensitive(share)?,
        }
        if let Ok(mut provenance) = self.provenance.lock() {
            provenance.entry(offer_id).or_default().manual_mark = Some(mark);
        }
        Ok(share.clone())
    }

    /// The manual mark saved for this exact clipboard text, if any.
    pub(crate) fn manual_mark_for_text(&self, text: &str) -> Option<ClipboardManualMark> {
        let digest = blake3::hash(text.as_bytes());
        let digest: [u8; 32] = *digest.as_bytes();
        let marks = self.manual_marks.lock().ok()?;
        marks
            .iter()
            .rev()
            .find(|(saved, _)| *saved == digest)
            .map(|(_, mark)| *mark)
    }

    pub(crate) fn record_share_provenance(&self, offer_id: Uuid, provenance: ShareProvenance) {
        if let Ok(mut map) = self.provenance.lock() {
            map.insert(offer_id, provenance);
        }
    }

    pub(crate) fn share_provenance(&self, offer_id: Uuid) -> ShareProvenance {
        self.provenance
            .lock()
            .ok()
            .and_then(|map| map.get(&offer_id).copied())
            .unwrap_or_default()
    }

    fn remember_manual_mark(&self, text: &str, mark: ClipboardManualMark) {
        let digest: [u8; 32] = *blake3::hash(text.as_bytes()).as_bytes();
        if let Ok(mut marks) = self.manual_marks.lock() {
            marks.retain(|(saved, _)| *saved != digest);
            marks.push_back((digest, mark));
            while marks.len() > MAX_MANUAL_MARKS {
                marks.pop_front();
            }
        }
    }
}

fn mark_share_sensitive(share: &mut ClipboardShareView) {
    if share.content_redacted {
        // No original text exists for a redacted share; hide its partial
        // masked preview as a whole so marking it sensitive leaks nothing.
        if !share.preview.is_empty() {
            let preview = std::mem::take(&mut share.preview);
            share.preview = apply_masks(&preview, &manual_sensitive_report(&preview));
        }
        share.raw_preview = None;
    } else {
        let raw = share
            .raw_preview
            .clone()
            .unwrap_or_else(|| share.preview.clone());
        if raw.is_empty() {
            share.raw_preview = None;
        } else {
            let masked = apply_masks(&raw, &manual_sensitive_report(&raw));
            if masked != raw {
                share.preview = masked;
                share.raw_preview = Some(raw);
            } else {
                share.raw_preview = None;
            }
        }
    }
    share.sensitivity = ClipboardSensitivity::Secret;
    share.sensitivity_kinds = vec![ClipboardSensitivityKind::Custom];
}

fn mark_share_not_sensitive(share: &mut ClipboardShareView) -> Result<(), IpcError> {
    if share.content_redacted {
        return Err(mark_redacted());
    }
    if let Some(raw) = share.raw_preview.take() {
        share.preview = raw;
    }
    share.sensitivity = ClipboardSensitivity::Normal;
    share.sensitivity_kinds.clear();
    Ok(())
}
