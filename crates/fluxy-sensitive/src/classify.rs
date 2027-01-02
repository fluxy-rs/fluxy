//! Built-in detection rules and report assembly.
//!
//! Every rule returns candidate spans in candidate-priority order. A rule's
//! candidates are filtered against the spans already selected by `select.rs`,
//! which is what makes a specific mask win over a generic one (an API key
//! assigned to API_KEY= is one ApiKey span, not an assignment). Custom rules
//! live in `rules.rs` and reuse the same selection; this module exposes
//! [`builtin_spans`] and [`finish_report`] so the rule-aware entry point
//! composes built-in spans, custom spans, and source-marker gaps identically.

use std::sync::LazyLock;

use regex::Regex;

use crate::api_key::{self, ApiKeyRule};
use crate::banking;
use crate::regional_ids;
use crate::scan::ScanIndex;
use crate::select::{Candidate, select};
use crate::types::{SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport};

/// The minimum and maximum OTP length in ASCII digits.
const OTP_MIN_DIGITS: usize = 4;
const OTP_MAX_DIGITS: usize = 8;

/// How many Unicode scalar values on each side of an OTP count as context.
const OTP_CONTEXT_CHARS: usize = 32;

/// Keywords that turn a bare 4-8 digit number into an OTP. All lowercase,
/// because the context window is lowercased before it is searched.
const OTP_KEYWORDS: &[&str] = &[
    "验证码",
    "校验码",
    "动态码",
    "安全码",
    "otp",
    "totp",
    "2fa",
    "code",
    "verification",
    "security code",
    "login code",
    "one-time",
];

/// Checksum weights for the 17 leading digits of a Chinese resident ID.
const CN_ID_WEIGHTS: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];

/// Key-name segments that are secret on their own.
const ASSIGNMENT_KEYWORDS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "apikey",
    "authorization",
    "bearer",
];

/// Key-name segment pairs that are secret together. A bare "key" or "api" is
/// ordinary prose, so those only count next to each other.
const ASSIGNMENT_PAIRS: &[[&str; 2]] = &[
    ["api", "key"],
    ["access", "key"],
    ["private", "key"],
    ["client", "secret"],
];

static PRIVATE_KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"-----BEGIN (?P<begin>PGP PRIVATE KEY BLOCK|(?:RSA |EC |OPENSSH |ENCRYPTED |DSA )?PRIVATE KEY)-----",
        r"|-----END (?P<end>PGP PRIVATE KEY BLOCK|(?:RSA |EC |OPENSSH |ENCRYPTED |DSA )?PRIVATE KEY)-----",
    ))
    .expect("private-key marker pattern compiles")
});

static JWT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"eyJ[A-Za-z0-9_-]{1,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}")
        .expect("JWT pattern compiles")
});

static API_KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
    // Longest prefix first: sk-proj- and sk_live_ must win over sk-.
    Regex::new(concat!(
        r"(?:github_pat_|sk_live_|sk_test_|rk_live_|sk-proj-|sk-ant-|glpat-|",
        r"xox[bpars]-|ya29\.|pypi-|AIza|npm_|gh[pousr]_|AKIA|ASIA|hf_|sk-)",
        r"[A-Za-z0-9_-]+",
    ))
    .expect("API-key pattern compiles")
});

static CREDENTIAL_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    // The host is deliberately narrower than "anything non-space": a greedy
    // host would swallow a second URL that follows without a space. The
    // password, which is the only captured part, may contain ':'.
    // Query and fragment delimiters end the authority: neither userinfo
    // class may run past '?' or '#', or a URL like
    // https://example.com?next=a:b@host would look like embedded credentials.
    Regex::new(concat!(
        r"[A-Za-z][A-Za-z0-9+.-]*://[^\s:/@?#]*:",
        r"(?P<password>[^\s/@?#]+)",
        r"@(?:\[[0-9A-Fa-f:.]+\]|[^\s/:@,;'<>()\[\]{}?#]+)(?::[0-9]+)?",
    ))
    .expect("credential URL pattern compiles")
});

static NATIONAL_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]{17}[0-9Xx]").expect("national ID pattern compiles"));

static DIGITS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+").expect("digit-run pattern compiles"));

static ASSIGNMENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<key>[A-Za-z_][A-Za-z0-9_-]*)[ \t]*(?P<op>:=|[:=])(?P<post>[ \t]*)")
        .expect("assignment pattern compiles")
});

/// Classify clipboard text.
///
/// Rules run in this order: private key, JWT, API key, credential URL, IBAN,
/// Chinese national ID, other regional national IDs (Indian Aadhaar, Brazilian
/// CPF), bank card, OTP, secret assignment. A candidate that overlaps a span
/// already selected by an earlier rule loses the overlapping part to the more
/// specific kind; any uncovered part of the candidate is still masked.
/// National IDs run before bank card so a Luhn-valid 18-digit ID keeps the
/// stronger no-character mask instead of exposing its last four digits, and a
/// 12-digit value that is both a Maestro-shaped card and a valid Aadhaar keeps
/// the ID mask. IBAN runs before bank card as well: an IBAN can contain a long
/// Luhn-valid digit run, and the IBAN rule owns the whole value. The returned
/// spans are sorted by start and never overlap. Every offset is a byte offset
/// on a UTF-8 character boundary.
///
/// This is the built-in detector alone: it is exactly
/// [`crate::classify_with_rules`] with no rules and no source marker, so
/// callers that have custom rules use that entry point instead.
pub fn classify(text: &str) -> SensitivityReport {
    finish_report(builtin_spans(text))
}

/// The spans found by the built-in rules alone, sorted by start and
/// non-overlapping.
pub(crate) fn builtin_spans(text: &str) -> Vec<SensitiveSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    for candidates in [
        private_key_candidates(text),
        jwt_candidates(text),
        api_key_candidates(text),
        credential_url_candidates(text),
        banking::iban_candidates(text),
        national_id_candidates(text),
        regional_ids::regional_id_candidates(text),
        bank_card_candidates(text),
        otp_candidates(text),
        secret_assignment_candidates(text),
    ] {
        select(candidates, &mut spans);
    }
    spans.sort_unstable_by_key(|span| span.start);
    spans
}

