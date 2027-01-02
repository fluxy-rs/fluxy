//! Banking identifiers: ISO 13616 IBAN detection and the issuer-prefix rule
//! that extends payment-card detection to 12 digits.
//!
//! An IBAN candidate starts with a two-letter country code and two check
//! digits. The country code selects the exact total length from the registry
//! table below, so a partial or contiguous over-long alphanumeric string is
//! rejected instead of being truncated. A grouped value can still match its
//! valid-length prefix when the next group is separated by a space (for example
//! an IBAN followed by an amount); that keeps the real IBAN maskable. Single
//! spaces between alphanumeric characters are ignored while matching (the
//! printed four-character grouping is the common case), and the matched range,
//! spaces included, is the masked span.
//! Validation uppercases the value, moves the first four characters to the
//! end, maps A=10..Z=35, and requires mod 97 == 1.
//!
//! A candidate must not be preceded or followed by an alphanumeric or `_`
//! byte, so an IBAN embedded in a longer token is never matched from the
//! middle. Lowercase input is accepted and checksummed in uppercase.

use crate::context::has_context;
use crate::select::Candidate;
use crate::types::SensitivityKind;

/// ISO 13616 IBAN registry: country code and total normalized length.
///
/// Sorted by country code for binary search. It covers all SEPA members and
/// the major IBAN jurisdictions in the SWIFT registry; an unknown country
/// code is never matched.
const IBAN_LENGTHS: &[(&str, usize)] = &[
    ("AD", 24),
    ("AE", 23),
    ("AL", 28),
    ("AT", 20),
    ("AZ", 28),
    ("BA", 20),
    ("BE", 16),
    ("BG", 22),
    ("BH", 22),
    ("BI", 27),
    ("BR", 29),
    ("BY", 28),
    ("CH", 21),
    ("CR", 22),
    ("CY", 28),
    ("CZ", 24),
    ("DE", 22),
    ("DJ", 27),
    ("DK", 18),
    ("DO", 28),
    ("EE", 20),
    ("EG", 29),
    ("ES", 24),
    ("FI", 18),
    ("FK", 18),
    ("FO", 18),
    ("FR", 27),
    ("GB", 22),
    ("GE", 22),
    ("GI", 23),
    ("GL", 18),
    ("GR", 27),
    ("GT", 28),
    ("HN", 28),
    ("HR", 21),
    ("HU", 28),
    ("IE", 22),
    ("IL", 23),
    ("IQ", 23),
    ("IS", 26),
    ("IT", 27),
    ("JO", 30),
    ("KW", 30),
    ("KZ", 20),
    ("LB", 28),
    ("LC", 32),
    ("LI", 21),
    ("LT", 20),
    ("LU", 20),
    ("LV", 21),
    ("LY", 25),
    ("MC", 27),
    ("MD", 24),
    ("ME", 22),
    ("MK", 19),
    ("MN", 20),
    ("MR", 27),
    ("MT", 31),
    ("MU", 30),
    ("NI", 28),
    ("NL", 18),
    ("NO", 15),
    ("OM", 23),
    ("PK", 24),
    ("PL", 28),
    ("PS", 29),
    ("PT", 25),
    ("QA", 29),
    ("RO", 24),
    ("RS", 22),
    ("RU", 33),
    ("SA", 24),
    ("SC", 31),
    ("SD", 18),
    ("SE", 24),
    ("SI", 19),
    ("SK", 24),
    ("SM", 27),
    ("SO", 23),
    ("ST", 25),
    ("SV", 28),
    ("TL", 23),
    ("TN", 24),
    ("TR", 26),
    ("UA", 29),
    ("VA", 22),
    ("VG", 24),
    ("XK", 20),
    ("YE", 30),
];

/// Total normalized length for a known IBAN country code.
fn iban_length(country: &[u8; 2]) -> Option<usize> {
    IBAN_LENGTHS
        .binary_search_by(|(code, _)| code.as_bytes().cmp(country.as_slice()))
        .ok()
        .map(|index| IBAN_LENGTHS[index].1)
}

/// Whether `start..start+4` looks like `CCdd`: two ASCII letters and two
/// digits. The caller guarantees four bytes are available.
fn is_iban_prefix(bytes: &[u8], start: usize) -> bool {
    bytes[start].is_ascii_alphabetic()
        && bytes[start + 1].is_ascii_alphabetic()
        && bytes[start + 2].is_ascii_digit()
        && bytes[start + 3].is_ascii_digit()
}

fn preceded_by_token_byte(bytes: &[u8], at: usize) -> bool {
    at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_')
}

fn followed_by_token_byte(bytes: &[u8], at: usize) -> bool {
    bytes
        .get(at)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

/// Consume the exact number of alphanumeric characters an IBAN of `length`
/// needs, skipping single spaces between characters. Returns the end offset
/// in the original text (including the skipped spaces).
fn scan_iban_end(bytes: &[u8], start: usize, length: usize) -> Option<usize> {
    let mut count = 4usize;
    let mut cursor = start + 4;
    while count < length {
        let byte = *bytes.get(cursor)?;
        if byte.is_ascii_alphanumeric() {
            count += 1;
            cursor += 1;
        } else if byte == b' ' && bytes.get(cursor + 1).is_some_and(u8::is_ascii_alphanumeric) {
            cursor += 1;
        } else {
            return None;
        }
    }
    Some(cursor)
}

/// Candidate IBAN spans in `text`, sorted by start.
pub(crate) fn iban_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    for start in 0..bytes.len().saturating_sub(3) {
        if !is_iban_prefix(bytes, start) || preceded_by_token_byte(bytes, start) {
            continue;
        }
        let country = [
            bytes[start].to_ascii_uppercase(),
            bytes[start + 1].to_ascii_uppercase(),
        ];
        let Some(length) = iban_length(&country) else {
            continue;
        };
        let Some(end) = scan_iban_end(bytes, start, length) else {
            continue;
        };
        if followed_by_token_byte(bytes, end) {
            continue;
        }
        if is_valid_iban(&text[start..end]) {
            candidates.push(Candidate::new(start, end, SensitivityKind::Iban));
        }
    }
    candidates
}

