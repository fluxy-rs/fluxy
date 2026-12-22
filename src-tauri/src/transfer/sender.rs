//! The sending task: wait for the peer decision, build or reuse the manifest,
//! then serve chunk requests until the file is delivered or the sender gives up.

use super::*;

impl TransferRuntime {
    pub(super) async fn run_sender(self: Arc<Self>, record: Arc<TransferRecord>) {
        self.enter_transfer();
        let outcome = self.send_inner(&record).await;
        self.leave_transfer();
        match outcome {
            Ok(()) => self.complete(&record),
            Err(SendFailure::Canceled) => self.cancelled(&record),
            // The TRANSFER_REJECT frame carries the peer's own code and message
            // and is handled before the waiting send task wakes. Only fill in a
            // generic reason when nothing was recorded, or a full receiver or a
            // bad batch would be reported as a plain refusal.
            Err(SendFailure::Rejected { code, message }) => {
                if record.state() != TransferState::Failed {
                    self.fail_with(
                        &record,
                        TransferFailure {
                            code,
                            code_number: 3001,
                            message,
                            retryable: true,
                        },
                    );
                }
            }
            // A cancel can arrive after the decision; the send file error is
            // the same cancellation, so the row must end Cancelled rather than
            // Failed.
            Err(SendFailure::Transfer(TransferError::Canceled)) => self.cancelled(&record),
            Err(SendFailure::Transfer(error)) => self.fail(&record, error),
        }
    }