/// Build a report from non-overlapping spans.
///
/// Spans are sorted by start first; kinds are listed in order of first
/// appearance and the level is the highest severity among the spans.
pub(crate) fn finish_report(mut spans: Vec<SensitiveSpan>) -> SensitivityReport {
    spans.sort_unstable_by_key(|span| span.start);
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

pub(crate) fn level_for(kind: SensitivityKind) -> SensitivityLevel {
    match kind {
        SensitivityKind::Password
        | SensitivityKind::ApiKey
        | SensitivityKind::PrivateKey
        | SensitivityKind::Jwt
        | SensitivityKind::CredentialUrl
        | SensitivityKind::SecretAssignment
        | SensitivityKind::Custom
        | SensitivityKind::Other
        | SensitivityKind::HighEntropy => SensitivityLevel::Secret,
        SensitivityKind::BankCard | SensitivityKind::NationalId | SensitivityKind::Iban => {
            SensitivityLevel::Personal
        }
        SensitivityKind::Otp => SensitivityLevel::Ephemeral,
        SensitivityKind::Unspecified => SensitivityLevel::Normal,
    }
}

/// Severity rank: Secret > Personal > Ephemeral > Normal.
pub(crate) fn severity(level: SensitivityLevel) -> u8 {
    match level {
        SensitivityLevel::Unspecified | SensitivityLevel::Normal => 0,
        SensitivityLevel::Ephemeral => 1,
        SensitivityLevel::Personal => 2,
        SensitivityLevel::Secret => 3,
    }
}

// ---------------------------------------------------------------------------
// Small byte-boundary helpers
// ---------------------------------------------------------------------------

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Characters that continue a key identifier. A leading '-' is not one: CLI
/// flags such as --password=... and -Password=... start with a hyphen, and the
/// regex must be allowed to match the name after it.
fn is_key_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn byte_before(text: &str, at: usize) -> Option<u8> {
    at.checked_sub(1)
        .and_then(|index| text.as_bytes().get(index).copied())
}

fn byte_at(text: &str, at: usize) -> Option<u8> {
    text.as_bytes().get(at).copied()
}

/// Previous byte is an API-key / JWT token character.
fn preceded_by_token(text: &str, at: usize) -> bool {
    byte_before(text, at).is_some_and(is_ident_byte)
}

/// Next byte is an API-key / JWT token character.
fn followed_by_token(text: &str, at: usize) -> bool {
    byte_at(text, at).is_some_and(is_ident_byte)
}

fn preceded_by_alnum(text: &str, at: usize) -> bool {
    byte_before(text, at).is_some_and(|byte| byte.is_ascii_alphanumeric())
}

fn followed_by_alnum(text: &str, at: usize) -> bool {
    byte_at(text, at).is_some_and(|byte| byte.is_ascii_alphanumeric())
}

fn first_n_chars(text: &str, count: usize) -> &str {
    match text.char_indices().nth(count) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

fn last_n_chars(text: &str, count: usize) -> &str {
    if count == 0 {
        return "";
    }
    match text.char_indices().rev().nth(count - 1) {
        Some((index, _)) => &text[index..],
        None => text,
    }
}

// ---------------------------------------------------------------------------
// Private key blocks
// ---------------------------------------------------------------------------

fn private_key_candidates(text: &str) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let mut open: Option<(&str, usize)> = None;

    for captures in PRIVATE_KEY_RE.captures_iter(text) {
        let Some(marker) = captures.get(0) else {
            continue;
        };
        if let Some(label) = captures.name("begin") {
            // A second BEGIN before any END means the earlier header never
            // closed. Mask that earlier block up to the new header rather than
            // overwriting it and leaving its body readable; blocks do not
            // nest, so the latest header owns the next matching END.
            if let Some((_, previous_start)) = open {
                candidates.push(Candidate::new(
                    previous_start,
                    marker.start(),
                    SensitivityKind::PrivateKey,
                ));
            }
            open = Some((label.as_str(), marker.start()));
        } else if let Some(label) = captures.name("end")
            && let Some((open_label, start)) = open
            && open_label == label.as_str()
        {
            candidates.push(Candidate::new(
                start,
                marker.end(),
                SensitivityKind::PrivateKey,
            ));
            open = None;
        }
    }
    // A BEGIN without its matching END is still a private key (for example a
    // paste that was cut off). Mask from the header to the end rather than
    // letting the body through in plain text.
    if let Some((_, start)) = open {
        candidates.push(Candidate::new(
            start,
            text.len(),
            SensitivityKind::PrivateKey,
        ));
    }

    candidates
}

// ---------------------------------------------------------------------------
// JWTs
// ---------------------------------------------------------------------------

fn jwt_candidates(text: &str) -> Vec<Candidate> {
    JWT_RE
        .find_iter(text)
        .filter(|found| {
            !preceded_by_token(text, found.start())
                && !followed_by_token(text, found.end())
                && !continues_with_segment(text, found.end())
        })
        .map(|found| Candidate::new(found.start(), found.end(), SensitivityKind::Jwt))
        .collect()
}

/// A fourth .segment means the token is not the three-part JWT we think it
/// is; matching only the prefix would leave the rest exposed.
fn continues_with_segment(text: &str, end: usize) -> bool {
    byte_at(text, end) == Some(b'.') && byte_at(text, end + 1).is_some_and(is_ident_byte)
}

// ---------------------------------------------------------------------------
// API keys with known prefixes
// ---------------------------------------------------------------------------

fn api_key_candidates(text: &str) -> Vec<Candidate> {
    API_KEY_RE
        .find_iter(text)
        .filter(|found| {
            !preceded_by_token(text, found.start())
                && !followed_by_token(text, found.end())
                && api_key_is_valid(found.as_str())
        })
        .map(|found| Candidate::new(found.start(), found.end(), SensitivityKind::ApiKey))
        .collect()
}

fn api_key_is_valid(value: &str) -> bool {
    let Some((prefix, rule)) = api_key::find(value) else {
        return false;
    };
    let rest = &value[prefix.len()..];
    match rule {
        ApiKeyRule::AtLeast(minimum) => rest.len() >= minimum && rest.bytes().all(is_ident_byte),
        ApiKeyRule::ExactAlnum(length) => {
            rest.len() == length && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
        }
    }
}

// ---------------------------------------------------------------------------
// Credential URLs
// ---------------------------------------------------------------------------

fn credential_url_candidates(text: &str) -> Vec<Candidate> {
    CREDENTIAL_URL_RE
        .captures_iter(text)
        .filter_map(|captures| captures.name("password"))
        .map(|password| {
            Candidate::new(
                password.start(),
                password.end(),
                SensitivityKind::CredentialUrl,
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Bank cards
// ---------------------------------------------------------------------------

/// Payment card candidates.
///
/// Cards of 13..=19 digits pass with Luhn (covering Visa, Mastercard, Amex,
/// Discover, JCB, UnionPay, and similar issuers). A 12-digit value is accepted
/// only with a known Maestro/issuer prefix (50 or 56..=69) and Luhn, and — to
/// avoid international phone numbers such as +57/+58/+60 — either printed in
/// 4-4-4 groups or accompanied by nearby card/Maestro wording. Single spaces or
/// hyphens between digits are allowed and included in the span.
fn bank_card_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    let mut index = 0;

    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }

        // Consume one maximal digit run, including single spaces or hyphens
        // that sit between digits. Anything that breaks the run (a double
        // delimiter, a letter, a punctuation mark) ends the candidate; a
        // valid card inside a longer run is not considered separately.
        let start = index;
        let mut digits = Vec::with_capacity(19);
        let mut cursor = start;
        loop {
            while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
                digits.push(bytes[cursor] - b'0');
                cursor += 1;
            }
            let continues = cursor + 1 < bytes.len()
                && matches!(bytes[cursor], b' ' | b'-')
                && bytes[cursor + 1].is_ascii_digit();
            if !continues {
                break;
            }
            cursor += 1;
        }
        let end = cursor;

        let bounded = !preceded_by_alnum(text, start) && !followed_by_alnum(text, end);
        let raw = &text[start..end];
        let twelve_digit_card = digits.len() == 12
            && banking::is_maestro_prefix(&digits)
            && (banking::is_grouped_4_4_4(raw) || banking::has_card_context(text, start, end));
        let valid_length = (13..=19).contains(&digits.len()) || twelve_digit_card;
        if bounded && valid_length && luhn_valid(&digits) {
            candidates.push(Candidate::new(start, end, SensitivityKind::BankCard));
        }
        index = end;
    }

    candidates
}

/// Luhn check over decimal digits (0..=9).
fn luhn_valid(digits: &[u8]) -> bool {
    let mut sum = 0u32;
    for (position, digit) in digits.iter().rev().enumerate() {
        let mut value = u32::from(*digit);
        if position % 2 == 1 {
            value *= 2;
            if value > 9 {
                value -= 9;
            }
        }
        sum += value;
    }
    sum.is_multiple_of(10)
}

// ---------------------------------------------------------------------------
// Chinese resident identity numbers
// ---------------------------------------------------------------------------

fn national_id_candidates(text: &str) -> Vec<Candidate> {
    NATIONAL_ID_RE
        .find_iter(text)
        .filter(|found| {
            !preceded_by_alnum(text, found.start())
                && !followed_by_alnum(text, found.end())
                && is_valid_national_id(found.as_str())
        })
        .map(|found| Candidate::new(found.start(), found.end(), SensitivityKind::NationalId))
        .collect()
}

fn is_valid_national_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 18 || !bytes[..17].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if !matches!(bytes[17], b'0'..=b'9' | b'X' | b'x') {
        return false;
    }
    if !valid_province(&value[..2]) || !valid_birth_date(&value[6..14]) {
        return false;
    }

    let sum: u32 = bytes[..17]
        .iter()
        .zip(CN_ID_WEIGHTS.iter())
        .map(|(byte, weight)| u32::from(byte - b'0') * weight)
        .sum();
    let expected = b"10X98765432"[(sum % 11) as usize];
    bytes[17].to_ascii_uppercase() == expected
}

