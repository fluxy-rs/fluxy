//! Regional national identifiers beyond the Chinese resident ID: Indian
//! Aadhaar and Brazilian CPF.
//!
//! Both produce `NationalId` spans, which are fully hidden. Aadhaar is 12
//! digits with a Verhoeff check digit; the first digit must be 2..=9. The
//! printed 4-4-4 grouping with single spaces or hyphens (`2341 2341 2346`,
//! `2341-2341-2346`) is accepted directly; a contiguous 12-digit value needs
//! nearby `aadhaar`/`aadhar`/`uidai`/`uid` context (or the Hindi `आधार`), because
//! roughly one in ten arbitrary 12-digit numbers passes Verhoeff. CPF is 11
//! digits with two mod-11 check digits. A formatted `NNN.NNN.NNN-NN` value is
//! accepted anywhere; a bare 11-digit value is accepted only when an ASCII word
//! `cpf` appears within 32 characters on either side. Repeated-digit CPFs
//! (111.111.111-11 and the like) are rejected.

use std::sync::LazyLock;

use regex::Regex;

use crate::context::has_context;
use crate::select::Candidate;
use crate::types::SensitivityKind;

/// A formatted Brazilian CPF: `NNN.NNN.NNN-NN`.
static CPF_FORMATTED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[0-9]{3}\.[0-9]{3}\.[0-9]{3}-[0-9]{2}").expect("CPF pattern compiles")
});

/// Maximal contiguous ASCII digit runs, used for the bare CPF form.
static DIGITS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+").expect("digit-run pattern compiles"));

/// Verhoeff multiplication table (dihedral group D5).
const VERHOEFF_D: [[u8; 10]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 2, 3, 4, 0, 6, 7, 8, 9, 5],
    [2, 3, 4, 0, 1, 7, 8, 9, 5, 6],
    [3, 4, 0, 1, 2, 8, 9, 5, 6, 7],
    [4, 0, 1, 2, 3, 9, 5, 6, 7, 8],
    [5, 9, 8, 7, 6, 0, 4, 3, 2, 1],
    [6, 5, 9, 8, 7, 1, 0, 4, 3, 2],
    [7, 6, 5, 9, 8, 2, 1, 0, 4, 3],
    [8, 7, 6, 5, 9, 3, 2, 1, 0, 4],
    [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
];

/// Verhoeff permutation table, indexed by digit position modulo 8.
const VERHOEFF_P: [[u8; 10]; 8] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 5, 7, 6, 2, 8, 3, 0, 9, 4],
    [5, 8, 0, 3, 7, 9, 6, 1, 4, 2],
    [8, 9, 1, 6, 0, 4, 3, 5, 2, 7],
    [9, 4, 5, 3, 1, 2, 6, 8, 7, 0],
    [4, 2, 8, 6, 5, 7, 3, 9, 0, 1],
    [2, 7, 9, 3, 8, 0, 6, 4, 1, 5],
    [7, 0, 4, 6, 9, 1, 3, 2, 5, 8],
];

fn preceded_by_alnum(bytes: &[u8], at: usize) -> bool {
    at > 0 && bytes[at - 1].is_ascii_alphanumeric()
}

fn followed_by_alnum(bytes: &[u8], at: usize) -> bool {
    bytes
        .get(at)
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
}

/// True when a candidate starts immediately after `digit.` or `digit-`, so it
/// is the tail of a longer decimal or hyphenated number rather than a value of
/// its own.
fn joined_number_before(bytes: &[u8], start: usize) -> bool {
    start >= 2 && matches!(bytes[start - 1], b'.' | b'-') && bytes[start - 2].is_ascii_digit()
}

/// True when a candidate is immediately followed by `.` or `-` and another
/// digit, so it is only the head of a longer decimal or hyphenated number.
fn joined_number_after(bytes: &[u8], end: usize) -> bool {
    end + 1 < bytes.len() && matches!(bytes[end], b'.' | b'-') && bytes[end + 1].is_ascii_digit()
}

fn cpf_boundaries_ok(bytes: &[u8], start: usize, end: usize) -> bool {
    !preceded_by_alnum(bytes, start)
        && !followed_by_alnum(bytes, end)
        && !joined_number_before(bytes, start)
        && !joined_number_after(bytes, end)
}

/// Candidate Aadhaar and CPF spans in `text`.
pub(crate) fn regional_id_candidates(text: &str) -> Vec<Candidate> {
    let mut candidates = aadhaar_candidates(text);
    candidates.extend(cpf_candidates(text));
    candidates
}

// ---------------------------------------------------------------------------
// Aadhaar
// ---------------------------------------------------------------------------

