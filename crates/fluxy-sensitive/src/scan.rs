//! Indexed text-boundary lookups for assignment scanning.

/// Sorted delimiter and newline offsets for one input, so parsing nested
/// values inside a cached token can look up token and line ends without
/// walking the remaining suffix once per match.
pub(super) struct ScanIndex {
    /// Positions of whitespace, quotes, commas and semicolons.
    delimiters: Vec<usize>,
    /// Positions of newlines.
    newlines: Vec<usize>,
}

impl ScanIndex {
    pub(super) fn new(text: &str) -> Self {
        let mut delimiters = Vec::new();
        let mut newlines = Vec::new();
        for (offset, ch) in text.char_indices() {
            if ch == '\n' {
                newlines.push(offset);
            }
            if ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';') {
                delimiters.push(offset);
            }
        }
        Self {
            delimiters,
            newlines,
        }
    }

    /// End of the unquoted value starting at start, capped at limit. This is
    /// the first delimiter at or after start, or limit when there is none.
    pub(super) fn token_end(&self, start: usize, limit: usize) -> usize {
        let next = self.delimiters.partition_point(|&at| at < start);
        self.delimiters.get(next).map_or(limit, |&at| at.min(limit))
    }

    /// First newline at or after from, capped at limit.
    pub(super) fn line_end(&self, from: usize, limit: usize) -> usize {
        let next = self.newlines.partition_point(|&at| at < from);
        self.newlines.get(next).map_or(limit, |&at| at.min(limit))
    }
}