/// Validate one IBAN value: known country length, ASCII letters/digits only,
/// optional spaces ignored, and ISO 7064 mod 97 == 1.
pub(crate) fn is_valid_iban(value: &str) -> bool {
    let mut normalized = Vec::with_capacity(value.len());
    for byte in value.bytes() {
        if byte == b' ' {
            continue;
        }
        if !byte.is_ascii_alphanumeric() {
            return false;
        }
        normalized.push(byte.to_ascii_uppercase());
    }
    if normalized.len() < 4 || !normalized[..2].iter().all(u8::is_ascii_uppercase) {
        return false;
    }
    if !normalized[2..4].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let country = [normalized[0], normalized[1]];
    if iban_length(&country) != Some(normalized.len()) {
        return false;
    }
    let mut remainder = 0u32;
    for &byte in normalized[4..].iter().chain(&normalized[..4]) {
        if byte.is_ascii_digit() {
            remainder = (remainder * 10 + u32::from(byte - b'0')) % 97;
        } else {
            let value = u32::from(byte - b'A') + 10;
            remainder = (remainder * 100 + value) % 97;
        }
    }
    remainder == 1
}

/// Whether a 12-digit card number starts with a known Maestro/issuer prefix.
///
/// Twelve-digit card numbers are accepted only for these prefixes (50 and
/// 56-69); longer cards keep the general 13..=19 Luhn rule.
pub(crate) fn is_maestro_prefix(digits: &[u8]) -> bool {
    let (Some(&first), Some(&second)) = (digits.first(), digits.get(1)) else {
        return false;
    };
    let prefix = u32::from(first) * 10 + u32::from(second);
    prefix == 50 || (56..=69).contains(&prefix)
}

/// Whether a 12-digit card is printed in the 4-4-4 grouping.
///
/// Contiguous 12-digit values collide with international phone numbers (country
/// codes 50, 56-69 are inside the Maestro prefix range), so a contiguous value
/// additionally needs nearby card/Maestro context.
pub(crate) fn is_grouped_4_4_4(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 14
        && matches!(bytes[4], b' ' | b'-')
        && matches!(bytes[9], b' ' | b'-')
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..9].iter().all(u8::is_ascii_digit)
        && bytes[10..].iter().all(u8::is_ascii_digit)
}

/// Nearby payment-card wording for a contiguous 12-digit card number.
///
/// ASCII words are whole-word matched; Chinese labels are substring matched.
pub(crate) fn has_card_context(text: &str, start: usize, end: usize) -> bool {
    has_context(
        text,
        start,
        end,
        &["card", "cards", "mastercard", "maestro", "debit", "credit"],
        &["银行卡", "卡号", "信用卡", "借记卡"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iban_table_is_sorted_unique_and_has_common_countries() {
        for pair in IBAN_LENGTHS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{} then {}", pair[0].0, pair[1].0);
        }
        for (code, expected) in [
            ("DE", 22),
            ("GB", 22),
            ("FR", 27),
            ("ES", 24),
            ("IT", 27),
            ("NL", 18),
            ("BE", 16),
            ("CH", 21),
            ("NO", 15),
            ("AE", 23),
            ("BR", 29),
            ("HN", 28),
        ] {
            assert_eq!(
                iban_length(&code.as_bytes().try_into().unwrap()),
                Some(expected)
            );
        }
        assert_eq!(iban_length(b"ZZ"), None);
    }

    #[test]
    fn known_valid_ibans_pass_and_bad_checksums_fail() {
        for value in [
            "DE89370400440532013000",
            "GB29NWBK60161331926819",
            "FR7630006000011234567890189",
            "nl91abna0417164300",
            "ES91 2100 0418 4502 0005 1332",
        ] {
            assert!(is_valid_iban(value), "{value}");
        }
        for value in [
            "DE89370400440532013001",
            "GB28NWBK60161331926819",
            "DE8937040044053201300",
            "DE893704004405320130000",
            "ZZ89370400440532013000",
            "DE89-3704-0044-0532-0130-00",
            "",
            "DE",
        ] {
            assert!(!is_valid_iban(value), "{value}");
        }
    }

    #[test]
    fn maestro_prefix_covers_50_and_56_through_69() {
        for prefix in [50u8, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69] {
            assert!(is_maestro_prefix(&[prefix / 10, prefix % 10, 0]));
        }
        for prefix in [40u8, 49, 51, 55, 70, 99] {
            assert!(!is_maestro_prefix(&[prefix / 10, prefix % 10, 0]));
        }
        assert!(!is_maestro_prefix(&[]));
        assert!(!is_maestro_prefix(&[5]));
    }
}