fn aadhaar_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() || preceded_by_alnum(bytes, index) {
            index += 1;
            continue;
        }
        if let Some(end) = grouped_aadhaar_end(bytes, index) {
            let bounded = !preceded_by_alnum(bytes, index)
                && !followed_by_alnum(bytes, end)
                && !adjacent_group_before(bytes, index)
                && !adjacent_group_after(bytes, end);
            if bounded
                && is_aadhaar_value(&bytes[index..end])
                && !inside_canonical_uuid(text, index, end)
            {
                candidates.push(Candidate::new(index, end, SensitivityKind::NationalId));
            }
            index = end.max(index + 1);
            continue;
        }
        let end = bytes[index..]
            .iter()
            .position(|byte| !byte.is_ascii_digit())
            .map_or(bytes.len(), |offset| index + offset);
        let bounded = !followed_by_alnum(bytes, end)
            && !joined_number_before(bytes, index)
            && !joined_number_after(bytes, end);
        if bounded
            && end - index == 12
            && is_aadhaar_value(&bytes[index..end])
            && !inside_canonical_uuid(text, index, end)
            && has_aadhaar_context(text, index, end)
        {
            candidates.push(Candidate::new(index, end, SensitivityKind::NationalId));
        }
        index = end.max(index + 1);
    }
    candidates
}

/// End of a 4-4-4 grouped Aadhaar starting at `start`, or None.
fn grouped_aadhaar_end(bytes: &[u8], start: usize) -> Option<usize> {
    let end = start.checked_add(14)?;
    if end > bytes.len()
        || !matches!(bytes[start + 4], b' ' | b'-')
        || !matches!(bytes[start + 9], b' ' | b'-')
    {
        return None;
    }
    for offset in 0..14 {
        if matches!(offset, 4 | 9) {
            continue;
        }
        if !bytes[start + offset].is_ascii_digit() {
            return None;
        }
    }
    Some(end)
}

fn adjacent_group_before(bytes: &[u8], start: usize) -> bool {
    if start < 2
        || !matches!(bytes[start - 1], b' ' | b'-' | b'.')
        || !bytes[start - 2].is_ascii_digit()
    {
        return false;
    }
    let mut run_start = start - 2;
    while run_start > 0 && bytes[run_start - 1].is_ascii_digit() {
        run_start -= 1;
    }
    run_start == 0
        || !(bytes[run_start - 1].is_ascii_alphanumeric() || bytes[run_start - 1] == b'_')
}

fn adjacent_group_after(bytes: &[u8], end: usize) -> bool {
    if end + 1 >= bytes.len()
        || !matches!(bytes[end], b' ' | b'-' | b'.')
        || !bytes[end + 1].is_ascii_digit()
    {
        return false;
    }
    let mut run_end = end + 1;
    while run_end < bytes.len() && bytes[run_end].is_ascii_digit() {
        run_end += 1;
    }
    run_end == bytes.len() || !(bytes[run_end].is_ascii_alphanumeric() || bytes[run_end] == b'_')
}

fn has_aadhaar_context(text: &str, start: usize, end: usize) -> bool {
    has_context(
        text,
        start,
        end,
        &["aadhaar", "aadhaars", "aadhar", "uidai", "uid", "uids"],
        &["आधार"],
    )
}

/// A canonical 8-4-4-4-12 UUID can contain a Verhoeff-valid contiguous tail
/// or a 4-4-4-looking interior; it is an identifier, not an Aadhaar. Reject any
/// candidate that lies wholly inside such a UUID.
fn inside_canonical_uuid(text: &str, start: usize, end: usize) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 36 || start >= end || end - start > 36 {
        return false;
    }
    let first_start = end.saturating_sub(36);
    let last_start = start.min(bytes.len() - 36);
    (first_start..=last_start).any(|uuid_start| {
        start >= uuid_start
            && end <= uuid_start + 36
            && bytes[uuid_start..uuid_start + 36]
                .iter()
                .enumerate()
                .all(|(index, &byte)| {
                    if matches!(index, 8 | 13 | 18 | 23) {
                        byte == b'-'
                    } else {
                        byte.is_ascii_hexdigit()
                    }
                })
    })
}

/// Whether the raw run is a 12-digit Aadhaar in contiguous or 4-4-4 form.
fn is_aadhaar_value(raw: &[u8]) -> bool {
    let grouped = match raw.len() {
        12 if raw.iter().all(u8::is_ascii_digit) => false,
        14 => true,
        _ => return false,
    };
    if grouped && (!matches!(raw[4], b' ' | b'-') || !matches!(raw[9], b' ' | b'-')) {
        return false;
    }
    let mut digits = Vec::with_capacity(12);
    for (index, &byte) in raw.iter().enumerate() {
        if grouped && (index == 4 || index == 9) {
            continue;
        }
        if !byte.is_ascii_digit() {
            return false;
        }
        digits.push(byte - b'0');
    }
    valid_aadhaar(&digits)
}

fn valid_aadhaar(digits: &[u8]) -> bool {
    if digits.len() != 12 || !(2..=9).contains(&digits[0]) {
        return false;
    }
    verhoeff_valid(digits)
}

/// Verhoeff checksum: process digits right to left and require checksum 0.
fn verhoeff_valid(digits: &[u8]) -> bool {
    let mut checksum = 0u8;
    for (position, &digit) in digits.iter().rev().enumerate() {
        let permuted = VERHOEFF_P[position % 8][usize::from(digit)];
        checksum = VERHOEFF_D[usize::from(checksum)][usize::from(permuted)];
    }
    checksum == 0
}