    async fn send_inner(&self, record: &Arc<TransferRecord>) -> Result<(), SendFailure> {
        // Hold this file at the batch barrier for its whole attempt. Dropping
        // the guard releases the others, so one file that cannot be hashed or
        // cannot find a session does not leave its batch waiting forever.
        let mut arrival = record
            .barrier
            .as_ref()
            .map(|barrier| BatchArrival::new(barrier.clone()));
        let session = self.wait_for_session(record).await?;
        *lock(&record.session) = Some(session.clone());
        let manifest_started = Instant::now();
        // Hash under a gate: a batch releases its offers together, but it must
        // not hash a hundred files at once. The permit is dropped before the
        // barrier, so queueing for it cannot hold the batch open.
        let hash_permit = self.hash_gate.acquire().await.map_err(|_| {
            SendFailure::Transfer(TransferError::Control("the hashing gate closed".into()))
        })?;
        let (manifest, source) = self.build_manifest(record).await?;
        drop(hash_permit);
        tracing::info!(
            file = %record.file_name,
            bytes = manifest.file_size,
            elapsed_ms = manifest_started.elapsed().as_millis() as u64,
            "manifest ready; offering the transfer"
        );
        // Offer only once the whole gesture is hashed: the receiver then sees
        // one arrival and asks once, instead of once per wave.
        if let Some(arrival) = arrival.as_mut() {
            arrival.arrive_and_wait().await;
        }
        let mut offer = TransferOfferDraft::file(
            record.transfer_id,
            record.file_name.clone(),
            manifest.file_size,
            manifest.block_size,
            manifest.root_hash,
            manifest.manifest_digest,
            manifest.to_bytes(),
        );
        if let Some(group) = record.group {
            offer.batch_id = Some(group);
        }
        if let Some(tag) = &record.batch {
            offer.batch_id = Some(tag.batch_id);
            offer.root_name = Some(tag.root_name.clone());
            offer.relative_path = Some(tag.relative_path.clone());
            let send = lock(&self.batch_sends).get(&tag.batch_id).cloned();
            if let Some(send) = send
                && !send.entries_taken.swap(true, Ordering::SeqCst)
            {
                // The first sub-transfer of the batch describes the whole
                // folder; later ones only name their own relative path.
                offer.entries = send
                    .plan
                    .entries
                    .iter()
                    .map(|entry| BatchEntryWire {
                        relative_path: entry.relative_path.clone(),
                        size: entry.size,
                        mtime_ms: entry.mtime_ms,
                        is_dir: entry.is_dir,
                    })
                    .collect();
                offer.total_files = send.plan.file_count() as u32;
                offer.total_bytes = send.plan.total_bytes();
            }
        }
        session
            .sender
            .send_transfer(TransferMessage::Offer(Box::new(offer)))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "sending the transfer offer failed");
                SendFailure::Transfer(TransferError::Control(error.to_string()))
            })?;
        tracing::debug!(file = %record.file_name, "offer sent; waiting for the peer decision");
        if self.wait_for_decision(record).await? {
            tracing::info!(file = %record.file_name, "the receiver already has this content; nothing to send");
            return Ok(());
        }
        record.set_state(TransferState::Transferring);
        let identity = self
            .identity()
            .map_err(|error| SendFailure::Transfer(TransferError::Control(error.message)))?;
        let control = record.control();
        match send_file(
            &session.connection,
            &identity,
            session.session_id,
            record.transfer_id,
            manifest,
            source,
            self.config,
            Some(&control),
        )
        .await
        {
            Ok(_) => {}
            // A duplicate answer can land after the accept and cancel the wait
            // for a stream that will never open. The receiver already has the
            // content, so this counts as delivered.
            Err(TransferError::Canceled) if record.deduplicated.load(Ordering::SeqCst) => {
                return Ok(());
            }
            Err(error) => return Err(SendFailure::Transfer(error)),
        }
        let _ = session
            .sender
            .send_transfer(TransferMessage::Complete {
                transfer_id: record.transfer_id,
            })
            .await;
        Ok(())
    }

    async fn wait_for_session(
        &self,
        record: &Arc<TransferRecord>,
    ) -> Result<TransferSession, SendFailure> {
        let deadline = Instant::now() + SESSION_TIMEOUT;
        tracing::info!(device = %record.device_id, "waiting for a chat session to send on");
        loop {
            if record.control().is_cancelled() {
                return Err(SendFailure::Canceled);
            }
            let chat = lock(&self.chat).clone();
            if let Some(chat) = chat
                && let Some(session) = chat.transfer_session(record.device_id)
            {
                // Compare the connection's health, not its remote address: an
                // accepted connection reports the peer's ephemeral source port,
                // so comparing it with the port the peer listens on rejected
                // perfectly good sessions on every retry.
                if session.connection.close_reason().is_some() {
                    tracing::info!(
                        remote = %session.connection.remote_address(),
                        "chat session is already closed; waiting for a new one"
                    );
                } else {
                    tracing::info!("chat session acquired; hashing the file");
                    return Ok(session);
                }
            }
            if Instant::now() >= deadline {
                tracing::warn!(
                    device = %record.device_id,
                    file = %record.file_name,
                    "no chat session became ready before the deadline"
                );
                return Err(SendFailure::Transfer(TransferError::Timeout));
            }
            tokio::time::sleep(PROGRESS_THROTTLE).await;
        }
    }

    async fn build_manifest(
        &self,
        record: &Arc<TransferRecord>,
    ) -> Result<(Arc<Manifest>, Arc<dyn FileSource>), SendFailure> {
        let plan = lock(&record.source)
            .clone()
            .ok_or(SendFailure::Transfer(TransferError::Timeout))?;
        let manager = self.manager();
        let source = manager
            .open_source(plan.handle)
            .map_err(|error| SendFailure::Transfer(error.into()))?;
        let key = ManifestCache::key_for_source(&plan.source_key, BLOCK_SIZE);
        let options = ManifestOptions {
            block_size: BLOCK_SIZE,
            ..ManifestOptions::default()
        };
        let cached = self
            .manifests
            .get_or_compute(&key, source.as_ref(), options, &mut |_progress| {})
            .map_err(|error| {
                SendFailure::Transfer(TransferError::InvalidManifest(error.to_string()))
            })?;
        Ok((Arc::new(cached.manifest), Arc::from(source)))
    }

    async fn wait_for_decision(&self, record: &Arc<TransferRecord>) -> Result<bool, SendFailure> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        *lock(&record.pending_accept) = Some(sender);
        // Re-check after installing the waiter: the decision may have landed
        // between the offer going out and this point.
        if let Some(decision) = *lock(&record.decision) {
            *lock(&record.pending_accept) = None;
            return Self::decision_outcome(decision);
        }
        match tokio::time::timeout(OFFER_TIMEOUT, receiver).await {
            Ok(Ok(decision)) => Self::decision_outcome(decision),
            Ok(Err(_)) => Err(SendFailure::Canceled),
            Err(_) => {
                *lock(&record.pending_accept) = None;
                Err(SendFailure::Transfer(TransferError::Timeout))
            }
        }
    }

    fn decision_outcome(decision: PeerDecision) -> Result<bool, SendFailure> {
        match decision {
            PeerDecision::Accept => Ok(false),
            PeerDecision::Duplicate => Ok(true),
            PeerDecision::Reject => Err(SendFailure::Rejected {
                code: "rejected".into(),
                message: "the receiver declined the transfer".into(),
            }),
        }
    }
}
