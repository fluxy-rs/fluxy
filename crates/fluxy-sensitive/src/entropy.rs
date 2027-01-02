//! Opt-in high-entropy token heuristic.
//!
//! This heuristic is off by default and only runs through
//! [`crate::classify_with_options`] when the caller enables it. It is
//! deliberately conservative and deterministic:
//!
//! - A token is a maximal run of `[A-Za-z0-9+_-]` bytes, optionally followed
//!   by one or two `=` padding bytes that end the token. `/`, `.`, `:`, and
//!   other delimiters split tokens, so URL paths and ordinary sentences do
//!   not become single long tokens. A token embedded in a longer run is never
//!   carved out: a run longer than the maximum is rejected whole.
//! - Token length must be 24..=128 bytes (padding included).
//! - The token must contain at least one ASCII letter and at least one ASCII
//!   digit. This excludes English words, ALLCAPS constants, and digit-only
//!   runs regardless of their character entropy.
//! - Pure hexadecimal strings (MD5/SHA-1/SHA-256 and other hashes) and
//!   canonical 8-4-4-4-12 UUIDs are excluded, as are tokens in URL, filesystem
//!   path, or e-mail context.
//! - Shannon entropy over the token's bytes must be at least 4.0 bits per
//!   character. Repeated characters and low-diversity strings fall below it.
//!
//! The matched span uses kind `HighEntropy`, which is masked completely. The
//! heuristic runs after built-in and custom rules and only fills bytes those
//! rules did not cover, so a stronger match always wins an overlap.

use crate::select::Candidate;
use crate::types::SensitivityKind;

/// Shortest token the heuristic considers, in bytes (padding included).
pub(crate) const MIN_TOKEN_LEN: usize = 24;
/// Longest token the heuristic considers, in bytes (padding included).
pub(crate) const MAX_TOKEN_LEN: usize = 128;
/// Minimum Shannon entropy, in bits per character.
pub(crate) const MIN_ENTROPY_BITS: f64 = 4.0;
fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'_' | b'-')
}

/// Candidate high-entropy spans in `text`, sorted by start.
pub(crate) fn high_entropy_candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    let mut index = 0;
    let mut segment_cache: Option<(usize, usize, bool)> = None;
    let mut chunk_cache: Option<(usize, usize, Option<usize>)> = None;
    while index < bytes.len() {
        if !is_token_byte(bytes[index]) {
            index += 1;
            continue;
        }
        let core_start = index;
        while index < bytes.len() && is_token_byte(bytes[index]) {
            index += 1;
        }
        let core_end = index;
        let token_end = padded_token_end(bytes, core_end);
        let length = token_end - core_start;
        let token = &text[core_start..token_end];
        if (MIN_TOKEN_LEN..=MAX_TOKEN_LEN).contains(&length)
            && bytes.get(token_end) != Some(&b'=')
            && is_high_entropy_token(token)
        {
            let segment_contextual = match segment_cache {
                Some((segment_start, segment_end, contextual))
                    if core_start >= segment_start && token_end <= segment_end =>
                {
                    contextual
                }
                _ => {
                    let (segment_start, segment_end) = segment_bounds(text, core_start, token_end);
                    let contextual = segment_is_contextual(&text[segment_start..segment_end]);
                    segment_cache = Some((segment_start, segment_end, contextual));
                    contextual
                }
            };
            let chunk_url_contextual = match chunk_cache {
                Some((chunk_start, chunk_end, marker))
                    if core_start >= chunk_start && token_end <= chunk_end =>
                {
                    marker.is_some_and(|marker_end| core_start >= marker_end)
                }
                _ => {
                    let (chunk_start, chunk_end) = chunk_bounds(text, core_start, token_end);
                    let marker = first_url_marker_end(&text[chunk_start..chunk_end], chunk_start);
                    chunk_cache = Some((chunk_start, chunk_end, marker));
                    marker.is_some_and(|marker_end| core_start >= marker_end)
                }
            };
            if !segment_contextual && !chunk_url_contextual {
                candidates.push(Candidate::new(
                    core_start,
                    token_end,
                    SensitivityKind::HighEntropy,
                ));
            }
        }
        if token_end > index {
            index = token_end;
        }
    }
    candidates
}

