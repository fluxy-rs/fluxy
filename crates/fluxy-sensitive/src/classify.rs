//! Rule-based detection and overlap resolution.
//!
//! Every rule returns candidate spans in candidate-priority order. A rule's
//! candidates are filtered against the spans already selected, which is what
//! makes a specific mask win over a generic one (an API key assigned to
//! API_KEY= is one ApiKey span, not an assignment).

use std::sync::LazyLock;

use regex::Regex;

use crate::api_key::{self, ApiKeyRule};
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

/// A candidate span produced by one rule before overlap resolution.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    start: usize,
    end: usize,
    kind: SensitivityKind,
}

impl Candidate {
    fn new(start: usize, end: usize, kind: SensitivityKind) -> Self {
        Self { start, end, kind }
    }
}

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
    Regex::new(concat!(
        r"[A-Za-z][A-Za-z0-9+.-]*://[^\s:/@]+:",
        r"(?P<password>[^\s/@]+)",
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
/// Rules run in this order: private key, JWT, API key, credential URL, bank
/// card, national ID, OTP, secret assignment. A candidate that overlaps a span
/// already selected by an earlier rule is dropped, so the more specific kind
/// keeps its mask. The returned spans are sorted by start and never overlap.
/// Every offset is a byte offset on a UTF-8 character boundary.
pub fn classify(text: &str) -> SensitivityReport {
    if text.is_empty() {
        return SensitivityReport::default();
    }

    let mut spans = Vec::new();
    for candidates in [
        private_key_candidates(text),
        jwt_candidates(text),
        api_key_candidates(text),
        credential_url_candidates(text),
        bank_card_candidates(text),
        national_id_candidates(text),
        otp_candidates(text),
        secret_assignment_candidates(text),
    ] {
        select(candidates, &mut spans);
    }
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

/// Keep the candidates that do not overlap anything selected so far.
fn select(mut candidates: Vec<Candidate>, selected: &mut Vec<SensitiveSpan>) {
    // Stable order: earliest first, and for equal starts the longer span
    // first, so a value that contains another candidate masks the whole value.
    candidates.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| right.end.cmp(&left.end))
    });
    for candidate in candidates {
        if candidate.start >= candidate.end {
            continue;
        }
        let overlaps = selected
            .iter()
            .any(|span| candidate.start < span.end && span.start < candidate.end);
        if overlaps {
            continue;
        }
        selected.push(SensitiveSpan {
            start: candidate.start,
            end: candidate.end,
            kind: candidate.kind,
        });
    }
}

fn level_for(kind: SensitivityKind) -> SensitivityLevel {
    match kind {
        SensitivityKind::Password
        | SensitivityKind::ApiKey
        | SensitivityKind::PrivateKey
        | SensitivityKind::Jwt
        | SensitivityKind::CredentialUrl
        | SensitivityKind::SecretAssignment
        | SensitivityKind::Custom
        | SensitivityKind::Other => SensitivityLevel::Secret,
        SensitivityKind::BankCard | SensitivityKind::NationalId => SensitivityLevel::Personal,
        SensitivityKind::Otp => SensitivityLevel::Ephemeral,
        SensitivityKind::Unspecified => SensitivityLevel::Normal,
    }
}

