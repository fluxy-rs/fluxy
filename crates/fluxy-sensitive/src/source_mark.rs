//! Whole-text sensitivity from platform clipboard source markers.
//!
//! Content rules keep their specific spans and kinds. When the copying
//! application marked the clipboard as confidential, any part no rule
//! identified is still masked as a password, so a password manager's value
//! is protected even when it looks like ordinary text. Custom rules run
//! before the marker's gaps are filled, so a rule's kind and mask survive
//! inside a marked clipboard.

use crate::rules::classify_with_rules;
use crate::types::SensitivityReport;

/// Classify clipboard text, optionally with a platform source marker.
///
/// With `source_marked` true the whole text is treated as confidential:
/// content rules run first and keep their masks, and every remaining byte
/// becomes a password span. With `source_marked` false this is identical to
/// [`crate::classify`]. It is always identical to
/// [`classify_with_rules`] with no custom rules. The result always covers
/// `text` completely when the marker is set and the text is non-empty.
pub fn classify_with_source_mark(text: &str, source_marked: bool) -> SensitivityReport {
    classify_with_rules(text, &[], source_marked)
}
