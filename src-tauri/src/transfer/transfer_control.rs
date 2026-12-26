//! Queue capacity accounting, drag/drop intake and transfer control actions.

use super::*;

impl TransferRuntime {
    /// The configured global cap on simultaneous active transfers.
    pub(super) fn max_active(&self) -> usize {
        lock(&self.engine).config().max_active_transfers.max(1) as usize
    }

    /// Transfers that currently own a slot.
    pub(super) fn active_count(&self) -> usize {
        lock(&self.records)
            .values()
            .filter(|record| is_active_state(record.state()))
            .count()
    }

    /// Incoming offers that were admitted and are still waiting for the user.
    ///
    /// Offers of one batch count once. A selection of ten files is ten offers
    /// but one question, and charging a slot for each of them made the tenth
    /// arrive into a full house and be refused as busy.
    pub(super) fn offered_count(&self) -> usize {
        let records = lock(&self.records);
        let mut batches: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
        let mut loose = 0;
        for record in records.values() {
            if record.state() != TransferState::Offered {
                continue;
            }
            match record.group {
                Some(group) => {
                    batches.insert(group);
                }
                None => loose += 1,
            }
        }
        batches.len() + loose
    }

    /// Slots in use, including offers that were admitted but not answered yet.
    pub(super) fn occupied(&self) -> usize {
        self.active_count() + self.offered_count()
    }

    /// Handle a window drop: register every file and folder, then publish the
    /// batch so the send confirmation opens without another click.
    pub fn accept_drop(self: &Arc<Self>, paths: Vec<PathBuf>) {
        let (files, folders, rejected, skipped) = self.register_paths(&paths);
        if files.is_empty() && folders.is_empty() && rejected.is_empty() {
            return;
        }
        self.emit_transient(TransferEvent::FilesDropped {
            files,
            folders,
            rejected,
            skipped,
        });
    }

    /// Publish a drag-enter/leave transition once, without touching the
    /// snapshot version: hovering must never spam the WebView.
    pub fn set_drag_hover(&self, active: bool) {
        if self.drag_active.swap(active, Ordering::SeqCst) == active {
            return;
        }
        self.emit_transient(TransferEvent::DragHover { active });
    }

    /// Pause, resume, cancel, or retry one transfer.
    pub fn control(
        self: &Arc<Self>,
        transfer_id: &str,
        action: TransferAction,
    ) -> Result<TransferSummary, IpcError> {
        let id = parse_uuid(transfer_id, "transfer")?;
        let record = self.record(id)?;
        let session = lock(&record.session).clone();
        match action {
            TransferAction::Pause => {
                // A queued transfer has no driver to pause, and marking it
                // Paused would take it out of the queue for good: nothing would
                // resume it. Leave it waiting for its slot.
                if record.state() == TransferState::Queued {
                    return Ok(self.record(id)?.summary());
                }
                if record.state().can_transition(TransferState::Paused)
                    && record.control().pause()
                    && record.set_state(TransferState::Paused)
                {
                    send_control(session, TransferMessage::Pause { transfer_id: id });
                    self.emit_transfer(TransferEvent::Paused {
                        transfer_id: id.to_string(),
                    });
                }
            }
            TransferAction::Resume => {
                // Likewise a queued transfer was never paused; resuming it would
                // mark it Transferring with nothing driving it.
                if record.state() == TransferState::Queued {
                    return Ok(self.record(id)?.summary());
                }
                if record.state().can_transition(TransferState::Transferring)
                    && record.control().resume()
                    && record.set_state(TransferState::Transferring)
                {
                    send_control(session, TransferMessage::Resume { transfer_id: id });
                    self.emit_transfer(TransferEvent::Resumed {
                        transfer_id: id.to_string(),
                    });
                }
            }
            TransferAction::Cancel => {
                if record.state() != TransferState::Cancelled
                    && record.set_state(TransferState::Cancelled)
                {
                    record.control().cancel();
                    send_control(session, TransferMessage::Cancel { transfer_id: id });
                    self.emit_transfer(TransferEvent::Cancelled {
                        transfer_id: id.to_string(),
                    });
                    self.pump_queue();
                    self.pump_receives();
                }
            }
            TransferAction::Retry => {
                let state = record.state();
                if !matches!(
                    state,
                    TransferState::Failed | TransferState::Cancelled | TransferState::Preparing
                ) {
                    return Err(IpcError {
                        code: "transfer".into(),
                        code_number: 3001,
                        message: "only a failed, cancelled, or pending transfer can be retried"
                            .into(),
                        retryable: false,
                    });
                }
                if record.direction == TransferDirection::Receive {
                    // Only the sender owns the offer/manifest stream. Queueing a
                    // receive again started a pull that nobody was serving and
                    // sat for the full 30s manifest timeout. The sender re-offers
                    // on retry and this side follows the existing offer.
                    return Err(IpcError {
                        code: "receiver_retry_sender".into(),
                        code_number: 3001,
                        message: "ask the sender to retry this transfer".into(),
                        retryable: true,
                    });
                }
                *lock(&record.control) = TransferControl::new();
                *lock(&record.failure) = None;
                *lock(&record.decision) = None;
                record.deduplicated.store(false, Ordering::SeqCst);
                // A retry is a new attempt, so it goes back through the queue
                // instead of jumping the active-transfer cap. The attempt bump
                // and Queued transition share the state lock with the old
                // verification waiter, so it cannot complete the new attempt.
                if !record.begin_retry_attempt() {
                    return Err(IpcError {
                        code: "transfer".into(),
                        code_number: 3001,
                        message: "the transfer state changed before retry could start".into(),
                        retryable: true,
                    });
                }
                self.emit_transfer(TransferEvent::Queued {
                    transfer_id: id.to_string(),
                    direction: TransferDirection::Send,
                    device_id: record.device_id.to_string(),
                    device_name: record.device_name.clone(),
                    file_name: record.file_name.clone(),
                    total_files: record.total_files,
                    total_bytes: record.bytes_total,
                });
                self.pump_queue();
            }
        }
        Ok(self.record(id)?.summary())
    }