/// Severity rank: Secret > Personal > Ephemeral > Normal.
fn severity(level: SensitivityLevel) -> u8 {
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
            // closed. Blocks do not nest, so the latest header owns the next
            // matching END.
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
        if bounded && (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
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
    sum % 10 == 0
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
    let mut candidates = Vec::new();
    // Keys inside a placeholder value are template syntax, not assignments.
    let mut ignore_before = 0usize;

    for captures in ASSIGNMENT_RE.captures_iter(text) {
        let Some(key) = captures.name("key") else {
            continue;
        };
        if key.start() < ignore_before {
            continue;
        }
        // The identifier starts here; a digit, letter, '_' or '-' before it
        // would mean the regex started in the middle of a longer name.
        if key.start() > 0 && is_ident_byte(bytes[key.start() - 1]) {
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
        // The value is scanned even for an ordinary key: a placeholder value
        // such as ${PASSWORD:-default} belongs to the template, whatever
        // the key is called.
        match assignment_value(text, operator_and_spacing.end()) {
            ValueScan::Skip(until) => ignore_before = ignore_before.max(until),
            ValueScan::Mask(start, end) => {
                if sensitive_key(key.as_str()) {
                    candidates.push(Candidate::new(
                        start,
                        end,
                        SensitivityKind::SecretAssignment,
                    ));
                }
            }
            ValueScan::Nothing => {}
        }
    }

    candidates
}

/// Whether a key name looks like it holds a secret.
///
/// Names are split on '_' and '-'. A segment such as password, token, or
/// authorization is enough on its own; api/key, access/key, private/key, and
/// client/secret count only as adjacent pairs, so monkey, keyboard,
/// "key: value", and "api: /v1/users" stay untouched.
fn sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let segments: Vec<&str> = lower
        .split(['_', '-'])
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments
        .iter()
        .any(|segment| ASSIGNMENT_KEYWORDS.contains(segment))
    {
        return true;
    }
    segments.windows(2).any(|pair| {
        ASSIGNMENT_PAIRS
            .iter()
            .any(|wanted| wanted[0] == pair[0] && wanted[1] == pair[1])
    })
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

/// End of an unquoted value: whitespace, a quote, a comma or a semicolon.
fn unquoted_token_end(text: &str, start: usize) -> usize {
    let Some(rest) = text.get(start..) else {
        return start;
    };
    for (offset, ch) in rest.char_indices() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';') {
            return start + offset;
        }
    }
    text.len()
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

/// Byte offset of the first newline at or after from (or the end of text).
fn line_end(text: &str, from: usize) -> usize {
    text[from..]
        .find('\n')
        .map_or(text.len(), |offset| from + offset)
}

/// Extent of a placeholder that starts at start and whose first token ends at
/// token_end. Template forms with closing delimiters extend to the closing
/// delimiter within the same line, so keys inside them are not mistaken for
/// assignments. An unterminated template is skipped only up to the end of its
/// line or the bounded scan window, whichever comes first.
fn placeholder_extent(text: &str, start: usize, token_end: usize) -> usize {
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
        return token_end;
    };
    if token.ends_with(closing) {
        return token_end;
    }
    // A template that never closes must not make this scan walk the rest of a
    // huge line once per match; after the bounded window the text is treated
    // as ordinary content again (which can only fail closed: a real secret
    // found there is still masked).
    let stop = bounded_line_end(text, token_end, PLACEHOLDER_SCAN_LIMIT);
    match text[token_end..stop].find(closing) {
        Some(offset) => token_end + offset + closing.len(),
        None => stop,
    }
}

/// How far past a value token we look for a template's closing delimiter.
const PLACEHOLDER_SCAN_LIMIT: usize = 512;

/// First newline at or after from, capped at limit bytes (and at the end of
/// the text). Bounding the window keeps scanning linear on malformed input.
fn bounded_line_end(text: &str, from: usize, limit: usize) -> usize {
    let stop = from.saturating_add(limit).min(text.len());
    match text[from..stop].find('\n') {
        Some(offset) => from + offset,
        None => stop,
    }
}