/// Extend a core run with up to two trailing `=` padding bytes, but only when
/// the padding ends the token (a following alphanumeric or `=` means the run
/// was not base64 padding, as in `key=value` or `longkey=value`).
fn padded_token_end(bytes: &[u8], core_end: usize) -> usize {
    if bytes.get(core_end) != Some(&b'=') {
        return core_end;
    }
    let mut pad = core_end;
    while pad < bytes.len() && pad < core_end + 2 && bytes[pad] == b'=' {
        pad += 1;
    }
    if pad > core_end
        && !bytes
            .get(pad)
            .is_some_and(|byte| *byte == b'=' || is_token_byte(*byte))
    {
        pad
    } else {
        core_end
    }
}

fn is_high_entropy_token(token: &str) -> bool {
    if !(MIN_TOKEN_LEN..=MAX_TOKEN_LEN).contains(&token.len()) {
        return false;
    }
    let core = token.trim_end_matches('=');
    let bytes = core.as_bytes();
    if bytes.iter().all(u8::is_ascii_hexdigit) || is_canonical_uuid(bytes) {
        return false;
    }
    let has_letter = bytes.iter().any(u8::is_ascii_alphabetic);
    let has_digit = bytes.iter().any(u8::is_ascii_digit);
    if !(has_letter && has_digit) {
        return false;
    }
    entropy_bits(token) >= MIN_ENTROPY_BITS
}

fn is_canonical_uuid(bytes: &[u8]) -> bool {
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, &byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

/// Shannon entropy in bits per character over the token's ASCII bytes.
fn entropy_bits(token: &str) -> f64 {
    let bytes = token.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0u32; 256];
    for &byte in bytes {
        counts[usize::from(byte)] += 1;
    }
    let length = bytes.len() as f64;
    counts
        .iter()
        .filter(|&&count| count > 0)
        .map(|&count| {
            let probability = f64::from(count) / length;
            -probability * probability.log2()
        })
        .sum()
}

fn is_context_delimiter(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '"' | '\''
                | '('
                | ')'
                | '<'
                | '>'
                | '['
                | ']'
                | '{'
                | '}'
                | ','
                | ';'
                | '，'
                | '。'
                | '；'
                | '：'
                | '、'
                | '！'
                | '？'
                | '（'
                | '）'
                | '【'
                | '】'
                | '「'
                | '」'
                | '『'
                | '』'
                | '《'
                | '》'
        )
}

/// Bounds of the delimiter-separated segment containing `start..end`.
fn segment_bounds(text: &str, start: usize, end: usize) -> (usize, usize) {
    bounds_by(text, start, end, is_context_delimiter)
}

/// Bounds of the wider whitespace/quote-bounded run containing `start..end`.
/// Commas, semicolons, and CJK prose punctuation stay inside this run so a URL
/// scheme before the token can still mark the token as URL context.
fn chunk_bounds(text: &str, start: usize, end: usize) -> (usize, usize) {
    bounds_by(text, start, end, is_chunk_delimiter)
}

fn bounds_by(
    text: &str,
    start: usize,
    end: usize,
    delimiter: impl Fn(char) -> bool + Copy,
) -> (usize, usize) {
    let prefix = &text[..start];
    let start_bound = prefix.rfind(delimiter).map_or(0, |index| {
        index + prefix[index..].chars().next().map_or(0, char::len_utf8)
    });
    let suffix = &text[end..];
    let end_bound = end + suffix.find(delimiter).unwrap_or(suffix.len());
    (start_bound, end_bound)
}

fn is_chunk_delimiter(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '"' | '\'' | '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}'
        )
}

/// End offset in `text` of the first URL marker (`://` or `www.`) in the
/// chunk starting at `chunk_start`.
fn first_url_marker_end(chunk: &str, chunk_start: usize) -> Option<usize> {
    let scheme = chunk.find("://").map(|index| chunk_start + index + 3);
    let www = chunk.find("www.").map(|index| chunk_start + index + 4);
    match (scheme, www) {
        (Some(scheme), Some(www)) => Some(scheme.min(www)),
        (scheme, www) => scheme.or(www),
    }
}

