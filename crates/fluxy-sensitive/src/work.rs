//! Test-only work counters so regression tests can assert that repeated
//! inputs reuse cached scans instead of walking a suffix or selected spans
//! once per match. Thread-local keeps parallel tests independent.

use std::cell::Cell;

thread_local! {
    static ASSIGNMENT_VALUE_CALLS: Cell<usize> = const { Cell::new(0) };
    static OVERLAP_YIELDS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn reset() {
    ASSIGNMENT_VALUE_CALLS.with(|cell| cell.set(0));
    OVERLAP_YIELDS.with(|cell| cell.set(0));
}

pub(crate) fn assignment_value_calls() -> usize {
    ASSIGNMENT_VALUE_CALLS.with(Cell::get)
}

pub(crate) fn overlap_yields() -> usize {
    OVERLAP_YIELDS.with(Cell::get)
}

pub(crate) fn bump_assignment_value_calls() {
    ASSIGNMENT_VALUE_CALLS.with(|cell| cell.set(cell.get() + 1));
}

pub(crate) fn bump_overlap_yields() {
    OVERLAP_YIELDS.with(|cell| cell.set(cell.get() + 1));
}