// ---------------------------------------------------------------------------
// Brazilian CPF
// ---------------------------------------------------------------------------

fn cpf_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    for found in CPF_FORMATTED_RE.find_iter(text) {
        if !cpf_boundaries_ok(bytes, found.start(), found.end()) {
            continue;
        }
        let mut digits = Vec::with_capacity(11);
        digits.extend(
            found
                .as_str()
                .bytes()
                .filter(|b| b.is_ascii_digit())
                .map(|b| b - b'0'),
        );
        if valid_cpf(&digits) {
            candidates.push(Candidate::new(
                found.start(),
                found.end(),
                SensitivityKind::NationalId,
            ));
        }
    }
    for found in DIGITS_RE.find_iter(text) {
        if found.end() - found.start() != 11
            || !cpf_boundaries_ok(bytes, found.start(), found.end())
        {
            continue;
        }
        if !has_cpf_context(text, found.start(), found.end()) {
            continue;
        }
        let digits: Vec<u8> = found.as_str().bytes().map(|b| b - b'0').collect();
        if valid_cpf(&digits) {
            candidates.push(Candidate::new(
                found.start(),
                found.end(),
                SensitivityKind::NationalId,
            ));
        }
    }
    candidates
}

fn valid_cpf(digits: &[u8]) -> bool {
    if digits.len() != 11 || digits.iter().all(|&digit| digit == digits[0]) {
        return false;
    }
    let first: u32 = digits[..9]
        .iter()
        .enumerate()
        .map(|(index, &digit)| u32::from(digit) * (10 - index as u32))
        .sum();
    let first_check = cpf_check_digit(first);
    if u32::from(digits[9]) != first_check {
        return false;
    }
    let second: u32 = digits[..10]
        .iter()
        .enumerate()
        .map(|(index, &digit)| u32::from(digit) * (11 - index as u32))
        .sum();
    u32::from(digits[10]) == cpf_check_digit(second)
}

fn cpf_check_digit(sum: u32) -> u32 {
    let remainder = sum % 11;
    if remainder < 2 { 0 } else { 11 - remainder }
}

fn has_cpf_context(text: &str, start: usize, end: usize) -> bool {
    has_context(text, start, end, &["cpf"], &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits(value: &str) -> Vec<u8> {
        value.bytes().map(|byte| byte - b'0').collect()
    }

    #[test]
    fn verhoeff_accepts_valid_aadhaar_and_rejects_bad_check_digits() {
        for value in ["234123412346", "876543210988", "765432109878"] {
            assert!(verhoeff_valid(&digits(value)), "{value}");
        }
        for value in ["234123412341", "234123412340", "876543210981"] {
            assert!(!verhoeff_valid(&digits(value)), "{value}");
        }
    }

    #[test]
    fn aadhaar_requires_leading_digit_two_to_nine_and_twelve_digits() {
        assert!(valid_aadhaar(&digits("234123412346")));
        // Verhoeff-valid, but starts with 1.
        assert!(verhoeff_valid(&digits("123456789010")));
        assert!(!valid_aadhaar(&digits("123456789010")));
        assert!(!valid_aadhaar(&digits("23412341234")));
        assert!(!valid_aadhaar(&digits("2341234123469")));
    }

    #[test]
    fn aadhaar_accepts_contiguous_or_4_4_4_grouped_runs() {
        assert!(is_aadhaar_value(b"234123412346"));
        assert!(is_aadhaar_value(b"2341 2341 2346"));
        assert!(is_aadhaar_value(b"2341-2341-2346"));
        for raw in [
            &b"234 1234 12346"[..],
            &b"23412 3412346"[..],
            &b"2341  2341 2346"[..],
            &b"2341 2341 2346 7"[..],
            &b"1234 5678 9010"[..],
        ] {
            assert!(!is_aadhaar_value(raw), "{:?}", String::from_utf8_lossy(raw));
        }
    }

    #[test]
    fn cpf_check_digits_and_repeated_digits_are_enforced() {
        assert!(valid_cpf(&digits("52998224725")));
        assert!(!valid_cpf(&digits("52998224726")));
        assert!(!valid_cpf(&digits("52998224715")));
        assert!(!valid_cpf(&digits("11111111111")));
        assert!(!valid_cpf(&digits("00000000000")));
        assert!(!valid_cpf(&digits("5299822472")));
    }

    #[test]
    fn cpf_context_is_the_ascii_word_cpf() {
        let number = "52998224725";
        for prefix in ["cpf: ", "my cpf is "] {
            let text = format!("{prefix}{number}");
            assert!(has_cpf_context(
                &text,
                prefix.len(),
                prefix.len() + number.len()
            ));
        }
        for prefix in ["mycpf: ", "cpfs: ", "order "] {
            let text = format!("{prefix}{number}");
            assert!(!has_cpf_context(
                &text,
                prefix.len(),
                prefix.len() + number.len()
            ));
        }
    }
}
