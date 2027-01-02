//! Self-written clipboard digests that the auto-send watcher must ignore.
//!
//! App-generated clipboard text (received chat text, inbound applies, and the
//! rule-export Copy action) is kept out of automatic offers separately from the
//! recent-applied/duplicate cache, so suppression can last as long as the text
//! stays on the clipboard and does not block a deliberate manual share. Each
//! write attempt gets its own sequence number under a write gate, so repeated
//! texts and out-of-order completion callbacks settle the right attempt, and a
//! watcher tick cannot clear a write that has not landed yet.

use super::*;

/// One confirmed self-written clipboard value, tagged with its enqueue order.
#[derive(Debug, Clone, Copy)]
pub(super) struct WrittenValue {
    pub(super) seq: u64,
    pub(super) digest: [u8; 32],
}

/// One attempted write still in flight or of unknown outcome, tagged so its
/// completion settles exactly that attempt even when texts repeat.
#[derive(Debug, Clone, Copy)]
pub(super) struct PendingWrite {
    pub(super) seq: u64,
    pub(super) digest: [u8; 32],
}

/// Clipboard digests owned by this app: the settled value currently believed
/// to be on the clipboard and the writes still in flight or of unknown outcome.
#[derive(Debug, Default)]
pub(super) struct SelfWritten {
    /// Last confirmed write, with its enqueue sequence number.
    pub(super) current: Option<WrittenValue>,
    /// Writes started but not confirmed yet, in clipboard-worker enqueue order.
    /// These survive mismatched observations so a pre-write watcher tick or a
    /// timed-out write cannot drop the guard before the text lands.
    pub(super) pending: VecDeque<PendingWrite>,
    pub(super) next_seq: u64,
    /// Last different clipboard digest observed since the most recent settle or
    /// match. Two consecutive observations of the same other value mean the
    /// clipboard really moved on; one alone may be a stale pre-write read.
    pub(super) mismatch: Option<[u8; 32]>,
}

impl ClipboardState {
    /// Serialize marking a write with enqueueing it, so sequence order matches
    /// the clipboard worker's order even when callers run concurrently.
    pub(super) fn lock_write_gate(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Register a new pending write attempt and return its sequence number.
    /// The caller must hold the write gate from before this call until the
    /// backend write has been enqueued or has returned.
    pub(super) fn begin_self_written(&self, digest: [u8; 32]) -> u64 {
        let Ok(mut written) = self.self_written.lock() else {
            return 0;
        };
        let seq = written.next_seq;
        written.next_seq += 1;
        while written.pending.len() >= SELF_WRITTEN_PENDING_CAP {
            // Only pending entries are capped; `current` is always preserved.
            written.pending.pop_front();
        }
        written.pending.push_back(PendingWrite { seq, digest });
        seq
    }

    /// Mark one exact attempt as confirmed. Older attempts are retired because
    /// the clipboard worker is serialized; a late callback for an attempt that
    /// was already superseded is ignored, so it cannot replace a newer value.
    pub(super) fn settle_self_written(&self, seq: u64, digest: [u8; 32]) {
        if let Ok(mut written) = self.self_written.lock() {
            settle_self_written_in(&mut written, seq, digest);
        }
    }

    /// Handle a failed write. A timeout may still land on the clipboard, so its
    /// pending guard stays; a definite failure releases only that attempt.
    pub(super) fn handle_self_written_error(&self, seq: u64, error: &str) {
        if !is_timeout_error(error)
            && let Ok(mut written) = self.self_written.lock()
        {
            abandon_self_written_in(&mut written, seq);
        }
    }

    /// Whether `digest` is still text this app wrote to the clipboard.
    ///
    /// A matching current or pending digest stays suppressed. A settled value
    /// clears only after the same different digest is observed twice in a row
    /// since the last settle/match, so a stale pre-write read cannot clear it;
    /// pending attempts always survive mismatches. This state is independent of
    /// `recent_applied`: it does not expire, evict, or clear on a connection
    /// reset while the text stays on the clipboard.
    pub fn is_self_written_current(&self, digest: &[u8; 32]) -> bool {
        let Ok(mut written) = self.self_written.lock() else {
            return false;
        };
        if written
            .current
            .as_ref()
            .is_some_and(|current| current.digest == *digest)
            || written
                .pending
                .iter()
                .any(|pending| pending.digest == *digest)
        {
            written.mismatch = None;
            return true;
        }
        // A single mismatch may be a watcher read that began before a write
        // settled. Clear the settled value only once the same different digest
        // has been observed on two consecutive ticks since the last settle or
        // match; pending writes always survive mismatches.
        if written.current.is_some() && written.mismatch == Some(*digest) {
            written.current = None;
            written.mismatch = None;
        } else if written.current.is_some() {
            written.mismatch = Some(*digest);
        }
        false
    }
}

/// Confirm one attempt and retire it plus older pending attempts.
pub(super) fn settle_self_written_in(written: &mut SelfWritten, seq: u64, digest: [u8; 32]) {
    let Some(position) = written
        .pending
        .iter()
        .position(|pending| pending.seq == seq)
    else {
        return;
    };
    written.pending.remove(position);
    written.pending.retain(|pending| pending.seq > seq);
    if written
        .current
        .as_ref()
        .is_none_or(|current| seq > current.seq)
    {
        written.current = Some(WrittenValue { seq, digest });
        written.mismatch = None;
    }
}

/// Release one attempt that definitely did not reach the clipboard.
pub(super) fn abandon_self_written_in(written: &mut SelfWritten, seq: u64) {
    written.pending.retain(|pending| pending.seq != seq);
}

/// Whether a backend error leaves the write outcome unknown.
pub(super) fn is_timeout_error(error: &str) -> bool {
    error.to_ascii_lowercase().contains("timed out")
}