/// Parse the value after key= or key:. The masked span is the inner part of a
/// quoted string, the token after Bearer / Basic, or the unquoted token. An
/// empty value, a placeholder, or a scheme with no token masks nothing.
fn assignment_value(text: &str, start: usize) -> ValueScan {
    let Some(first) = byte_at(text, start) else {
        return ValueScan::Nothing;
    };
    if first == b'\n' || first == b'\r' {
        return ValueScan::Nothing;
    }

    if first == b'"' || first == b'\'' {
        let inner_start = start + 1;
        let Some(inner_end) = closing_quote(text, inner_start, first) else {
            // Never scan inside an unterminated quoted value.
            return ValueScan::Skip(line_end(text, start));
        };
        let literal_end = inner_end + 1;
        let inner = &text[inner_start..inner_end];
        if is_placeholder(inner) {
            return ValueScan::Skip(literal_end);
        }
        let lead = inner.len() - inner.trim_start_matches([' ', '\t']).len();
        return match auth_prefix(&inner[lead..]) {
            Some(AuthPrefix::NoToken) => ValueScan::Skip(literal_end),
            Some(AuthPrefix::Credentials(offset)) => {
                let token_start = inner_start + lead + offset;
                let token_end = unquoted_token_end(inner, lead + offset);
                if token_end <= lead + offset {
                    return ValueScan::Skip(literal_end);
                }
                let token = &text[token_start..inner_start + token_end];
                if is_placeholder(token) {
                    return ValueScan::Skip(literal_end);
                }
                ValueScan::Mask(token_start, inner_start + token_end)
            }
            None => ValueScan::Mask(inner_start, inner_end),
        };
    }

    match auth_prefix(&text[start..]) {
        Some(AuthPrefix::NoToken) => ValueScan::Skip(line_end(text, start)),
        Some(AuthPrefix::Credentials(offset)) => {
            let token_start = start + offset;
            let token_end = unquoted_token_end(text, token_start);
            if token_end <= token_start {
                return ValueScan::Nothing;
            }
            let token = &text[token_start..token_end];
            if is_placeholder(token) {
                return ValueScan::Skip(placeholder_extent(text, token_start, token_end));
            }
            ValueScan::Mask(token_start, token_end)
        }
        None => {
            let end = unquoted_token_end(text, start);
            if end <= start {
                return ValueScan::Nothing;
            }
            let value = &text[start..end];
            if is_placeholder(value) {
                return ValueScan::Skip(placeholder_extent(text, start, end));
            }
            ValueScan::Mask(start, end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits(text: &str) -> Vec<u8> {
        text.bytes().map(|byte| byte - b'0').collect()
    }

    #[test]
    fn luhn_accepts_known_valid_numbers() {
        for number in [
            "4111111111111111",
            "5500000000000004",
            "378282246310005",
            "4222222222222",
            "1234567890123456785",
        ] {
            assert!(luhn_valid(&digits(number)), "{number}");
        }
    }

    #[test]
    fn luhn_rejects_known_invalid_numbers() {
        for number in [
            "4111111111111112",
            "1234567890123456",
            "123456789012345678",
            "41111111111111115",
        ] {
            assert!(!luhn_valid(&digits(number)), "{number}");
        }
    }

    #[test]
    fn province_codes_cover_the_published_ranges() {
        for code in [
            "11", "15", "21", "23", "31", "37", "41", "46", "50", "54", "61", "65", "71", "81",
            "82",
        ] {
            assert!(valid_province(code), "{code}");
        }
        for code in [
            "00", "10", "16", "20", "24", "30", "38", "40", "47", "55", "60", "66", "70", "72",
            "80", "83", "91", "99", "1", "111", "ab",
        ] {
            assert!(!valid_province(code), "{code}");
        }
    }

    #[test]
    fn birth_dates_must_be_real_dates_in_range() {
        for date in [
            "19000101", "19000228", "19010101", "19991231", "20000229", "20040229", "20991231",
        ] {
            assert!(valid_birth_date(date), "{date}");
        }
        for date in [
            "18991231", "21000101", "19000229", "19010229", "20010229", "19990229", "19990431",
            "19991301", "19990001", "19990100", "19990132", "1999", "abcdefgh",
        ] {
            assert!(!valid_birth_date(date), "{date}");
        }
    }

    #[test]
    fn valid_and_invalid_national_ids_are_told_apart() {
        for id in [
            "11010519491231002X",
            "11010519491231002x",
            "440301199001010012",
            "310101200002290023",
        ] {
            assert!(is_valid_national_id(id), "{id}");
        }
        for id in [
            "110105194912310021",
            "11010519491231002A",
            "110105200102290037",
            "440301190002290035",
            "160105194912310029",
            "11010519491231002",
            "11010519491231002X1",
            "A11010519491231002X",
        ] {
            assert!(!is_valid_national_id(id), "{id}");
        }
    }

    #[test]
    fn api_key_table_is_ordered_longest_first_and_prefers_long_prefixes() {
        for pair in api_key::PREFIXES.windows(2) {
            assert!(
                pair[0].prefix.len() >= pair[1].prefix.len(),
                "{} must come before {}",
                pair[0].prefix,
                pair[1].prefix
            );
        }
        for (value, expected) in [
            ("sk-proj-abcdef", "sk-proj-"),
            ("sk-ant-abcdef", "sk-ant-"),
            ("sk_live_abcdef", "sk_live_"),
            ("sk_test_abcdef", "sk_test_"),
            ("rk_live_abcdef", "rk_live_"),
            ("sk-abcdef", "sk-"),
            ("github_pat_abcdef", "github_pat_"),
            ("glpat-abcdef", "glpat-"),
            ("xoxb-abcdef", "xoxb-"),
            ("ghp_abcdef", "ghp_"),
            ("AKIAabcdef", "AKIA"),
        ] {
            assert_eq!(
                api_key::find(value).map(|(prefix, _)| prefix),
                Some(expected),
                "{value}"
            );
        }
        assert_eq!(api_key::find("xghp_abcdef"), None);
        assert_eq!(api_key::find("akiaabcdef"), None);
    }

    #[test]
    fn every_known_api_key_prefix_is_detected_at_its_minimum_length() {
        for entry in api_key::PREFIXES {
            let length = match entry.rule {
                ApiKeyRule::AtLeast(minimum) | ApiKeyRule::ExactAlnum(minimum) => minimum,
            };
            let value = format!("{}{}", entry.prefix, "A".repeat(length));
            let text = format!("key {value} end");
            let report = classify(&text);
            assert_eq!(report.spans.len(), 1, "{text}");
            assert_eq!(report.spans[0].kind, SensitivityKind::ApiKey, "{text}");
            assert_eq!(
                &text[report.spans[0].start..report.spans[0].end],
                value.as_str(),
                "{text}"
            );
            assert_eq!(report.level, SensitivityLevel::Secret);

            let short = format!("{}{}", entry.prefix, "A".repeat(length - 1));
            let short_text = format!("key {short} end");
            assert!(classify(&short_text).spans.is_empty(), "{short_text}");

            if let ApiKeyRule::ExactAlnum(exact) = entry.rule {
                let long = format!("{}{}", entry.prefix, "A".repeat(exact + 1));
                let long_text = format!("key {long} end");
                assert!(classify(&long_text).spans.is_empty(), "{long_text}");
            }
        }
    }

    #[test]
    fn secret_key_names_are_recognised() {
        for key in [
            "password",
            "PASSWORD",
            "passwd",
            "pwd",
            "secret",
            "client_secret",
            "access_token",
            "token",
            "OPENAI_API_KEY",
            "api_key",
            "apikey",
            "X-API-Key",
            "Authorization",
            "authorization",
            "bearer",
            "Bearer",
            "access_key",
            "private_key",
            "PRIVATE_KEY",
            "db_password",
            "my-token",
            "_secret_",
        ] {
            assert!(sensitive_key(key), "{key}");
        }
    }

    #[test]
    fn ordinary_key_names_are_not_secret() {
        for key in [
            "monkey",
            "keyboard",
            "tokenizer",
            "secretary",
            "key",
            "api",
            "public_key",
            "author",
            "tokens",
            "passwordless",
            "xkey",
            "key_id",
            "client_id",
            "x_api_version",
        ] {
            assert!(!sensitive_key(key), "{key}");
        }
    }

    #[test]
    fn placeholders_are_recognised() {
        for value in [
            "",
            "  ",
            "null",
            "NULL",
            "true",
            "False",
            "<token>",
            "<your password>",
            "${DB_PASS}",
            "$DB_PASS",
            "{{ secret }}",
            "%PASSWORD%",
            "{{",
            "${",
        ] {
            assert!(is_placeholder(value), "{value:?}");
        }
        for value in [
            "hunter2", "a%b", "%", "$1", "nulls", "trueish", "p@ss", "x<y",
        ] {
            assert!(!is_placeholder(value), "{value:?}");
        }
    }

    #[test]
    fn otp_keywords_need_ascii_word_edges_but_cjk_is_a_substring() {
        assert!(window_has_keyword("your verification code is "));
        assert!(window_has_keyword("验证码 "));
        assert!(window_has_keyword("请用otp验证 "));
        assert!(window_has_keyword("one-time "));
        assert!(window_has_keyword("2fa: "));
        assert!(!window_has_keyword("barcode "));
        assert!(!window_has_keyword("decode "));
        assert!(!window_has_keyword("zipcode "));
        assert!(!window_has_keyword("totally unrelated "));
    }

    #[test]
    fn level_for_and_severity_cover_every_kind() {
        use SensitivityKind::{
            ApiKey, BankCard, CredentialUrl, Custom, Jwt, NationalId, Other, Otp, Password,
            PrivateKey, SecretAssignment, Unspecified,
        };

        for kind in [
            Password,
            ApiKey,
            PrivateKey,
            Jwt,
            CredentialUrl,
            SecretAssignment,
            Custom,
            Other,
        ] {
            assert_eq!(level_for(kind), SensitivityLevel::Secret, "{kind:?}");
        }
        for kind in [BankCard, NationalId] {
            assert_eq!(level_for(kind), SensitivityLevel::Personal, "{kind:?}");
        }
        assert_eq!(level_for(Otp), SensitivityLevel::Ephemeral);
        assert_eq!(level_for(Unspecified), SensitivityLevel::Normal);
        assert_eq!(severity(SensitivityLevel::Unspecified), 0);
        assert_eq!(severity(SensitivityLevel::Normal), 0);
        assert_eq!(severity(SensitivityLevel::Ephemeral), 1);
        assert_eq!(severity(SensitivityLevel::Personal), 2);
        assert_eq!(severity(SensitivityLevel::Secret), 3);
    }
}