fn valid_province(code: &str) -> bool {
    let bytes = code.as_bytes();
    if bytes.len() != 2 || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let code = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
    matches!(
        code,
        11..=15 | 21..=23 | 31..=37 | 41..=46 | 50..=54 | 61..=65 | 71 | 81 | 82
    )
}

fn valid_birth_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 8 || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let number = |start: usize, end: usize| -> u32 {
        bytes[start..end]
            .iter()
            .fold(0, |acc, byte| acc * 10 + u32::from(byte - b'0'))
    };
    let year = number(0, 4);
    let month = number(4, 6);
    let day = number(6, 8);
    if !(1900..=2099).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day <= days_in_month
}

// ---------------------------------------------------------------------------
// OTPs with context
// ---------------------------------------------------------------------------

fn otp_candidates(text: &str) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for run in DIGITS_RE.find_iter(text) {
        let length = run.end() - run.start();
        if !(OTP_MIN_DIGITS..=OTP_MAX_DIGITS).contains(&length) {
            continue;
        }
        // Adjacent letters make this part of an identifier (abc123456);
        // adjacent digits make it a longer number; neither is an OTP. CJK
        // text is not an ASCII alphanumeric, so 验证码123456 still qualifies.
        if preceded_by_alnum(text, run.start()) || followed_by_alnum(text, run.end()) {
            continue;
        }
        let before = last_n_chars(&text[..run.start()], OTP_CONTEXT_CHARS).to_ascii_lowercase();
        let after = first_n_chars(&text[run.end()..], OTP_CONTEXT_CHARS).to_ascii_lowercase();
        if window_has_keyword(&before) || window_has_keyword(&after) {
            candidates.push(Candidate::new(run.start(), run.end(), SensitivityKind::Otp));
        }
    }
    candidates
}

