//! Queue scheduling: which queued transfer starts next, and the counter that
//! keeps the Android foreground service up while any of them is moving.

use super::*;

/// Creation-order stamp for the send queue. Time-ordered so two transfers
/// created in the same millisecond still start in the order they were queued.
static QUEUE_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_queue_seq() -> u64 {
    QUEUE_SEQ.fetch_add(1, Ordering::SeqCst)
}

impl TransferRuntime {
    /// Bracket one active transfer. The first one raises the Android foreground
    /// service, the last one lowers it; the counter makes overlapping transfers
    /// share a single notification.
    pub(super) fn enter_transfer(self: &Arc<Self>) {
        let count = self.active_transfers.fetch_add(1, Ordering::SeqCst) + 1;
        #[cfg(target_os = "android")]
        {
            if count != 1 {
                return;
            }
            let Some(app) = self.app.lock().ok().and_then(|slot| slot.clone()) else {
                return;
            };
            async_runtime::spawn(async move {
                use tauri::Manager;
                let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
                if let Err(error) = handle.foreground_start().await {
                    tracing::warn!(%error, "could not raise the transfer foreground service");
                }
            });
        }
        #[cfg(not(target_os = "android"))]
        let _ = count;
    }

    pub(super) fn leave_transfer(self: &Arc<Self>) {
        let count = self
            .active_transfers
            .fetch_sub(1, Ordering::SeqCst)
            .saturating_sub(1);
        #[cfg(target_os = "android")]
        {
            if count != 0 {
                return;
            }
            let Some(app) = self.app.lock().ok().and_then(|slot| slot.clone()) else {
                return;
            };
            async_runtime::spawn(async move {
                use tauri::Manager;
                let handle = app.state::<tauri_plugin_fluxy_mobile::FluxyMobile<tauri::Wry>>();
                if let Err(error) = handle.foreground_stop().await {
                    tracing::warn!(%error, "could not lower the transfer foreground service");
                }
            });
        }
        #[cfg(not(target_os = "android"))]
        let _ = count;
    }

    /// Promote queued sends while a slot is free. Called after every enqueue
    /// and after every terminal transition, so a freed slot is reused at once.
    ///
    /// The rest of a batch follows its first file immediately. A gesture of
    /// three files is one question, and holding part of it behind the cap made
    /// the receiver answer that question once per wave.
    pub fn pump_queue(self: &Arc<Self>) {
        let _pump = lock(&self.pump_lock);
        let limit = self.max_active();
        while self.occupied() < limit {
            let Some(record) = self.claim_next_queued() else {
                break;
            };
            let mut claimed = vec![record];
            if let Some(group) = claimed[0].group {
                while let Some(next) = self.claim_next_queued_in(group) {
                    claimed.push(next);
                }
            }
            for record in &claimed {
                self.emit_transfer(TransferEvent::Prepared {
                    transfer_id: record.transfer_id.to_string(),
                    direction: TransferDirection::Send,
                    device_id: record.device_id.to_string(),
                    device_name: record.device_name.clone(),
                    file_name: record.file_name.clone(),
                    total_files: record.total_files,
                    total_bytes: record.bytes_total,
                });
            }
            for record in claimed {
                let runtime = self.clone();
                async_runtime::spawn(async move { runtime.run_sender(record).await });
            }
        }
    }

    /// Promote accepted receives while a slot is free.
    ///
    /// The user answers one prompt for a whole batch, so every file of it is
    /// accepted at once. Only this keeps the pulls at the configured
    /// concurrency instead of starting one per accepted file.
    pub fn pump_receives(self: &Arc<Self>) {
        let _pump = lock(&self.pump_lock);
        while self.occupied() < self.max_active() {
            let Some(record) = self.claim_next_queued_receive() else {
                break;
            };
            self.emit_transfer(TransferEvent::Prepared {
                transfer_id: record.transfer_id.to_string(),
                direction: TransferDirection::Receive,
                device_id: record.device_id.to_string(),
                device_name: record.device_name.clone(),
                file_name: record.file_name.clone(),
                total_files: record.total_files,
                total_bytes: record.bytes_total,
            });
            let runtime = self.clone();
            async_runtime::spawn(async move { runtime.run_receiver(record).await });
        }
    }

    /// Claim the oldest queued send that belongs to one gesture.
    pub(super) fn claim_next_queued_in(&self, group: Uuid) -> Option<Arc<TransferRecord>> {
        let records = lock(&self.records);
        let mut next: Option<&Arc<TransferRecord>> = None;
        for record in records.values() {
            if record.direction != TransferDirection::Send
                || record.state() != TransferState::Queued
                || record.group != Some(group)
            {
                continue;
            }
            if next.is_none_or(|current| {
                (record.created_at_ms, record.queue_seq)
                    < (current.created_at_ms, current.queue_seq)
            }) {
                next = Some(record);
            }
        }
        let record = next.cloned();
        if let Some(record) = &record
            && !record.set_state(TransferState::Preparing)
        {
            return None;
        }
        record
    }

    /// Claim the oldest accepted receive that is waiting for a slot.
    pub(super) fn claim_next_queued_receive(&self) -> Option<Arc<TransferRecord>> {
        let records = lock(&self.records);
        let mut next: Option<&Arc<TransferRecord>> = None;
        for record in records.values() {
            if record.direction != TransferDirection::Receive
                || record.state() != TransferState::Queued
            {
                continue;
            }
            if next.is_none_or(|current| {
                (record.created_at_ms, record.queue_seq)
                    < (current.created_at_ms, current.queue_seq)
            }) {
                next = Some(record);
            }
        }
        let record = next.cloned();
        if let Some(record) = &record
            && !record.set_state(TransferState::Preparing)
        {
            return None;
        }
        record
    }

    /// Claim the oldest queued send by marking it as starting. Holding the
    /// registry lock makes the claim atomic, so two pumps never start the same
    /// record; ties fall back to the time-ordered transfer id (FIFO).
    pub(super) fn claim_next_queued(&self) -> Option<Arc<TransferRecord>> {
        let records = lock(&self.records);
        let mut next: Option<&Arc<TransferRecord>> = None;
        for record in records.values() {
            if record.direction != TransferDirection::Send
                || record.state() != TransferState::Queued
            {
                continue;
            }
            if next.is_none_or(|current| {
                (record.created_at_ms, record.queue_seq)
                    < (current.created_at_ms, current.queue_seq)
            }) {
                next = Some(record);
            }
        }
        let record = next.cloned();
        if let Some(record) = &record
            && !record.set_state(TransferState::Preparing)
        {
            return None;
        }
        record
    }
}
