//! Receiver pull loop, flow control and transfer-stream frame handling.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn pull_file(
    connection: &Connection,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: Arc<Manifest>,
    sink: &mut dyn FileSink,
    config: TransferConfig,
    options: &TransferOptions<'_>,
    checkpoint: &mut TransferCheckpoint,
    state: &mut StateMachine,
) -> Result<u64, TransferError> {
    let resume = options.resume;
    let control = options.control;
    let mut paused = false;
    tracing::debug!(%transfer_id, "receiver: pulling, opening a stream");
    let (mut control_send, control_recv) = connection
        .open_bi()
        .await
        .map_err(|error| TransportError::Stream(error.to_string()))?;
    // Name this transfer before anything else: the sender accepts whichever
    // stream arrives and has to know which file it belongs to before it writes
    // a byte back.
    control_send
        .write_all(transfer_id.as_bytes())
        .await
        .map_err(|error| TransportError::Stream(error.to_string()))?;
    // One task owns the receive half. A frame read is not cancel-safe: the
    // 100 ms tick would drop a half-read 4 MiB chunk and lose its bytes.
    let (frames, mut incoming) = mpsc::channel::<Result<TransferFrame, TransferError>>(2);
    let max_chunk_bytes = config.max_chunk_bytes;
    let _reader = AbortOnDrop(tokio::spawn(async move {
        let mut control_recv = control_recv;
        loop {
            let frame = read_transfer_frame(&mut control_recv, max_chunk_bytes).await;
            let stop = frame.is_err();
            if frames.send(frame).await.is_err() || stop {
                break;
            }
        }
    }));
    // Everything from here on runs inside a block so a failure can still be
    // reported on this stream. The sender waits for a chunk request here; an
    // error written to the control session instead would never be seen, and
    // the sender would sit in transferring forever.
    let outcome: Result<u64, TransferError> = async {
        let mut scheduler =
            PullScheduler::resume_from(&manifest, config.scheduler, checkpoint.received.clone());
        let mut ticker = tokio::time::interval(TRANSFER_TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut received: u64 = 0;
        // Counting the bitmap once and keeping the totals here is what makes
        // the loop linear. Both accessors used to walk every block on every
        // chunk, which is quadratic in the file size and ran on the task that
        // has to acknowledge chunks.
        let mut covered_blocks = checkpoint.blocks_done();
        let mut covered_bytes = checkpoint.received_bytes(&manifest);
        let mut saved_at = Instant::now();

    tracing::debug!(%transfer_id, "receiver: stream open, sending chunk requests");
        send_requests(
            &mut control_send,
            identity,
            session_id,
            transfer_id,
            &mut scheduler,
            Instant::now(),
        )
        .await?;
    tracing::debug!(%transfer_id, "receiver: requests sent, waiting for the manifest");
        // Wait for the manifest while still observing Cancel/Pause. A bare
        // timeout here used to turn an explicit cancel into a Timeout/Failed
        // 30 seconds later, leaving a checkpoint and .part behind.
        let mut deadline = Instant::now() + TRANSFER_IO_TIMEOUT;
        let first = loop {
            if control.is_some_and(TransferControl::is_cancelled) {
                return Err(TransferError::Canceled);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(TransferError::Timeout);
            }
            let tick = (deadline - now).min(TRANSFER_TICK);
            match tokio::time::timeout(tick, incoming.recv()).await {
                Ok(Some(Ok(frame))) => break frame,
                Ok(Some(Err(error))) => return Err(error),
                Ok(None) => {
                    return Err(TransferError::Control(
                        "the transfer stream closed before the manifest".into(),
                    ));
                }
                Err(_) => {
                    // Pausing must not consume the manifest timeout; otherwise
                    // a pause held across the boundary ends in a Failed row.
                    if control.is_some_and(TransferControl::is_paused) {
                        deadline += tick;
                    }
                }
            }
        };
        let TransferFrame::Control(manifest_frame) = first else {
            return Err(TransferError::InvalidManifest(
                "the sender wrote a chunk before the manifest".into(),
            ));
        };
        accept_manifest(&manifest_frame, transfer_id, &manifest)?;
    tracing::debug!(%transfer_id, "receiver: manifest accepted, pulling chunks");

        loop {
            if scheduler.is_complete() {
                break;
            }
            if control.is_some_and(TransferControl::is_cancelled) {
                return Err(TransferError::Canceled);
            }
            tokio::select! {
                frame = incoming.recv() => {
                    let frame = match frame {
                        Some(Ok(frame)) => frame,
                        Some(Err(error)) => return Err(error),
                        None => {
                            return Err(TransferError::Control(
                                "the transfer stream closed before the file was complete".into(),
                            ));
                        }
                    };
                    match frame {
                        TransferFrame::Control(envelope) => {
                            // The receiver told the sender it already has this
                            // content, so the sender is closing as delivered.
                            if envelope.kind == MessageKind::TransferDuplicate as i32 {
                                tracing::info!(%transfer_id, "the sender says the content is already here");
                                return Ok(received);
                            }
                            // The sender reports its own failure here rather than
                            // on the control session, so the row stops instead of
                            // sitting in transferring until it times out.
                            if envelope.kind == MessageKind::TransferError as i32 {
                                let failure: fluxy_proto::TransferError =
                                    decode_payload(&envelope.payload)?;
                                tracing::warn!(%transfer_id, code = %failure.code, "the sender gave up");
                                return Err(TransferError::from_remote(failure));
                            }
                            return Err(TransferError::Unexpected(envelope.kind));
                        }
                        TransferFrame::Chunk { header, payload } => {
                            let index = header.chunk_index;
                            if header.transfer_id != transfer_id {
                                return Err(TransferError::InvalidManifest(
                                    "chunk has a different transfer id".into(),
                                ));
                            }
                            let Some(length) = manifest.block_len(index as usize) else {
                                return Err(TransferError::InvalidManifest(
                                    "chunk index is outside the manifest".into(),
                                ));
                            };
                            // A tampered or mismatched chunk is rejected and
                            // re-requested; the transfer fails only when the
                            // retry budget for that block is exhausted.
                            let hash_ok = blake3::hash(&payload).as_bytes() == &header.payload_hash;
                            if !hash_ok || header.verify(&manifest, &payload).is_err() {
                                scheduler.on_chunk_rejected(index, Instant::now());
                                if scheduler.has_failed() {
                                    return Err(TransferError::MissingChunks(scheduler.failed_chunks()));
                                }
                                refill_unless_paused(
                                    control,
                                    &mut control_send,
                                    identity,
                                    session_id,
                                    transfer_id,
                                    &mut scheduler,
                                )
                                .await?;
                                continue;
                            }
                            // A request that timed out can be served twice. The
                            // bytes are the same, but the byte count must not grow.
                            let fresh = !scheduler.bitmap().is_set(index as usize);
                            let offset = index as u64 * manifest.block_size as u64;
                            sink.write_at(offset, &payload)?;
                            scheduler.on_chunk_received(index, Instant::now());
                            checkpoint.mark_received(index);
                            if fresh {
                                received += length as u64;
                                covered_blocks += 1;
                                covered_bytes += length as u64;
                                if let Some(progress) = options.progress {
                                    progress(covered_bytes, manifest.file_size);
                                }
                                if let Some(resume) = resume
                                    && resume.interval > 0
                                    && (covered_blocks.is_multiple_of(resume.interval)
                                        || saved_at.elapsed() >= CHECKPOINT_SAVE_INTERVAL)
                                {
                                    // The checkpoint claims these blocks are
                                    // here, so their bytes have to be durable
                                    // first. Without this a power cut left a
                                    // checkpoint covering data the filesystem
                                    // never wrote; the resume skipped them,
                                    // failed the root hash and deleted the
                                    // partial file it had just spent an hour
                                    // filling.
                                    sink.sync()?;
                                    resume.store.save_progress(checkpoint)?;
                                    saved_at = Instant::now();
                                }
                            }
                            send_ack(
                                &mut control_send,
                                identity,
                                session_id,
                                transfer_id,
                                index,
                                true,
                                "ok",
                            )
                            .await?;
                            // Refill the window as soon as a chunk lands. Waiting
                            // for the next 100 ms tick would cap throughput at one
                            // window per tick, far below the loopback target on NVMe.
                            refill_unless_paused(
                                control,
                                &mut control_send,
                                identity,
                                session_id,
                                transfer_id,
                                &mut scheduler,
                            )
                            .await?;
                        }
                    }
                }
                _ = ticker.tick() => {
                    if let Some(control) = control {
                        if control.is_cancelled() {
                            return Err(TransferError::Canceled);
                        }
                        if control.is_paused() {
                            scheduler.pause();
                            if !paused {
                                paused = true;
                                state.pause()?;
                                checkpoint.set_state(state.state());
                                // Same ordering as the periodic save: only a
                                // successful sync may be followed by a
                                // checkpoint that claims the bytes arrived.
                                if let Some(resume) = resume {
                                    if let Err(error) = sink.sync() {
                                        // The checkpoint must not claim bytes the
                                        // file system has not accepted yet.
                                        tracing::warn!(
                                            %error,
                                            "the pause checkpoint was not saved: the file could not be synced"
                                        );
                                    } else if let Err(error) = resume.store.save_progress(checkpoint) {
                                        tracing::error!(
                                            %error,
                                            "the checkpoint could not be saved; a crash would restart this transfer from zero"
                                        );
                                    }
                                }
                            }
                            continue;
                        }
                        if paused {
                            paused = false;
                            state.resume()?;
                            checkpoint.set_state(state.state());
                            if let Some(resume) = resume {
                                // In-flight requests can still land while paused
                                // and update the bitmap after the pause sync. Make
                                // those bytes durable before the resumed
                                // checkpoint claims them.
                                match sink.sync() {
                                    Err(error) => tracing::warn!(
                                        %error,
                                        "the resumed checkpoint was not saved: the file could not be synced"
                                    ),
                                    Ok(()) => {
                                        if let Err(error) = resume.store.save_progress(checkpoint) {
                                            tracing::error!(
                                                %error,
                                                "the checkpoint could not be saved; a crash would restart this transfer from zero"
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    send_requests(
                        &mut control_send,
                        identity,
                        session_id,
                        transfer_id,
                        &mut scheduler,
                        Instant::now(),
                    )
                    .await?;
                    if scheduler.has_failed() {
                        return Err(TransferError::MissingChunks(scheduler.failed_chunks()));
                    }
                }
            }
        }

        sink.sync()?;
        Ok(received)
    }
    .await;
    if let Err(error) = &outcome
        && !matches!(error, TransferError::Remote { .. })
    {
        tracing::debug!(
            %transfer_id,
            code = error.code().as_str(),
            "receiver: reporting the failure on the transfer stream"
        );
        let payload = encode_payload(&fluxy_proto::TransferError {
            transfer_id: transfer_id.as_bytes().to_vec(),
            code: error.code().as_str().to_string(),
            message: error.to_string(),
            retryable: error.is_retryable(),
        });
        let envelope = make_envelope(
            MessageKind::TransferError,
            identity,
            Some(session_id),
            payload,
        );
        let _ = write_envelope(&mut control_send, &envelope).await;
    }
    let _ = control_send.shutdown().await;
    outcome
}

/// Ask the scheduler for newly available work and send those requests.
///
/// A paused transfer must not issue new work: the tick path skips its refill
/// while paused, so the completion path has to as well, or a pause could run
/// the transfer to completion and then finalize from the wrong state.
pub(super) async fn refill_unless_paused(
    control: Option<&TransferControl>,
    control_send: &mut SendStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    scheduler: &mut PullScheduler,
) -> Result<(), TransferError> {
    if control.is_some_and(TransferControl::is_paused) {
        return Ok(());
    }
    send_requests(
        control_send,
        identity,
        session_id,
        transfer_id,
        scheduler,
        Instant::now(),
    )
    .await
}

/// One frame on a transfer stream.
pub(super) enum TransferFrame {
    Control(Envelope),
    Chunk {
        header: ChunkHeader,
        payload: Vec<u8>,
    },
}

/// Aborts a task when dropped, including on the error paths of its owner.
pub(super) struct AbortOnDrop(pub(super) tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Read one frame from a transfer stream.
///
/// Control frames keep their 4-byte big-endian length prefix; a chunk starts
/// with `FCH1`, whose value is far above `MAX_CONTROL_FRAME`, so the first four
/// bytes say which of the two follows without a second framing layer.
pub(super) async fn read_transfer_frame(
    recv: &mut RecvStream,
    max_chunk_bytes: usize,
) -> Result<TransferFrame, TransferError> {
    let mut prefix = [0_u8; 4];
    recv.read_exact(&mut prefix)
        .await
        .map_err(|error| TransportError::Stream(error.to_string()))?;
    if prefix == CHUNK_MAGIC {
        let mut header = [0_u8; CHUNK_HEADER_LEN];
        header[..4].copy_from_slice(&prefix);
        recv.read_exact(&mut header[4..])
            .await
            .map_err(|error| TransportError::Stream(error.to_string()))?;
        let header = ChunkHeader::decode_fixed(&header)?;
        let length = header.payload_len as usize;
        if length > max_chunk_bytes {
            return Err(TransferError::Chunk(ChunkError::TooLarge(length)));
        }
        let mut payload = vec![0_u8; length];
        recv.read_exact(&mut payload)
            .await
            .map_err(|error| TransportError::Stream(error.to_string()))?;
        return Ok(TransferFrame::Chunk { header, payload });
    }
    let length = u32::from_be_bytes(prefix) as usize;
    if length > MAX_CONTROL_FRAME {
        return Err(TransferError::Protocol(ProtoError::FrameTooLarge(
            length,
            MAX_CONTROL_FRAME,
        )));
    }
    let mut frame = vec![0_u8; 4 + length];
    frame[..4].copy_from_slice(&prefix);
    recv.read_exact(&mut frame[4..])
        .await
        .map_err(|error| TransportError::Stream(error.to_string()))?;
    Ok(TransferFrame::Control(decode_frame(&frame)?))
}

pub(super) async fn send_manifest(
    control: &mut SendStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    manifest: &Manifest,
) -> Result<(), TransferError> {
    let payload = encode_payload(&manifest_to_proto(transfer_id, manifest));
    let envelope = make_envelope(
        MessageKind::TransferManifest,
        identity,
        Some(session_id),
        payload,
    );
    write_envelope(control, &envelope).await?;
    Ok(())
}

pub(super) fn accept_manifest(
    envelope: &Envelope,
    transfer_id: Uuid,
    expected: &Manifest,
) -> Result<(), TransferError> {
    if envelope.kind != MessageKind::TransferManifest as i32 {
        return Err(TransferError::Unexpected(envelope.kind));
    }
    let message: TransferManifest = decode_payload(&envelope.payload)?;
    let (wire_id, wire) = manifest_from_proto(&message)?;
    if wire_id != transfer_id {
        return Err(TransferError::InvalidManifest(
            "manifest has a different transfer id".into(),
        ));
    }
    if wire.block_size != expected.block_size
        || wire.file_size != expected.file_size
        || wire.block_hashes != expected.block_hashes
        || wire.root_hash != expected.root_hash
        || wire.manifest_digest != expected.manifest_digest
    {
        return Err(TransferError::InvalidManifest(
            "manifest does not match the requested transfer".into(),
        ));
    }
    Ok(())
}

pub(super) async fn send_requests(
    control: &mut SendStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    scheduler: &mut PullScheduler,
    now: Instant,
) -> Result<(), TransferError> {
    for index in scheduler.next_requests(now) {
        let payload = encode_payload(&ChunkRequest {
            transfer_id: transfer_id.as_bytes().to_vec(),
            chunk_index: index,
        });
        let envelope = make_envelope(
            MessageKind::ChunkRequest,
            identity,
            Some(session_id),
            payload,
        );
        write_envelope(control, &envelope).await?;
    }
    Ok(())
}

pub(super) async fn send_ack(
    control: &mut SendStream,
    identity: &Identity,
    session_id: Uuid,
    transfer_id: Uuid,
    index: u32,
    stored: bool,
    code: &str,
) -> Result<(), TransferError> {
    let payload = encode_payload(&ChunkAck {
        transfer_id: transfer_id.as_bytes().to_vec(),
        chunk_index: index,
        stored,
        code: code.to_string(),
    });
    let envelope = make_envelope(MessageKind::ChunkAck, identity, Some(session_id), payload);
    write_envelope(control, &envelope).await?;
    Ok(())
}