/// Search a lowercased context window for a keyword.
///
/// ASCII keywords need non-alphanumeric neighbours so that "barcode 123456"
/// does not read as "code". CJK keywords are found as substrings.
fn window_has_keyword(window: &str) -> bool {
    OTP_KEYWORDS.iter().any(|keyword| {
        if !keyword.is_ascii() {
            return window.contains(keyword);
        }
        window.match_indices(keyword).any(|(index, _)| {
            let before = window[..index].chars().next_back();
            let after = window[index + keyword.len()..].chars().next();
            !before.is_some_and(|ch| ch.is_ascii_alphanumeric())
                && !after.is_some_and(|ch| ch.is_ascii_alphanumeric())
        })
    })
}

// ---------------------------------------------------------------------------
// Secret assignments
// ---------------------------------------------------------------------------

fn secret_assignment_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let index = ScanIndex::new(text);
    let mut candidates = Vec::new();
    // Keys inside a placeholder value are template syntax, not assignments.
    let mut ignore_before = 0usize;
    // The last unquoted value token we scanned. Repeated matches inside the
    // same token (for example "a=a=a=...") share its end, so scanning stays
    // linear instead of walking the rest of the token once per match.
    let mut cached_unquoted: Option<CachedUnquoted> = None;

    for captures in ASSIGNMENT_RE.captures_iter(text) {
        let Some(key) = captures.name("key") else {
            continue;
        };
        if key.start() < ignore_before {
            continue;
        }
        // The identifier starts here; a digit, letter, '_' or '-' before it
        // would mean the regex started in the middle of a longer name.
        if key.start() > 0 && is_key_name_byte(bytes[key.start() - 1]) {
            continue;
        }
        let Some(operator) = captures.name("op") else {
            continue;
        };
        // password == x and password => x are comparisons, not assignments;
        // a real value does not start with '=' or '>'.
        if matches!(byte_at(text, operator.end()), Some(b'=') | Some(b'>')) {
            continue;
        }
        let Some(operator_and_spacing) = captures.get(0) else {
            continue;
        };
        let value_start = operator_and_spacing.end();
        if let Some(cached) = cached_unquoted
            && cached.whole_token
            && value_start >= cached.start
            && value_start < cached.end
        {
            let nested = &text[value_start..cached.end];
            // An auth scheme can extend past the token (the credential follows
            // a space), so parse that case afresh.
            if auth_prefix(&text[value_start..]).is_none() {
                if is_placeholder(nested) {
                    match placeholder_extent(text, value_start, cached.end) {
                        Some(until) => ignore_before = ignore_before.max(until),
                        None => {
                            // Unclosed template: fail closed to the end of the
                            // line, as a fresh parse would, and remember whether
                            // that range is still a whole token.
                            let end = index.line_end(value_start, text.len());
                            remember_cached_unquoted(
                                &mut cached_unquoted,
                                text,
                                &index,
                                value_start,
                                end,
                            );
                            push_assignment_candidate(
                                &mut candidates,
                                key.as_str(),
                                value_start,
                                end,
                            );
                        }
                    }
                } else {
                    push_assignment_candidate(
                        &mut candidates,
                        key.as_str(),
                        value_start,
                        cached.end,
                    );
                }
                continue;
            }
        }
        // The value is scanned even for an ordinary key: a placeholder value
        // such as ${PASSWORD:-default} belongs to the template, whatever
        // the key is called.
        match assignment_value(text, value_start, &index) {
            ValueScan::Skip(until) => ignore_before = ignore_before.max(until),
            ValueScan::Mask(start, end) => {
                if start == value_start && end > value_start {
                    remember_cached_unquoted(&mut cached_unquoted, text, &index, value_start, end);
                }
                push_assignment_candidate(&mut candidates, key.as_str(), start, end);
            }
            ValueScan::Nothing => {}
        }
    }

    candidates
}

