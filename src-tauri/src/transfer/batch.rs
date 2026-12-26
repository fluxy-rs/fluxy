//! Batch bookkeeping: the barrier that keeps one gesture arriving together,
//! the membership tag each file carries, and the per-batch state both sides
//! need while the files move.

use super::*;

/// Holds every file of one gesture between hashing and offering.
///
/// Hashing is per file and its cost depends on the size, so a batch that starts
/// together would otherwise reach the receiver in whatever order the hashes
/// finish. The receiver then sees one gesture as several arrivals and asks once
/// per wave - the second dialog a three-file send showed.
pub(super) struct BatchBarrier {
    pub(super) remaining: AtomicUsize,
    pub(super) ready: tokio::sync::Notify,
}

impl BatchBarrier {
    pub(super) fn new(count: usize) -> Self {
        Self {
            remaining: AtomicUsize::new(count),
            ready: tokio::sync::Notify::new(),
        }
    }

    /// Say that this member is done hashing (or failed). The last one releases
    /// every waiter.
    ///
    /// Saturating: a retried transfer keeps its batch's barrier, and by then the
    /// counter is already at zero. Decrementing through zero would wrap it and
    /// leave the retry waiting for a batch that has long since gone.
    pub(super) fn release(&self) {
        let released = self
            .remaining
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_sub(1)
            });
        if released == Ok(1) {
            self.ready.notify_waiters();
        }
    }

    pub(super) async fn wait(&self) {
        loop {
            let notified = self.ready.notified();
            tokio::pin!(notified);
            // Register before checking: a release that lands in between wakes
            // this waiter instead of being missed.
            notified.as_mut().enable();
            if self.remaining.load(Ordering::SeqCst) == 0 {
                return;
            }
            notified.await;
        }
    }
}

/// One member's place at a [`BatchBarrier`].
///
/// Dropping it without arriving releases the others, so one file that cannot be
/// hashed does not leave the rest of its batch waiting forever.
pub(super) struct BatchArrival {
    pub(super) barrier: Arc<BatchBarrier>,
    pub(super) released: bool,
}

impl BatchArrival {
    pub(super) fn new(barrier: Arc<BatchBarrier>) -> Self {
        Self {
            barrier,
            released: false,
        }
    }

    pub(super) async fn arrive_and_wait(&mut self) {
        if !self.released {
            self.released = true;
            self.barrier.release();
        }
        self.barrier.wait().await;
    }
}

impl Drop for BatchArrival {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            self.barrier.release();
        }
    }
}

/// Batch membership of one sub-transfer.
#[derive(Clone, Debug)]
pub(super) struct BatchTag {
    pub(super) batch_id: Uuid,
    pub(super) root_name: String,
    pub(super) relative_path: String,
}

/// Where one batch writes on this device.
pub(super) struct BatchRoot {
    pub(super) root: PathBuf,
    /// Per-entry modification times from the declared entry list. That list
    /// may arrive after the first file offer because folder tasks run
    /// concurrently, so an existing root is updated when it lands.
    pub(super) mtimes: std::collections::HashMap<String, i64>,
}

/// The batch fields of one incoming offer.
pub(super) struct BatchOffer {
    pub(super) batch_id: Option<Uuid>,
    pub(super) root_name: Option<String>,
    pub(super) relative_path: Option<String>,
    pub(super) entries: Vec<BatchEntryWire>,
}

/// Why a batch offer was refused before any file was created.
#[derive(Debug)]
pub(super) struct BatchRejection {
    pub(super) code: &'static str,
    pub(super) message: String,
}

impl BatchRejection {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Shared state for one outgoing batch: the first offer carries the entry list
/// and later ones only their own relative path.
pub(super) struct BatchSend {
    pub(super) plan: BatchPlan,
    pub(super) entries_taken: std::sync::atomic::AtomicBool,
}
