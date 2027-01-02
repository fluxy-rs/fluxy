//! Local, high-precision detection and masking of sensitive clipboard text.
//!
//! Fluxy classifies clipboard text on the user's own machine before it is
//! previewed or sent. Nothing here performs I/O, talks to the network, or
//! logs content: [`classify`] takes the text and returns the spans it found,
//! [`apply_masks`] replaces those spans with the mask for their kind,
//! [`mask_kind`] renders the mask for a single raw value, and
//! [`classify_with_rules`] adds user-defined rules on top of the built-ins.
//!
//! The detector is deliberately conservative. It recognises shapes that are
//! hard to mistake for prose or ordinary identifiers: private-key blocks,
//! JWTs, API keys with known prefixes, credential URLs, Luhn-valid card
//! numbers, ISO 13616 IBANs with a valid mod-97 checksum, Chinese resident IDs
//! with a valid checksum, Indian Aadhaar numbers (Verhoeff), Brazilian CPFs
//! (mod-11), OTPs with nearby context, and values assigned to secret-looking
//! names. It does not guess at passwords, e-mail addresses, phone numbers, or
//! postal addresses. High-entropy token detection is opt-in through
//! [`classify_with_options`] and is off by default.
//!
//! Rules run in a fixed priority order and a candidate that overlaps an
//! already-selected span is dropped, so an API key assigned to `API_KEY=` is
//! masked as an API key rather than as a generic assignment. The returned
//! spans are sorted, non-overlapping, and always fall on UTF-8 character
//! boundaries. Built-in rules always take precedence over [`CustomRule`]s,
//! which are validated and matched in priority order; a custom span carries
//! its rule's kind and optional [`MaskStyle`] override, while built-in,
//! source-marker, manual, and high-entropy spans use the normal mask for their
//! kind. With high entropy enabled it runs after custom rules and only fills
//! uncovered bytes, so it is the lowest-priority content rule; source-marker
//! gaps are added last.

#![forbid(unsafe_code)]

mod api_key;
mod banking;
mod classify;
mod context;
mod entropy;
mod mask;
mod regional_ids;
mod rules;
mod scan;
mod select;
mod source_mark;
mod types;
#[cfg(test)]
pub(crate) mod work;

pub use classify::classify;
pub use mask::{apply_masks, mask_kind};
pub use rules::{
    CustomRule, MAX_CUSTOM_RULES, MAX_MASK_KEEP, MAX_RULE_ID_CHARS, MAX_RULE_MATCHES,
    MAX_RULE_NAME_CHARS, MAX_RULE_PATTERN_CHARS, MAX_RULE_PRIORITY, MIN_RULE_PRIORITY, RuleError,
    RuleMatchMode, classify_with_options, classify_with_rules, sanitize_custom_rules,
    validate_custom_rules,
};
pub use source_mark::classify_with_source_mark;
pub use types::{MaskStyle, SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport};