    /// Pause every transfer that is moving bytes right now.
    ///
    /// Called before the LAN listener is rebound: a network change would
    /// otherwise fail each active transfer on a dead socket. Paused records keep
    /// their checkpoints, and the existing resume path continues from there.
    pub fn pause_active(self: &Arc<Self>) {
        let ids = lock(&self.records)
            .values()
            .filter(|record| record.state() == TransferState::Transferring)
            .map(|record| record.transfer_id.to_string())
            .collect::<Vec<_>>();
        for id in ids {
            if let Err(error) = self.control(&id, TransferAction::Pause) {
                tracing::warn!(transfer_id = %id, message = %error.message, "unable to pause a transfer before rebinding");
            }
        }
    }
}

impl TransferRecord {
    pub(super) fn state(&self) -> TransferState {
        *lock(&self.state)
    }

    /// Atomically renew an offer and invalidate every older expiry timer.
    /// Returns false when the state no longer allows renewal.
    pub(super) fn renew_offer_attempt(&self) -> bool {
        let _lifecycle = lock(&self.offer_lifecycle);
        let mut state = lock(&self.state);
        if !matches!(*state, TransferState::Cancelled | TransferState::Offered) {
            return false;
        }
        self.offer_expiry_attempt.fetch_add(1, Ordering::SeqCst);
        *state = TransferState::Offered;
        self.updated_at_ms.store(now_ms(), Ordering::SeqCst);
        true
    }

    /// Atomically check the timer generation and transition Offered -> Failed.
    /// A renewal takes the same state lock and bumps the generation first.
    pub(super) fn claim_offer_expiry(&self, attempt: u64) -> bool {
        let mut state = lock(&self.state);
        if *state != TransferState::Offered
            || self.offer_expiry_attempt.load(Ordering::SeqCst) != attempt
        {
            return false;
        }
        *state = TransferState::Failed;
        self.updated_at_ms.store(now_ms(), Ordering::SeqCst);
        true
    }

    /// Atomically invalidate an old sender attempt and queue a retry.
    pub(super) fn begin_retry_attempt(&self) -> bool {
        let mut state = lock(&self.state);
        if !matches!(
            *state,
            TransferState::Failed | TransferState::Cancelled | TransferState::Preparing
        ) {
            return false;
        }
        self.attempt.fetch_add(1, Ordering::SeqCst);
        *state = TransferState::Queued;
        self.updated_at_ms.store(now_ms(), Ordering::SeqCst);
        true
    }

    /// Atomically verify the sender attempt and claim Completed for it.
    pub(super) fn complete_if_attempt(&self, attempt: u64) -> bool {
        let mut state = lock(&self.state);
        if self.attempt.load(Ordering::SeqCst) != attempt
            || !matches!(*state, TransferState::Transferring | TransferState::Paused)
        {
            return false;
        }
        *state = TransferState::Completed;
        self.updated_at_ms.store(now_ms(), Ordering::SeqCst);
        true
    }
}
