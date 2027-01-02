//! Candidate spans and overlap resolution.
//!
//! Built-in rules and custom rules both produce [`Candidate`]s; [`select`]
//! merges one rule's candidates into the spans already chosen by earlier
//! rules. A candidate that overlaps a higher-priority span is not dropped as
//! a whole: its uncovered parts are still masked with the candidate's kind and
//! mask override.

use crate::types::{MaskStyle, SensitiveSpan, SensitivityKind};

/// A candidate span produced by one rule before overlap resolution.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) kind: SensitivityKind,
    /// Mask override from a custom rule; `None` uses the kind's normal mask.
    pub(crate) mask: Option<MaskStyle>,
}

impl Candidate {
    /// A built-in candidate that uses its kind's normal mask.
    pub(crate) fn new(start: usize, end: usize, kind: SensitivityKind) -> Self {
        Self {
            start,
            end,
            kind,
            mask: None,
        }
    }

    /// A custom-rule candidate that overrides the mask for its kind.
    pub(crate) fn with_mask(
        start: usize,
        end: usize,
        kind: SensitivityKind,
        mask: MaskStyle,
    ) -> Self {
        Self {
            start,
            end,
            kind,
            mask: Some(mask),
        }
    }
}

/// Merge candidates into `selected`, keeping it sorted by start and
/// non-overlapping.
///
/// A candidate that overlaps an already-selected span is not dropped as a
/// whole: the uncovered parts of a broader candidate are still masked. That
/// matters when a generic rule (for example a quoted secret assignment) sees
/// more than a specific rule inside it (for example a card number): the
/// specific mask is kept for the overlapping part and the surrounding secret
/// characters are masked with the candidate's kind. A candidate fully covered
/// by existing spans adds nothing. Every span an addition produces keeps the
/// candidate's mask override.
///
/// Both lists are kept sorted so overlap lookup is a binary search, and the
/// per-rule additions are merged once. Candidates arrive sorted by start, and
/// after a candidate is processed every byte in its range is covered (by
/// selected spans or additions). Tracking the end of that coverage lets later
/// candidates skip any prefix an earlier candidate of the same rule already
/// handled, instead of enumerating its spans and additions again. A large
/// clipboard with thousands of assignments therefore stays O(n log n) instead
/// of comparing every candidate against every selected span.
pub(crate) fn select(mut candidates: Vec<Candidate>, selected: &mut Vec<SensitiveSpan>) {
    // Stable order: earliest first, and for equal starts the longer span
    // first, so a value that contains another candidate masks the whole value.
    candidates.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| right.end.cmp(&left.end))
    });
    let mut additions: Vec<SensitiveSpan> = Vec::new();
    // End of the contiguous coverage produced by the latest processed
    // candidate in this rule. Later candidates have a start >= that
    // candidate's start, so anything before this point in their range is
    // either a higher-priority span or already masked by an earlier candidate.
    let mut covered_until = 0usize;
    for candidate in candidates {
        if candidate.start >= candidate.end {
            continue;
        }
        let start = candidate.start.max(covered_until);
        if start >= candidate.end {
            continue;
        }
        let mut covered: Vec<(usize, usize)> = Vec::new();
        overlapping_ranges(selected, start, candidate.end, &mut covered);
        if covered.is_empty() {
            additions.push(SensitiveSpan {
                start,
                end: candidate.end,
                kind: candidate.kind,
                mask: fragment_mask(&candidate, start, candidate.end),
            });
            covered_until = candidate.end;
            continue;
        }
        covered.sort_unstable();
        let mut cursor = start;
        for (overlap_start, overlap_end) in covered {
            if overlap_start > cursor {
                let end = overlap_start.min(candidate.end);
                additions.push(SensitiveSpan {
                    start: cursor,
                    end,
                    kind: candidate.kind,
                    mask: fragment_mask(&candidate, cursor, end),
                });
            }
            cursor = cursor.max(overlap_end);
            if cursor >= candidate.end {
                break;
            }
        }
        if cursor < candidate.end {
            additions.push(SensitiveSpan {
                start: cursor,
                end: candidate.end,
                kind: candidate.kind,
                mask: fragment_mask(&candidate, cursor, candidate.end),
            });
        }
        covered_until = candidate.end;
    }
    if additions.is_empty() {
        return;
    }
    // Both lists are sorted by start and internally non-overlapping. Additions
    // are produced in candidate order, and uncovered pieces never overlap an
    // earlier addition, so a single linear merge is enough.
    let mut merged = Vec::with_capacity(selected.len() + additions.len());
    let (mut left, mut right) = (0usize, 0usize);
    while left < selected.len() && right < additions.len() {
        if selected[left].start <= additions[right].start {
            merged.push(selected[left].clone());
            left += 1;
        } else {
            merged.push(additions[right].clone());
            right += 1;
        }
    }
    merged.extend_from_slice(&selected[left..]);
    merged.extend_from_slice(&additions[right..]);
    *selected = merged;
}

/// Pick the mask for one uncovered piece of a candidate.
///
/// A clipped candidate must not start revealing characters at a new fragment
/// boundary. For a custom `KeepEnds` rule, only the piece that still owns the
/// original match's start may reveal its `head`, and only the piece that owns
/// the original end may reveal its `tail`; every other piece is hidden. For a
/// built-in candidate with no override (`mask: None`), the normal type mask is
/// only safe on the whole value: a clipped bank-card or IBAN fragment must not
/// recompute "last four characters" at the new boundary, so clipped pieces are
/// hidden completely.
fn fragment_mask(candidate: &Candidate, start: usize, end: usize) -> Option<MaskStyle> {
    let Some(mask) = candidate.mask else {
        let clipped = start != candidate.start || end != candidate.end;
        // Only types whose normal mask exposes characters from a specific end
        // of the whole value need an override when clipped. Hidden-only kinds
        // (JWT, private key, high entropy, ...) already render as [••••••••].
        if clipped
            && matches!(
                candidate.kind,
                SensitivityKind::Iban | SensitivityKind::BankCard | SensitivityKind::ApiKey
            )
        {
            return Some(MaskStyle::Hidden);
        }
        return None;
    };
    if start == candidate.start && end == candidate.end {
        return Some(mask);
    }
    match mask {
        MaskStyle::Hidden => Some(MaskStyle::Hidden),
        MaskStyle::KeepEnds { head, tail } => {
            if start == candidate.start && head > 0 {
                Some(MaskStyle::KeepEnds { head, tail: 0 })
            } else if end == candidate.end && tail > 0 {
                Some(MaskStyle::KeepEnds { head: 0, tail })
            } else {
                Some(MaskStyle::Hidden)
            }
        }
    }
}

/// Collect the parts of [`start`, `end`) already covered by a sorted,
/// non-overlapping list, clamping each overlap to the candidate.
fn overlapping_ranges(
    sorted: &[SensitiveSpan],
    start: usize,
    end: usize,
    out: &mut Vec<(usize, usize)>,
) {
    let mut index = sorted.partition_point(|span| span.end <= start);
    while index < sorted.len() && sorted[index].start < end {
        #[cfg(test)]
        crate::work::bump_overlap_yields();
        out.push((sorted[index].start.max(start), sorted[index].end.min(end)));
        index += 1;
    }
}