/// End of the last unquoted value token scanned, reused by later matches that
/// start inside it.
#[derive(Clone, Copy)]
struct CachedUnquoted {
    start: usize,
    end: usize,
    /// True when end is the end of one unquoted token, not the end of a line
    /// reached by fail-closed masking of an unclosed template. Only a real
    /// token boundary lets a nested match trust its suffix as one value.
    whole_token: bool,
}

/// Remember an unquoted value range and whether its end is a token boundary.
fn remember_cached_unquoted(
    cached: &mut Option<CachedUnquoted>,
    text: &str,
    index: &ScanIndex,
    value_start: usize,
    end: usize,
) {
    let whole_token = end == index.token_end(value_start, text.len());
    *cached = Some(CachedUnquoted {
        start: value_start,
        end,
        whole_token,
    });
}

/// Add a secret-assignment span for a sensitive key, ignoring empty ranges.
fn push_assignment_candidate(candidates: &mut Vec<Candidate>, key: &str, start: usize, end: usize) {
    if end > start && sensitive_key(key) {
        candidates.push(Candidate::new(
            start,
            end,
            SensitivityKind::SecretAssignment,
        ));
    }
}

/// Whether a key name looks like it holds a secret.
///
/// Names are split on '_' and '-'. A segment such as password, token, or
/// authorization is enough on its own; api/key, access/key, private/key, and
/// client/secret count only as adjacent pairs, so monkey, keyboard,
/// "key: value", and "api: /v1/users" stay untouched.
fn sensitive_key(key: &str) -> bool {
    let segments = key_segments(key);
    if segments
        .iter()
        .any(|segment| ASSIGNMENT_KEYWORDS.contains(&segment.as_str()))
    {
        return true;
    }
    segments.windows(2).any(|pair| {
        ASSIGNMENT_PAIRS
            .iter()
            .any(|wanted| wanted[0] == pair[0].as_str() && wanted[1] == pair[1].as_str())
    })
}

/// Split a key name into lower-case words. Underscores, hyphens and camelCase
/// boundaries separate words, so OPENAI_API_KEY, accessToken, privateKey and
/// APIKey all produce the segments the keyword tables expect. Acronym runs
/// split before their last capital when a word follows (APIKey -> api, key).
fn key_segments(key: &str) -> Vec<String> {
    let chars: Vec<char> = key.chars().collect();
    let mut segments = Vec::new();
    let mut current = String::new();
    for (index, character) in chars.iter().copied().enumerate() {
        if character == '_' || character == '-' {
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current).to_ascii_lowercase());
            }
            continue;
        }
        let previous = index.checked_sub(1).map(|at| chars[at]);
        let next = chars.get(index + 1).copied();
        let boundary = previous.is_some_and(|before| {
            (before.is_ascii_lowercase() || before.is_ascii_digit())
                && character.is_ascii_uppercase()
        }) || previous.is_some_and(|before| {
            before.is_ascii_uppercase()
                && character.is_ascii_uppercase()
                && next.is_some_and(|after| after.is_ascii_lowercase())
        });
        if boundary && !current.is_empty() {
            segments.push(std::mem::take(&mut current).to_ascii_lowercase());
        }
        current.push(character);
    }
    if !current.is_empty() {
        segments.push(current.to_ascii_lowercase());
    }
    segments
}

/// Where the credentials after an authentication scheme start, if the value
/// uses one. Bearer and Basic are kept visible; only what follows is masked.
/// NoToken means the scheme word stands alone, so there is nothing to hide
/// (and masking the word "Bearer" would be wrong).
enum AuthPrefix {
    Credentials(usize),
    NoToken,
}

