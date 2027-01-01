//! Whole-text sensitivity from platform clipboard source markers.
//!
//! Content rules keep their specific spans and kinds. When the copying
//! application marked the clipboard as confidential, any part no rule
//! identified is still masked as a password, so a password manager's value
//! is protected even when it looks like ordinary text.

use crate::classify::{classify, level_for, severity};
use crate::types::{SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport};

/// Classify clipboard text, optionally with a platform source marker.
///
/// With `source_marked` true the whole text is treated as confidential:
/// content rules run first and keep their masks, and every remaining byte
/// becomes a password span. With `source_marked` false this is identical to
/// [`classify`]. The result always covers `text` completely when the marker
/// is set and the text is non-empty.
pub fn classify_with_source_mark(text: &str, source_marked: bool) -> SensitivityReport {
    let report = classify(text);
    if !source_marked || text.is_empty() {
        return report;
    }
    let mut spans = Vec::with_capacity(report.spans.len() + 2);
    let mut cursor = 0usize;
    for span in report.spans {
        if span.start > cursor {
            spans.push(SensitiveSpan {
                start: cursor,
                end: span.start,
                kind: SensitivityKind::Password,
            });
        }
        cursor = cursor.max(span.end);
        spans.push(span);
    }
    if cursor < text.len() {
        spans.push(SensitiveSpan {
            start: cursor,
            end: text.len(),
            kind: SensitivityKind::Password,
        });
    }
    report_from_spans(spans)
}

/// Rebuild kinds and level from sorted, non-overlapping spans.
fn report_from_spans(spans: Vec<SensitiveSpan>) -> SensitivityReport {
    let mut kinds = Vec::new();
    let mut level = SensitivityLevel::Normal;
    for span in &spans {
        if !kinds.contains(&span.kind) {
            kinds.push(span.kind);
        }
        let span_level = level_for(span.kind);
        if severity(span_level) > severity(level) {
            level = span_level;
        }
    }
    SensitivityReport {
        level,
        kinds,
        spans,
    }
}
