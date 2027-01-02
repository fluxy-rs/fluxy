//! Self-written clipboard digests that the auto-send watcher must ignore.
//!
//! App-generated clipboard text (received chat text, inbound applies, and the
//! rule-export Copy action) is kept out of automatic offers separately from the
//! recent-applied/duplicate cache, so suppression can last as long as the text
//! stays on the clipboard and does not block a deliberate manual share. Writes
//! are tracked as pending until they settle or are observed, so a watcher tick
//! that sees the previous clipboard value, or a late completion after a timeout,
//! cannot drop the guard before the write lands.

use super::*;

impl ClipboardState {
    /// Whether `digest` is still text this app wrote to the clipboard.
    ///
    /// An observed pending digest confirms that write landed and promotes it to
    /// current. A current digest stays suppressed while pending writes are still
    /// in flight; any other observation clears only the settled current value,
    /// while pending writes survive because they may land after a pre-write tick
    /// or a timeout. This state is independent of `recent_applied`: it does not
    /// expire, evict, or clear on a connection reset while the text stays on the
    /// clipboard.
    pub fn is_self_written_current(&self, digest: &[u8; 32]) -> bool {
        let Ok(mut written) = self.self_written.lock() else {
            return false;
        };
        if let Some(index) = written.pending.iter().position(|pending| pending == digest) {
            // Serialized clipboard writes: once this write lands, older pending
            // entries have already run and cannot overwrite it later.
            written.pending.drain(..=index);
            written.current = Some(*digest);
            return true;
        }
        if written.current.as_ref() == Some(digest) {
            return true;
        }
        // The clipboard moved on. Drop only the settled guard; pending writes
        // have not landed yet and must survive this observation.
        written.current = None;
        false
    }

    /// Remember a digest this app is about to write as pending. This never
    /// clears the current guard or an older pending write, so a watcher tick
    /// that observes the previous clipboard value cannot drop the new guard.
    pub(super) fn mark_self_written(&self, digest: [u8; 32]) {
        let Ok(mut written) = self.self_written.lock() else {
            return;
        };
        if !written.pending.contains(&digest) {
            written.pending.push_back(digest);
        }
    }

    /// Mark a write as confirmed: it becomes the current self-written value and
    /// supersedes older pending writes (the clipboard worker is serialized).
    pub(super) fn settle_self_written(&self, digest: [u8; 32]) {
        if let Ok(mut written) = self.self_written.lock() {
            settle_self_written_locked(&mut written, digest);
        }
    }
}

/// Promote a confirmed write to current and retire older pending entries.
pub(super) fn settle_self_written_locked(written: &mut SelfWritten, digest: [u8; 32]) {
    if let Some(index) = written
        .pending
        .iter()
        .position(|pending| *pending == digest)
    {
        written.pending.drain(..=index);
        written.current = Some(digest);
    }
    // If the digest is no longer pending, a newer confirmed write already
    // superseded this completion (completion threads can report out of order);
    // a stale callback must not replace the newer current value.
}