/// Whether a whole delimiter-bounded segment looks like a URL, filesystem path
/// or e-mail address. Looking at the segment once (and caching it per segment in
/// the scanner) keeps long query strings excluded without a bounded lookback
/// that a long query value can push out of view.
fn segment_is_contextual(segment: &str) -> bool {
    segment.contains('@')
        || segment.contains("://")
        || segment.starts_with("www.")
        || segment.contains('/')
        || segment.contains('\\')
        || ((segment.contains('?') || segment.contains('#')) && segment.contains('='))
        || is_windows_path_prefix(segment)
}

/// Whether a token sits inside a URL, filesystem path, or e-mail address,
/// where high-entropy-looking text is usually an identifier rather than a
/// secret. The whole delimiter-bounded segment is inspected, plus a URL scheme
/// or `www.` earlier in the same whitespace/quote-bounded run so URLs that
/// contain commas, semicolons, or CJK punctuation stay excluded.
#[cfg(test)]
fn in_url_path_or_email_context(text: &str, start: usize, end: usize) -> bool {
    let (segment_start, segment_end) = segment_bounds(text, start, end);
    if segment_is_contextual(&text[segment_start..segment_end]) {
        return true;
    }
    let (chunk_start, chunk_end) = chunk_bounds(text, start, end);
    first_url_marker_end(&text[chunk_start..chunk_end], chunk_start)
        .is_some_and(|marker_end| start >= marker_end)
}

fn is_windows_path_prefix(prefix: &str) -> bool {
    let bytes = prefix.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_threshold_separates_random_tokens_from_repetition() {
        assert!(entropy_bits("aB3dE5fG7hI9jK1lM2nO4pQ6") >= MIN_ENTROPY_BITS);
        assert!(entropy_bits(&"a".repeat(32)) < MIN_ENTROPY_BITS);
        assert!(entropy_bits("abababababababababababab") < MIN_ENTROPY_BITS);
        assert_eq!(entropy_bits(""), 0.0);
    }

    #[test]
    fn token_class_requires_letters_and_digits() {
        assert!(!is_high_entropy_token(
            &"AbCdEfGhIjKlMnOpQrStUvWx".repeat(2)
        ));
        assert!(!is_high_entropy_token("12345678901234567890123456789012"));
        assert!(is_high_entropy_token("Xk9mP2vQ7rT4wZ8nB3cF6hJ1"));
    }

    #[test]
    fn hex_uuid_and_short_values_are_excluded() {
        assert!(!is_high_entropy_token(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        ));
        assert!(!is_high_entropy_token(
            "550e8400-e29b-41d4-a716-446655440000"
        ));
        assert!(!is_high_entropy_token("Xk9mP2vQ7rT4wZ8nB3cF6hJ"));
    }

    #[test]
    fn padded_base64_tokens_keep_their_padding_but_assignments_do_not() {
        assert_eq!(padded_token_end(b"Xk9mP2vQ7rT4wZ8nB3cF6hJ1==", 24), 26);
        assert_eq!(padded_token_end(b"key=Xk9mP2vQ7rT4wZ8nB3cF6hJ1", 3), 3);
        assert_eq!(padded_token_end(b"Xk9mP2vQ7rT4wZ8nB3cF6hJ1=next", 24), 24);
        assert_eq!(padded_token_end(b"Xk9mP2vQ7rT4wZ8nB3cF6hJ1", 24), 24);
    }

    #[test]
    fn url_and_path_context_is_recognised_but_plain_text_is_not() {
        assert!(in_url_path_or_email_context(
            "https://example.com/abcdefghijklmnopqrstuvwxyz123456",
            20,
            52
        ));
        assert!(in_url_path_or_email_context(
            "C:\\Users\\me\\abcdefghijklmnopqrstuvwxyz123456",
            12,
            44
        ));
        assert!(!in_url_path_or_email_context(
            "token abcdefghijklmnopqrstuvwxyz123456 end",
            6,
            38
        ));
    }
}