fn auth_prefix(rest: &str) -> Option<AuthPrefix> {
    for scheme in ["bearer", "basic"] {
        let Some(head) = rest.get(..scheme.len()) else {
            continue;
        };
        if !head.eq_ignore_ascii_case(scheme) {
            continue;
        }
        let after = &rest[scheme.len()..];
        if after.is_empty() || after.starts_with('\n') || after.starts_with('\r') {
            return Some(AuthPrefix::NoToken);
        }
        let Some(first) = after.chars().next() else {
            return Some(AuthPrefix::NoToken);
        };
        if first != ' ' && first != '\t' {
            // Part of a longer word, e.g. "BearerToken".
            continue;
        }
        let trimmed = after.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed.starts_with('\n') || trimmed.starts_with('\r') {
            return Some(AuthPrefix::NoToken);
        }
        return Some(AuthPrefix::Credentials(
            scheme.len() + after.len() - trimmed.len(),
        ));
    }
    None
}

/// Whether a value is a placeholder rather than a real secret: empty, an
/// angle-bracket / dollar-brace / double-brace / $VAR / percent-wrapped
/// template, or one of the words null, true, false.
fn is_placeholder(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.eq_ignore_ascii_case("null")
        || trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("false")
    {
        return true;
    }
    if trimmed.starts_with('<') || trimmed.starts_with("${") || trimmed.starts_with("{{") {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix('$') {
        let mut chars = rest.chars();
        if let Some(first) = chars.next()
            && (first.is_ascii_alphabetic() || first == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return true;
        }
    }
    trimmed.len() >= 2 && trimmed.starts_with('%') && trimmed.ends_with('%')
}

/// Whether a placeholder that starts with a delimited template prefix also
/// carries its closing delimiter. Plain $VAR and %VAR% forms are always
/// complete; <, `${ and {{ must close, or the value is masked instead.
fn placeholder_text_is_closed(value: &str) -> bool {
    let trimmed = value.trim();
    for (open, close) in [("{{", "}}"), ("${", "}"), ("<", ">")] {
        if let Some(rest) = trimmed.strip_prefix(open) {
            return rest.contains(close);
        }
    }
    true
}

/// Find the closing quote, honouring backslash escapes, without ever landing
/// inside a multi-byte character.
fn closing_quote(text: &str, from: usize, quote: u8) -> Option<usize> {
    let mut index = from;
    while index < text.len() {
        let rest = &text[index..];
        let ch = rest.chars().next()?;
        if ch == '\\' {
            index += 1;
            if index < text.len() {
                index += text[index..].chars().next()?.len_utf8();
            }
            continue;
        }
        if ch.is_ascii() && ch as u8 == quote {
            return Some(index);
        }
        index += ch.len_utf8();
    }
    None
}

/// What scanning the value after an assignment operator found.
enum ValueScan {
    /// Mask this content span.
    Mask(usize, usize),
    /// A placeholder or scheme word: mask nothing, and do not look for
    /// assignments inside the value before this byte offset.
    Skip(usize),
    /// No value at all; nothing to do.
    Nothing,
}

/// Extent of a placeholder that starts at start and whose first token ends at
/// token_end. Template forms with closing delimiters extend to the closing
/// delimiter within the same line, so keys inside them are not mistaken for
/// assignments. A complete non-delimited placeholder returns its token end.
/// A delimited template with no closing delimiter inside the bounded window
/// returns None; the caller masks the rest of the line to fail closed instead
/// of letting an unclosed template hide a real secret from the scan.
fn placeholder_extent(text: &str, start: usize, token_end: usize) -> Option<usize> {
    let token = &text[start..token_end];
    let closing = if token.starts_with("{{") {
        Some("}}")
    } else if token.starts_with("${") {
        Some("}")
    } else if token.starts_with('<') {
        Some(">")
    } else {
        None
    };
    let Some(closing) = closing else {
        return Some(token_end);
    };
    if token.ends_with(closing) {
        return Some(token_end);
    }
    // Bounding the window keeps scanning linear on malformed input.
    let stop = bounded_line_end(text, token_end, PLACEHOLDER_SCAN_LIMIT);
    text[token_end..stop]
        .find(closing)
        .map(|offset| token_end + offset + closing.len())
}

/// How far past a value token we look for a template's closing delimiter.
const PLACEHOLDER_SCAN_LIMIT: usize = 512;

/// First newline at or after from, capped at limit bytes (and at the end of
/// the text). Bounding the window keeps scanning linear on malformed input.
fn bounded_line_end(text: &str, from: usize, limit: usize) -> usize {
    let mut stop = from.saturating_add(limit).min(text.len());
    // The byte window can end inside a multi-byte character. Round the
    // endpoint down to a character boundary before slicing; otherwise a
    // template-like clipboard value could panic the classifier (and abort a
    // release build) on a perfectly valid UTF-8 string.
    while stop > from && !text.is_char_boundary(stop) {
        stop -= 1;
    }
    match text[from..stop].find('\n') {
        Some(offset) => from + offset,
        None => stop,
    }
}

/// Parse the value after key= or key:. The masked span is the inner part of a
/// quoted string, the token after Bearer / Basic, or the unquoted token. An
/// empty value, a placeholder, or a scheme with no token masks nothing.
fn assignment_value(text: &str, start: usize, index: &ScanIndex) -> ValueScan {
    #[cfg(test)]
    crate::work::bump_assignment_value_calls();
    let Some(first) = byte_at(text, start) else {
        return ValueScan::Nothing;
    };
    if first == b'\n' || first == b'\r' {
        return ValueScan::Nothing;
    }

    if first == b'"' || first == b'\'' {
        let inner_start = start + 1;
        let Some(inner_end) = closing_quote(text, inner_start, first) else {
            // An unterminated quote after a secret key is still a secret being
            // typed or pasted. Mask to the end of the line rather than letting
            // the tail through in plain text.
            let end = index.line_end(start, text.len());
            return if inner_start < end {
                ValueScan::Mask(inner_start, end)
            } else {
                ValueScan::Skip(end)
            };
        };
        let literal_end = inner_end + 1;
        let inner = &text[inner_start..inner_end];
        if is_placeholder(inner) {
            if !placeholder_text_is_closed(inner) {
                return ValueScan::Mask(inner_start, inner_end);
            }
            return ValueScan::Skip(literal_end);
        }
        let lead = inner.len() - inner.trim_start_matches([' ', '\t']).len();
        return match auth_prefix(&inner[lead..]) {
            Some(AuthPrefix::NoToken) => ValueScan::Skip(literal_end),
            Some(AuthPrefix::Credentials(offset)) => {
                let token_start = inner_start + lead + offset;
                let token_end = index.token_end(token_start, inner_end);
                if token_end <= token_start {
                    return ValueScan::Skip(literal_end);
                }
                let token = &text[token_start..token_end];
                if is_placeholder(token) {
                    return if placeholder_text_is_closed(token) {
                        ValueScan::Skip(literal_end)
                    } else {
                        ValueScan::Mask(token_start, token_end)
                    };
                }
                ValueScan::Mask(token_start, token_end)
            }
            None => ValueScan::Mask(inner_start, inner_end),
        };
    }

    match auth_prefix(&text[start..]) {
        Some(AuthPrefix::NoToken) => ValueScan::Skip(index.line_end(start, text.len())),
        Some(AuthPrefix::Credentials(offset)) => {
            let token_start = start + offset;
            let token_end = index.token_end(token_start, text.len());
            if token_end <= token_start {
                return ValueScan::Nothing;
            }
            let token = &text[token_start..token_end];
            if is_placeholder(token) {
                return match placeholder_extent(text, token_start, token_end) {
                    Some(until) => ValueScan::Skip(until),
                    None => ValueScan::Mask(token_start, index.line_end(token_start, text.len())),
                };
            }
            ValueScan::Mask(token_start, token_end)
        }
        None => {
            let end = index.token_end(start, text.len());
            if end <= start {
                return ValueScan::Nothing;
            }
            let value = &text[start..end];
            if is_placeholder(value) {
                return match placeholder_extent(text, start, end) {
                    Some(until) => ValueScan::Skip(until),
                    None => ValueScan::Mask(start, index.line_end(start, text.len())),
                };
            }
            ValueScan::Mask(start, end)
        }
    }
}

#[cfg(test)]
#[path = "classify_tests.rs"]
mod tests;
