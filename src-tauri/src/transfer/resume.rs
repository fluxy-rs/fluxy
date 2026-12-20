//! Startup recovery: turning the checkpoints a previous run left behind back
//! into rows the user can retry or drop, and removing the ones whose peer is
//! no longer trusted.

use super::*;

impl TransferRuntime {
    /// Rebuild records for checkpoints a previous run left behind. Runs after
    /// attach_chat because a peer name comes from the address book; without a
    /// known peer the record still appears, named by its id, so nothing is lost.
    pub fn restore_interrupted(self: &Arc<Self>) {
        let ids = match self.checkpoints.list() {
            Ok(ids) => ids,
            Err(error) => {
                tracing::warn!(%error, "could not list transfer checkpoints");
                return;
            }
        };
        let mut restored = 0usize;
        let mut discarded = 0usize;
        for id in ids {
            let (manifest, checkpoint) = match self.checkpoints.load(id) {
                Ok(Some(pair)) => pair,
                // Complete on disk but unusable: no manifest, or progress that
                // does not match it. Nothing can resume that, and leaving it
                // means every future offer walks and parses it again.
                Ok(None) => {
                    let _ = self.checkpoints.remove(id);
                    discarded += 1;
                    continue;
                }
                Err(error) => match error {
                    // A read error can be transient (a busy or locked disk).
                    // Removing the directory here would throw away a resumable
                    // transfer over a momentary failure, so it stays for the
                    // next start.
                    fluxy_core::transfer::CheckpointError::Io(_) => {
                        tracing::debug!(%id, %error, "could not read a checkpoint; keeping it");
                        continue;
                    }
                    // A corrupt or unsupported checkpoint can never be resumed;
                    // keeping it means every offer walks and parses it again.
                    _ => {
                        let _ = self.checkpoints.remove(id);
                        discarded += 1;
                        continue;
                    }
                },
            };
            if checkpoint.state == fluxy_core::TransferState::Completed {
                // Builds before this one kept the directory after a finished
                // receive. Nothing can resume it, so it is removed here rather
                // than left for the next start to find.
                let _ = self.checkpoints.remove(id);
                discarded += 1;
                continue;
            }
            if checkpoint.state == fluxy_core::TransferState::Cancelled {
                // Keep the directory: a caller may have opted to keep a
                // cancelled checkpoint. Do not restore it - the state machine
                // restarts a cancelled entry from zero, so the row would say
                // interrupted and then re-download everything.
                continue;
            }
            let Some(device_id) = checkpoint.device_id else {
                tracing::debug!(%id, "checkpoint has no device; skipping restore");
                continue;
            };
            tracing::info!(
                id = %id,
                file = %checkpoint.file_name,
                device = ?checkpoint.device_id,
                state = ?checkpoint.state,
                "restoring an interrupted transfer"
            );
            let direction = match checkpoint.role {
                fluxy_core::transfer::TransferRole::Sender => TransferDirection::Send,
                fluxy_core::transfer::TransferRole::Receiver => TransferDirection::Receive,
            };
            let missing: u64 = checkpoint
                .received
                .missing_indices()
                .iter()
                .filter_map(|index| manifest.block_len(*index))
                .map(|length| length as u64)
                .sum();
            let done = manifest.file_size.saturating_sub(missing);
            let device_name = self
                .chat
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .and_then(|chat| chat.known_peer(device_id))
                .map(|peer| peer.name)
                // The fallback has to be the *peer* id, not the transfer id: the
                // row is titled by device, and a transfer-id prefix reads as a
                // device the user has never seen.
                .unwrap_or_else(|| device_id.to_string()[..8].to_string());
            let record = TransferRecord::interrupted(
                id,
                device_id,
                device_name,
                direction,
                checkpoint.file_name.clone(),
                manifest.file_size,
                done,
            );
            if let Ok(mut records) = self.records.lock() {
                records.insert(id, Arc::new(record));
                restored += 1;
            }
        }
        if discarded > 0 {
            tracing::info!(discarded, "dropped checkpoints that cannot be resumed");
        }
        if restored > 0 {
            // The UI pulls a snapshot on startup, so no event is needed here;
            // the restored records are simply present when it asks.
            tracing::info!(restored, "restored interrupted transfers from checkpoints");
        }

        self.drop_transfers_of_untrusted_devices();
    }

    /// Discard checkpoints whose device is no longer trusted.
    ///
    /// A checkpoint names its peer, and the peer can be unpaired long before
    /// the checkpoint expires. Restoring such a record produces a transfer that
    /// nothing in the UI can reach: no device row, no conversation, and - for a
    /// receive - bytes on disk nobody will finish. Older builds left exactly
    /// that behind, so this also repairs an existing install on the next start
    /// rather than only preventing new ones.
    fn drop_transfers_of_untrusted_devices(self: &Arc<Self>) {
        let trusted: std::collections::HashSet<Uuid> = match self.engine.lock() {
            Ok(engine) => engine
                .trusted_devices()
                .iter()
                .map(|entry| entry.device_id)
                .collect(),
            Err(_) => return,
        };

        let orphans: Vec<Uuid> = lock(&self.records)
            .values()
            .filter(|record| !trusted.contains(&record.device_id))
            .map(|record| record.transfer_id)
            .collect();

        if orphans.is_empty() {
            return;
        }

        for id in &orphans {
            if let Err(error) = self.checkpoints.remove(*id) {
                tracing::warn!(%error, transfer = %id, "could not remove an orphaned checkpoint");
            }
        }
        let mut records = lock(&self.records);
        for id in &orphans {
            records.remove(id);
        }
        drop(records);
        tracing::info!(
            count = orphans.len(),
            "dropped transfers whose device is not trusted"
        );
        self.hub.bump_snapshot();
    }
}
