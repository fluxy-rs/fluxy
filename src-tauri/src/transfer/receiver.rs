//! The receiving side: answering an offer, accepting or rejecting it, and the
//! pull that writes the file, checks it against the root hash and reports the
//! outcome.

use super::*;

impl TransferRuntime {
    /// Accept or reject an incoming offer.
    pub fn respond(
        self: &Arc<Self>,
        transfer_id: &str,
        accepted: bool,
    ) -> Result<TransferSummary, IpcError> {
        let id = parse_uuid(transfer_id, "transfer")?;
        let record = self.record(id)?;
        if record.direction != TransferDirection::Receive {
            return Err(IpcError::internal(
                "only an incoming transfer can be accepted",
            ));
        }
        // Answering an offer twice (a double click, an offer that expired
        // between render and click) must not restart a transfer.
        if record.state() != TransferState::Offered {
            return Ok(record.summary());
        }
        // Android can only write a file the user can open after a folder was
        // chosen; refusing here leaves the offer answerable instead of
        // completing into a private directory nobody can reach.
        #[cfg(target_os = "android")]
        if accepted && !self.receive_dir_ready() {
            return Err(IpcError {
                code: "receive_dir_missing".into(),
                code_number: 4602,
                message: "choose a receive folder before accepting".into(),
                retryable: false,
            });
        }
        // Remember the answer for the whole gesture: a batch reaches the
        // receiver as one offer per file, and a file that arrives late must
        // follow the answer already given instead of asking again.
        if let Some(group) = record.group {
            self.remember_answer(group, accepted);
        }
        if accepted {
            self.accept(record);
        } else {
            self.reject(record, "rejected", "the receiver declined the transfer");
        }
        Ok(self.record(id)?.summary())
    }

    /// Decline one offer and tell the sender, without a prompt.
    fn reject(self: &Arc<Self>, record: Arc<TransferRecord>, code: &str, message: &str) {
        record.set_state(TransferState::Cancelled);
        if let Some(session) = lock(&record.session).clone() {
            let transfer_id = record.transfer_id;
            let code = code.to_string();
            let message = message.to_string();
            async_runtime::spawn(async move {
                let _ = session
                    .sender
                    .send_transfer(TransferMessage::Reject {
                        transfer_id,
                        code,
                        message,
                    })
                    .await;
            });
        }
        self.emit_transfer(TransferEvent::Cancelled {
            transfer_id: record.transfer_id.to_string(),
        });
        self.pump_queue();
        self.pump_receives();
    }

    fn accept(self: &Arc<Self>, record: Arc<TransferRecord>) {
        // Auto-accept reaches this without going through respond(); without a
        // chosen folder the file would land where the user cannot see it, so the
        // offer is declined with a code the sender can report.
        #[cfg(target_os = "android")]
        if !self.receive_dir_ready() {
            self.reject(
                record,
                "receive_dir_missing",
                "choose a receive folder before accepting",
            );
            return;
        }
        // Accepted, not started. The user answers one prompt for a whole batch,
        // so every file of it is accepted here; the pull itself waits for a
        // free slot, which is what keeps the transfers at the configured
        // concurrency instead of starting one per file.
        record.set_state(TransferState::Queued);
        self.emit_transfer(TransferEvent::Queued {
            transfer_id: record.transfer_id.to_string(),
            direction: TransferDirection::Receive,
            device_id: record.device_id.to_string(),
            device_name: record.device_name.clone(),
            file_name: record.file_name.clone(),
            total_files: record.total_files,
            total_bytes: record.bytes_total,
        });
        let Some(session) = lock(&record.session).clone() else {
            self.fail(
                &record,
                TransferError::Control("the transfer has no control session".into()),
            );
            return;
        };
        let id = record.transfer_id;
        async_runtime::spawn(async move {
            // The sender starts its transfer stream when this arrives, so it
            // has to go out even while the pull is still queued.
            let _ = session
                .sender
                .send_transfer(TransferMessage::Accept { transfer_id: id })
                .await;
        });
        self.pump_receives();
    }

