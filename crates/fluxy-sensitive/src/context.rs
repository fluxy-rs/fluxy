//! Shared context-word matching for number heuristics.
//!
//! Aadhaar, CPF and 12-digit card detection use the same 32-Unicode-character
//! window around a candidate. Word boundaries are checked against the original
//! text with one guard character outside the window, so a context keyword that
//! touches the edge of the window cannot be mistaken for a whole word.

pub(crate) const CONTEXT_CHARS: usize = 32;

/// Whether any ASCII word in `ascii_words` (case-insensitive, whole ASCII word)
/// or any exact keyword in `raw_keywords` appears within 32 characters before
/// or after `start..end`.
pub(crate) fn has_context(
    text: &str,
    start: usize,
    end: usize,
    ascii_words: &[&str],
    raw_keywords: &[&str],
) -> bool {
    let bytes = text.as_bytes();
    let mut prefix_window_start = start;
    for (count, (index, _)) in text[..start].char_indices().rev().enumerate() {
        if count == CONTEXT_CHARS {
            break;
        }
        prefix_window_start = index;
    }
    let mut suffix_window_end = end;
    for (count, (index, character)) in text[end..].char_indices().enumerate() {
        if count == CONTEXT_CHARS {
            break;
        }
        suffix_window_end = end + index + character.len_utf8();
    }
    if !ascii_words.is_empty() {
        let search_start = text[..prefix_window_start]
            .char_indices()
            .next_back()
            .map_or(prefix_window_start, |(index, _)| index);
        let search_end = text[suffix_window_end..]
            .chars()
            .next()
            .map_or(suffix_window_end, |character| {
                suffix_window_end + character.len_utf8()
            });
        // ASCII lowercase keeps every byte offset aligned with the original.
        let lowered = text[search_start..search_end].to_ascii_lowercase();
        for word in ascii_words {
            if word.is_empty() {
                continue;
            }
            for (offset, _) in lowered.match_indices(word) {
                let match_start = search_start + offset;
                let match_end = match_start + word.len();
                let in_prefix = match_start >= prefix_window_start && match_end <= start;
                let in_suffix = match_start >= end && match_end <= suffix_window_end;
                if (in_prefix || in_suffix)
                    && bytes
                        .get(match_start.wrapping_sub(1))
                        .is_none_or(|byte| !byte.is_ascii_alphanumeric())
                    && bytes
                        .get(match_end)
                        .is_none_or(|byte| !byte.is_ascii_alphanumeric())
                {
                    return true;
                }
            }
        }
    }
    raw_keywords.iter().any(|keyword| {
        !keyword.is_empty()
            && (text[prefix_window_start..start].contains(keyword)
                || text[end..suffix_window_end].contains(keyword))
    })
}
