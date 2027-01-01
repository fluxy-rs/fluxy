//! Mask rendering: replacing a sensitive value with the safe fragment for its
//! kind.
//!
//! Short secrets reveal no characters at all. The only characters a mask may
//! keep are a known API-key prefix, the last four digits of a card number, or
//! the known API-key suffix; an OTP mask reveals only its digit count.

use crate::api_key;
use crate::types::{SensitiveSpan, SensitivityKind, SensitivityReport};

/// Eight bullets: the fixed, character-free mask used for every kind that
/// must not reveal anything about the value.
const HIDDEN: &str = "[••••••••]";

/// The literal bullet, U+2022, used for the length-bearing masks.
const BULLET: &str = "•";

/// Render the mask for one raw span value.
///
/// This is the single source of truth for mask shapes; [apply_masks] calls it
/// for every span. The value is expected to be the raw span itself, but the
/// function is total and never reveals characters of an unexpected value:
///
/// - Password, PrivateKey, Jwt, NationalId, SecretAssignment, Custom, Other,
///   and Unspecified: [••••••••].
/// - CredentialUrl: •••• (the value is only the password part).
/// - Otp: bracketed bullets equal to the digit count, clamped to 4..=12.
/// - BankCard: [•••• last4], using only the last four digits.
/// - ApiKey: longest known prefix + six bullets + last four characters, but
///   only when the value is at least prefix length + 10 characters; otherwise
///   [••••••••].
pub fn mask_kind(value: &str, kind: SensitivityKind) -> String {
    match kind {
        SensitivityKind::ApiKey => mask_api_key(value),
        SensitivityKind::BankCard => mask_bank_card(value),
        SensitivityKind::Otp => mask_otp(value),
        SensitivityKind::CredentialUrl => "••••".to_string(),
        SensitivityKind::Password
        | SensitivityKind::PrivateKey
        | SensitivityKind::Jwt
        | SensitivityKind::NationalId
        | SensitivityKind::SecretAssignment
        | SensitivityKind::Custom
        | SensitivityKind::Other
        | SensitivityKind::Unspecified => HIDDEN.to_string(),
    }
}

fn mask_api_key(value: &str) -> String {
    let Some((prefix, _rule)) = api_key::find(value) else {
        return HIDDEN.to_string();
    };
    let chars: Vec<char> = value.chars().collect();
    let minimum = prefix.chars().count() + 10;
    if chars.len() < minimum {
        return HIDDEN.to_string();
    }
    let last_four: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••••{last_four}")
}

fn mask_bank_card(value: &str) -> String {
    let digits: Vec<u8> = value.bytes().filter(u8::is_ascii_digit).collect();
    if digits.len() < 4 {
        return HIDDEN.to_string();
    }
    let last_four: String = digits[digits.len() - 4..]
        .iter()
        .map(|digit| char::from(*digit))
        .collect();
    format!("[•••• {last_four}]")
}

fn mask_otp(value: &str) -> String {
    let digits = value
        .bytes()
        .filter(u8::is_ascii_digit)
        .count()
        .clamp(4, 12);
    format!("[{}]", BULLET.repeat(digits))
}

/// Replace every sensitive span in text with its mask.
///
/// Everything outside the spans is kept byte-for-byte. Spans are applied left
/// to right; a span that is out of range, not on a UTF-8 character boundary,
/// empty, or overlapping an already-applied span is skipped, so a stale
/// report can never panic or corrupt the text. Spans from [classify] are
/// always valid and non-overlapping, so none are skipped for them.
pub fn apply_masks(text: &str, report: &SensitivityReport) -> String {
    let mut spans: Vec<&SensitiveSpan> = report
        .spans
        .iter()
        .filter(|span| {
            span.start < span.end
                && span.end <= text.len()
                && text.is_char_boundary(span.start)
                && text.is_char_boundary(span.end)
        })
        .collect();
    // Earlier spans first; for equal starts, the wider span wins and swallows
    // the overlapping narrower one.
    spans.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| right.end.cmp(&left.end))
    });

    let mut masked = String::with_capacity(text.len());
    let mut cursor = 0;
    for span in spans {
        if span.start < cursor {
            continue;
        }
        masked.push_str(&text[cursor..span.start]);
        masked.push_str(&mask_kind(&text[span.start..span.end], span.kind));
        cursor = span.end;
    }
    masked.push_str(&text[cursor..]);
    masked
}