    /// Route one transfer control frame received on a chat session.
    pub fn handle_peer_event(
        self: &Arc<Self>,
        device_id: Uuid,
        device_name: &str,
        session: TransferSession,
        event: SessionEvent,
    ) {
        match event {
            SessionEvent::TransferOffer {
                transfer_id,
                file_name,
                file_size,
                block_size,
                root_hash,
                manifest_digest,
                total_files,
                total_bytes,
                manifest,
                batch_id,
                root_name,
                relative_path,
                entries,
            } => self.handle_offer(
                device_id,
                device_name,
                session,
                transfer_id,
                file_name,
                file_size,
                block_size,
                root_hash,
                manifest_digest,
                total_files,
                total_bytes,
                manifest,
                BatchOffer {
                    batch_id,
                    root_name,
                    relative_path,
                    entries,
                },
            ),
            SessionEvent::TransferAccept { transfer_id } => {
                self.resolve(transfer_id, PeerDecision::Accept);
            }
            SessionEvent::TransferDuplicate { transfer_id } => {
                tracing::info!(%transfer_id, "the peer already has this content");
                self.resolve(transfer_id, PeerDecision::Duplicate);
            }
            SessionEvent::TransferReject {
                transfer_id,
                code,
                message,
            } => {
                if let Some(record) = self.get(transfer_id) {
                    self.fail_with(
                        &record,
                        TransferFailure {
                            code: code.clone(),
                            code_number: 3001,
                            message: message.clone(),
                            retryable: true,
                        },
                    );
                }
                self.resolve(transfer_id, PeerDecision::Reject);
            }
            SessionEvent::TransferProgress {
                transfer_id,
                bytes_done,
                bytes_total,
            } => self.on_progress(transfer_id, bytes_done, bytes_total),
            SessionEvent::TransferComplete { transfer_id } => {
                if let Some(record) = self.get(transfer_id)
                    && record.state() == TransferState::Transferring
                {
                    self.complete(&record);
                }
            }
            SessionEvent::TransferError {
                transfer_id,
                code,
                message,
                retryable,
            } => {
                if let Some(record) = self.get(transfer_id) {
                    self.fail_with(
                        &record,
                        TransferFailure {
                            code,
                            code_number: 3001,
                            message,
                            retryable,
                        },
                    );
                }
            }
            SessionEvent::TransferPause { transfer_id } => {
                if let Some(record) = self.get(transfer_id) {
                    // A queued transfer has no driver: marking it Paused would
                    // take it out of the queue with nothing left to resume it.
                    if record.state() == TransferState::Queued {
                        tracing::info!(%transfer_id, "ignoring a pause for a transfer that has not started");
                    } else {
                        record.control().pause();
                        record.set_state(TransferState::Paused);
                        self.emit_transfer(TransferEvent::Paused {
                            transfer_id: transfer_id.to_string(),
                        });
                    }
                }
            }
            SessionEvent::TransferCancel { transfer_id } => {
                if let Some(record) = self.get(transfer_id) {
                    record.control().cancel();
                    record.set_state(TransferState::Cancelled);
                    self.emit_transfer(TransferEvent::Cancelled {
                        transfer_id: transfer_id.to_string(),
                    });
                    self.pump_queue();
                    self.pump_receives();
                }
            }
            SessionEvent::TransferResume { transfer_id } => {
                if let Some(record) = self.get(transfer_id) {
                    if record.state() == TransferState::Queued {
                        tracing::info!(%transfer_id, "ignoring a resume for a transfer that has not started");
                    } else {
                        record.control().resume();
                        record.set_state(TransferState::Transferring);
                        self.emit_transfer(TransferEvent::Resumed {
                            transfer_id: transfer_id.to_string(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// A batch offer names one file inside a folder. Placement validates the
    /// relative path, creates the batch root (once) and the empty directories it
    /// declared, and returns the sink directory plus the safe file name.
    pub(super) fn place_batch_offer(
        &self,
        batch: &BatchOffer,
        file_size: u64,
    ) -> Result<Option<(BatchTag, PathBuf, String)>, BatchRejection> {
        let (batch_id, root_name, relative_path) =
            match (&batch.batch_id, &batch.root_name, &batch.relative_path) {
                (None, _, _) => {
                    if !batch.entries.is_empty() {
                        return Err(BatchRejection::new(
                            "invalid_batch",
                            "an entry list arrived without a batch id",
                        ));
                    }
                    return Ok(None);
                }
                (Some(id), Some(root), Some(path)) => (*id, root.clone(), path.clone()),
                // A plain multi-file selection: the id groups the files into one
                // confirmation, and there is nothing to place on disk. It is not
                // a folder batch that lost its root.
                (Some(_), None, None) if batch.entries.is_empty() => return Ok(None),
                _ => {
                    return Err(BatchRejection::new(
                        "invalid_batch",
                        "the offer is missing its batch root or relative path",
                    ));
                }
            };
        validate_relative_path(&relative_path)
            .map_err(|error| BatchRejection::new("file_access", error.to_string()))?;

        // The entry list, when present, has to describe this exact file.
        let mut declared = None;
        if !batch.entries.is_empty() {
            let entries = batch
                .entries
                .iter()
                .map(|entry| BatchEntry {
                    relative_path: entry.relative_path.clone(),
                    size: entry.size,
                    mtime_ms: entry.mtime_ms,
                    is_dir: entry.is_dir,
                })
                .collect::<Vec<_>>();
            let plan = BatchPlan::new(batch_id, root_name.clone(), entries)
                .map_err(|error| BatchRejection::new("invalid_batch", error.to_string()))?;
            match plan.entry(&relative_path) {
                Some(entry) if !entry.is_dir && entry.size == file_size => {}
                _ => {
                    return Err(BatchRejection::new(
                        "invalid_batch",
                        "the relative path is not part of the batch entry list",
                    ));
                }
            }
            declared = Some(plan);
        }

        let root = {
            let mut batches = lock(&self.batches);
            match batches.get(&batch_id) {
                Some(existing) => existing.root.clone(),
                None => {
                    let root = unique_batch_root(&self.receive_root(), &root_name);
                    if let Err(error) = std::fs::create_dir_all(&root) {
                        return Err(BatchRejection::new(
                            "file_access",
                            format!("cannot create the batch root: {error}"),
                        ));
                    }
                    if let Some(plan) = &declared {
                        for directory in plan.empty_directories() {
                            match BatchPlan::resolve(&root, directory) {
                                Ok(path) => {
                                    if let Err(error) = std::fs::create_dir_all(&path) {
                                        return Err(BatchRejection::new(
                                            "file_access",
                                            format!("cannot create {directory}: {error}"),
                                        ));
                                    }
                                }
                                Err(error) => {
                                    return Err(BatchRejection::new(
                                        "file_access",
                                        error.to_string(),
                                    ));
                                }
                            }
                        }
                    }
                    batches.insert(batch_id, BatchRoot { root: root.clone() });
                    root
                }
            }
        };

        let (parent, name) = match relative_path.rsplit_once('/') {
            Some((parent, name)) => (parent, name),
            None => ("", relative_path.as_str()),
        };
        let sink_dir = if parent.is_empty() {
            root
        } else {
            BatchPlan::resolve(&root, parent)
                .map_err(|error| BatchRejection::new("file_access", error.to_string()))?
        };
        if let Err(error) = std::fs::create_dir_all(&sink_dir) {
            return Err(BatchRejection::new(
                "file_access",
                format!("cannot create the containing directory: {error}"),
            ));
        }
        let tag = BatchTag {
            batch_id,
            root_name: sanitize_root_name(&root_name),
            relative_path: relative_path.clone(),
        };
        Ok(Some((tag, sink_dir, name.to_string())))
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_offer(
        self: &Arc<Self>,
        device_id: Uuid,
        device_name: &str,
        session: TransferSession,
        transfer_id: Uuid,
        file_name: String,
        file_size: u64,
        block_size: u32,
        root_hash: [u8; 32],
        manifest_digest: [u8; 32],
        total_files: u32,
        total_bytes: u64,
        manifest_bytes: Vec<u8>,
        batch: BatchOffer,
    ) {
        tracing::info!(
            %device_id,
            device_name = %device_name,
            file = %file_name,
            "offer received; name as advertised by the sender"
        );
        // A batch sub-transfer is placed under its own root, validated against
        // the entry list, and refused outright when anything does not line up.
        // Refuse an offer that would not fit. Doing this before anything is
        // accepted keeps the sender's retry cheap and avoids a half-written
        // file that fails at the last block.
        if let Ok(available) = fs2::available_space(self.receive_root())
            && total_bytes > available
        {
            tracing::warn!(
                needed = total_bytes,
                available,
                "rejecting a transfer that does not fit"
            );
            let message = TransferMessage::Reject {
                transfer_id,
                // "disk_full" is the protocol's stable code for this case and has
                // copy in both locales, so the sender shows a real reason.
                code: code_name(ErrorCode::DiskFull).into(),
                message: format!(
                    "not enough free space: {total_bytes} bytes needed, {available} available"
                ),
            };
            async_runtime::spawn(async move {
                let _ = session.sender.send_transfer(message).await;
            });
            return;
        }
        let placement = match self.place_batch_offer(&batch, file_size) {
            Ok(placement) => placement,
            Err(rejection) => {
                let message = TransferMessage::Reject {
                    transfer_id,
                    code: rejection.code.into(),
                    message: rejection.message,
                };
                async_runtime::spawn(async move {
                    let _ = session.sender.send_transfer(message).await;
                });
                return;
            }
        };
        let (batch_tag, sink_dir, file_name) = match placement {
            Some((tag, dir, name)) => (Some(tag), Some(dir), name),
            None => (None, None, file_name),
        };
        // The gesture this offer belongs to. A folder and a plain multi-file
        // selection alike name it; only a folder also has a placement tag.
        let group = batch.batch_id;
        let manifest = match Manifest::from_bytes(&manifest_bytes) {
            Ok(manifest)
                if manifest.file_size == file_size
                    && manifest.block_size == block_size
                    && manifest.root_hash == root_hash
                    && manifest.manifest_digest == manifest_digest =>
            {
                manifest
            }
            _ => {
                let message = TransferMessage::Reject {
                    transfer_id,
                    code: "invalid_manifest".into(),
                    message: "the offered manifest does not match its summary".into(),
                };
                async_runtime::spawn(async move {
                    let _ = session.sender.send_transfer(message).await;
                });
                return;
            }
        };
        if let Err(error) = fluxy_core::files::validate_file_name(&file_name) {
            let message = TransferMessage::Reject {
                transfer_id,
                code: "file_access".into(),
                message: error.to_string(),
            };
            async_runtime::spawn(async move {
                let _ = session.sender.send_transfer(message).await;
            });
            return;
        }

        // The receiver already holds this content: answer without a record,
        // without a prompt, and without a transfer stream. Otherwise the pull
        // discovers the duplicate only after the user answered, and the sender
        // is already waiting for a stream a duplicate never opens.
        if lock(&self.received_hashes).contains(&manifest.root_hash) {
            tracing::info!(file = %file_name, "content already present; answering the offer as a duplicate");
            let message = TransferMessage::Duplicate { transfer_id };
            async_runtime::spawn(async move {
                match session.sender.send_transfer(message).await {
                    Ok(id) => tracing::info!(%id, "duplicate answer sent"),
                    Err(error) => tracing::warn!(%error, "sending the duplicate answer failed"),
                }
            });
            return;
        }

        let offer = OfferPlan {
            manifest,
            file_name: file_name.clone(),
            sink_dir,
        };
        if let Some(existing) = self.get(transfer_id) {
            *lock(&existing.session) = Some(session);
            *lock(&existing.offer) = Some(offer);
            if matches!(
                existing.state(),
                TransferState::Failed | TransferState::Preparing | TransferState::Interrupted
            ) {
                // A retried sender re-offers the same id; resume without asking
                // the user again. Interrupted belongs here for the same reason
                // and one more: the row was rebuilt from an on-disk checkpoint
                // after a process death, and that state deliberately has no
                // retry affordance in the UI - routing it through emit_offer
                // left the offer waiting for a button that does not exist.
                self.accept(existing);
            } else {
                self.emit_offer(&existing);
            }
            return;
        }

        // A batch is one question and one slot. Once any file of it is in
        // flight, the rest belong to the same gesture the user already answered
        // and must not be refused for filling a slot the batch already owns.
        let group_in_flight = group.is_some_and(|group| {
            lock(&self.records).values().any(|record| {
                record.group == Some(group)
                    && !matches!(
                        record.state(),
                        TransferState::Completed | TransferState::Failed | TransferState::Cancelled
                    )
            })
        });
        if !group_in_flight && self.occupied() >= self.max_active() {
            let message = TransferMessage::Reject {
                transfer_id,
                code: code_name(ErrorCode::PeerBusy).into(),
                message: "this device is already running the maximum number of transfers".into(),
            };
            async_runtime::spawn(async move {
                let _ = session.sender.send_transfer(message).await;
            });
            return;
        }

        let mut record = TransferRecord::new(
            transfer_id,
            device_id,
            device_name.to_string(),
            TransferDirection::Receive,
            file_name,
            file_size.max(total_bytes),
            total_files.max(1),
        );
        if let Some(group) = group {
            record = record.with_group(group);
        }
        if let Some(tag) = batch_tag {
            record = record.with_batch(tag);
        }
        let record = Arc::new(record);
        *lock(&record.session) = Some(session);
        *lock(&record.offer) = Some(offer);
        record.set_state(TransferState::Offered);
        self.insert(record.clone());
        // A file of a gesture the user already answered follows that answer.
        // Without this a batch whose offers arrive in two waves - one file
        // slower to hash, a reordered frame - raised a second prompt after the
        // first was answered.
        if let Some(group) = group
            && let Some(accepted) = self.answered(group)
        {
            tracing::info!(
                %transfer_id,
                accepted,
                "this file belongs to a gesture that was already answered"
            );
            if accepted {
                self.accept(record);
            } else {
                self.reject(record, "rejected", "the receiver declined the transfer");
            }
            return;
        }
        // A sender that offers is already a trusted peer, so a user who asked
        // for unattended receiving should not have to click accept every time.
        if self.auto_accept(device_id) {
            tracing::info!(file = %record.file_name, "auto-accepting the offered transfer");
            self.emit_offer(&record);
            self.accept(record);
            return;
        }
        self.emit_offer(&record);

        // A sender that gives up never tells us, so an unanswered offer must
        // release its slot on its own.
        let runtime = self.clone();
        let pending = record.clone();
        async_runtime::spawn(async move {
            tokio::time::sleep(OFFER_TIMEOUT).await;
            runtime.expire_offer(&pending);
        });
    }

    /// Fail an offer the user never answered so its slot becomes reusable.
    pub(super) fn expire_offer(self: &Arc<Self>, record: &Arc<TransferRecord>) {
        if record.state() != TransferState::Offered {
            return;
        }
        self.fail_with(
            record,
            TransferFailure {
                code: code_name(ErrorCode::Timeout).into(),
                code_number: ErrorCode::Timeout.as_u16(),
                message: "the offer expired before it was answered".into(),
                retryable: false,
            },
        );
    }

    fn emit_offer(&self, record: &Arc<TransferRecord>) {
        self.emit_transfer(TransferEvent::Offered {
            transfer_id: record.transfer_id.to_string(),
            device_id: record.device_id.to_string(),
            device_name: record.device_name.clone(),
            file_name: record.file_name.clone(),
            file_size: record.bytes_total,
            total_files: record.total_files,
        });
    }

    fn resolve(&self, transfer_id: Uuid, decision: PeerDecision) {
        let Some(record) = self.get(transfer_id) else {
            return;
        };
        if decision == PeerDecision::Duplicate {
            // The decision can arrive after the Accept already woke the send
            // task, which is then waiting for a transfer stream a duplicate
            // never opens. Remember the outcome and stop that wait, or the send
            // sits there until the connection ends.
            record.deduplicated.store(true, Ordering::SeqCst);
            record.control().cancel();
        }
        tracing::info!(%transfer_id, ?decision, "peer decision resolved");
        // Keep the decision on the record. A duplicate is answered at offer
        // time, which can be before the send task gets as far as waiting for
        // the decision; a one-shot alone would lose it and the send would time
        // out with the content already on the other side.
        *lock(&record.decision) = Some(decision);
        if let Some(sender) = lock(&record.pending_accept).take() {
            let _ = sender.send(decision);
        }
    }

    pub(super) async fn run_receiver(self: Arc<Self>, record: Arc<TransferRecord>) {
        self.enter_transfer();
        let outcome = self.receive_inner(&record).await;
        self.leave_transfer();
        match outcome {
            Ok(()) => self.complete(&record),
            Err(TransferError::Canceled) => self.cancelled(&record),
            Err(error) => self.fail(&record, error),
        }
    }

    async fn receive_inner(
        self: &Arc<Self>,
        record: &Arc<TransferRecord>,
    ) -> Result<(), TransferError> {
        let session = lock(&record.session)
            .clone()
            .ok_or_else(|| TransferError::Control("the transfer has no control session".into()))?;
        let offer = lock(&record.offer)
            .clone()
            .ok_or_else(|| TransferError::Control("the transfer has no offer".into()))?;
        let manifest = Arc::new(offer.manifest.clone());
        // Identical content that this process already saved is not sent again:
        // tell the sender, close the transfer as delivered, and never open a
        // sink. The index is memory-only, so a file deleted outside the app
        // between two sends simply transfers as usual.
        if let Ok(hash) = <[u8; 32]>::try_from(manifest.root_hash.as_slice())
            && lock(&self.received_hashes).contains(&hash)
        {
            record.deduplicated.store(true, Ordering::SeqCst);
            tracing::info!(file = %record.file_name, "content already present; telling the sender");
            // The receiver hasn't accepted the offer yet, so the sender is still
            // waiting for its decision on the control session. Answering there
            // resolves it; a transfer stream never opens for content that will
            // not be pulled.
            let answer = tokio::time::timeout(
                DUPLICATE_ANSWER_TIMEOUT,
                session.sender.send_transfer(TransferMessage::Duplicate {
                    transfer_id: record.transfer_id,
                }),
            )
            .await;
            match answer {
                Ok(Ok(_)) => {
                    tracing::info!(file = %record.file_name, "told the sender the content is already here")
                }
                Ok(Err(error)) => {
                    tracing::warn!(%error, file = %record.file_name, "the duplicate answer could not be queued")
                }
                Err(_) => {
                    tracing::warn!(file = %record.file_name, "the duplicate answer did not leave in time")
                }
            }
            return Ok(());
        }
        // The sender mints a new transfer id for every send, and after a restart
        // it cannot reuse the old one, so look the checkpoint up by content
        // first and fall back to the id for the same-process case.
        // The checkpoint may live under another id: after a restart the sender
        // mints a new transfer id, so the plan is found by content. Keep the id
        // that actually owns the directory - the completion cleanup has to
        // remove that one, not the id this attempt happens to use.
        let mut checkpoint_id = record.transfer_id;
        let plan = match self
            .checkpoints
            .resume_plan(record.transfer_id, &manifest)?
        {
            Some(plan) => Some(plan),
            None => self
                .checkpoints
                .resume_plan_for(&offer.file_name, &manifest)?
                .map(|(id, plan)| {
                    checkpoint_id = id;
                    plan
                }),
        };
        // A batch file lands under its root; a single file lands in the current
        // receive directory, which can change between transfers.
        let receive_manager;
        let manager: &dyn FileAccessManager = match &offer.sink_dir {
            Some(dir) => {
                receive_manager = DesktopFileAccessManager::new(dir.clone());
                &receive_manager
            }
            None => {
                receive_manager = DesktopFileAccessManager::new(self.receive_root());
                &receive_manager
            }
        };
        tracing::debug!(
            transfer_id = %record.transfer_id,
            plan = plan.is_some(),
            "receiver: preparing the sink"
        );
        let mut sink = prepare_sink(
            manager,
            record.transfer_id,
            &offer.file_name,
            &manifest,
            plan.as_ref(),
        )?;
        tracing::debug!(transfer_id = %record.transfer_id, "receiver: sink ready");
        let identity = self
            .identity()
            .map_err(|error| TransferError::Control(error.message))?;
        tracing::debug!(
            transfer_id = %record.transfer_id,
            device_id = %record.device_id,
            "receiver resume for device"
        );
        // Hand the plan to the resume object, not just to the sink. Without this
        // the stored bitmap reaches the file but never the checkpoint, so the
        // transfer still starts from zero.
        let resume = match plan {
            Some(plan) => {
                CheckpointResume::from_plan(&self.checkpoints, offer.file_name.clone(), Some(plan))
            }
            None => CheckpointResume::new(&self.checkpoints, offer.file_name.clone()),
        }
        .for_device(record.device_id);
        let progress = |done: u64, total: u64| self.on_progress(record.transfer_id, done, total);
        let control = record.control();
        let options = TransferOptions {
            resume: Some(&resume),
            control: Some(&control),
            keep_checkpoint_on_cancel: false,
            progress: Some(&progress),
        };
        let result = receive_file_resumable(
            &session.connection,
            &identity,
            session.session_id,
            record.transfer_id,
            manifest,
            sink.as_mut(),
            self.config,
            options,
        )
        .await;
        match result {
            Ok(_) => {
                sink.finalize()?;
                // Only now is there nothing left to resume. Removing it before
                // the rename would leave a retry with no plan and a partial
                // file that create_new refuses to reopen.
                let _ = self.checkpoints.remove(record.transfer_id);
                if checkpoint_id != record.transfer_id {
                    let _ = self.checkpoints.remove(checkpoint_id);
                }
                let _ = session
                    .sender
                    .send_transfer(TransferMessage::Complete {
                        transfer_id: record.transfer_id,
                    })
                    .await;
                Ok(())
            }
            Err(error) => {
                let code = code_name(error.code());
                let _ = session
                    .sender
                    .send_transfer(TransferMessage::Error {
                        transfer_id: record.transfer_id,
                        code: code.into(),
                        message: error.to_string(),
                        retryable: error.is_retryable(),
                    })
                    .await;
                Err(error)
            }
        }
    }
}
