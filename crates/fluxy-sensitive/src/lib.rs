//! Local, high-precision detection and masking of sensitive clipboard text.
//!
//! Fluxy classifies clipboard text on the user's own machine before it is
//! previewed or sent. Nothing here performs I/O, talks to the network, or
//! logs content: [`classify`] takes the text and returns the spans it found,
//! [`apply_masks`] replaces those spans with the mask for their kind, and
//! [`mask_kind`] renders the mask for a single raw value.
//!
//! The detector is deliberately conservative. It recognises shapes that are
//! hard to mistake for prose or ordinary identifiers: private-key blocks,
//! JWTs, API keys with known prefixes, credential URLs, Luhn-valid card
//! numbers, Chinese resident IDs with a valid checksum, OTPs with nearby
//! context, and values assigned to secret-looking names. It does not guess
//! at passwords, high-entropy tokens, e-mail addresses, phone numbers, or
//! postal addresses.
//!
//! Rules run in a fixed priority order and a candidate that overlaps an
//! already-selected span is dropped, so an API key assigned to `API_KEY=` is
//! masked as an API key rather than as a generic assignment. The returned
//! spans are sorted, non-overlapping, and always fall on UTF-8 character
//! boundaries.

#![forbid(unsafe_code)]

mod api_key;
mod classify;
mod mask;
mod scan;
mod source_mark;
mod types;

pub use classify::classify;
pub use mask::{apply_masks, mask_kind};
pub use source_mark::classify_with_source_mark;
pub use types::{SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport};
