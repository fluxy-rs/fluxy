//! The session actor/read loop driving envelopes, commands and heartbeats.

use super::*;

pub(super) enum Command {
    SendText {
        message_id: Uuid,
        text: String,
        reply: oneshot::Sender<Result<Uuid, SessionError>>,
    },
    SendClipboardOffer {
        offer: ClipboardShareOffer,
        reply: oneshot::Sender<Result<Uuid, SessionError>>,
    },
    SendClipboardText {
        offer_id: Uuid,
        text: String,
        digest: [u8; 32],
        reply: oneshot::Sender<Result<Uuid, SessionError>>,
    },
    SendClipboardAck {
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: String,
        message: String,
        reply: oneshot::Sender<Result<Uuid, SessionError>>,
    },
    SendTransfer {
        message: TransferMessage,
        reply: oneshot::Sender<Result<Uuid, SessionError>>,
    },
    Close,
}

pub(super) async fn read_loop(
    mut recv: RecvStream,
    incoming: mpsc::Sender<Envelope>,
    ended: std::sync::Arc<std::sync::Mutex<Option<String>>>,
) {
    loop {
        match read_envelope(&mut recv).await {
            Ok(envelope) => {
                if incoming.send(envelope).await.is_err() {
                    return;
                }
            }
            Err(error) => {
                // A frame that cannot be decoded, or an oversized one, closes
                // the stream exactly like a peer going away. Recording it here
                // is the only difference between a diagnosis and "it dropped".
                if let Ok(mut slot) = ended.lock() {
                    *slot = Some(error.to_string());
                }
                return;
            }
        }
    }
}

/// Encode one transfer control frame. Payloads stay small because chunk data
/// never travels on the control stream.
#[allow(clippy::too_many_arguments)]
pub(super) async fn actor_loop(
    connection: Connection,
    identity: Identity,
    peer: PeerSession,
    mut send: SendStream,
    mut incoming: mpsc::Receiver<Envelope>,
    mut commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<SessionEvent>,
    config: SessionConfig,
    reader: JoinHandle<()>,
    ended: std::sync::Arc<std::sync::Mutex<Option<String>>>,
) {
    let mut sequence = 1u64;
    let mut seen = VecDeque::new();
    let mut seen_set = HashSet::new();
    let mut heartbeat = interval_at(
        tokio::time::Instant::now() + config.heartbeat_interval,
        config.heartbeat_interval,
    );
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let idle = tokio::time::sleep(config.idle_timeout);
    tokio::pin!(idle);

    loop {
        tokio::select! {
            maybe = incoming.recv() => {
                match maybe {
                    Some(envelope) => {
                        if envelope_body_len(&envelope) > config.max_control_frame {
                            disconnect(
                                &connection,
                                &events,
                                "control frame exceeds the negotiated limit",
                            )
                            .await;
                            break;
                        }
                        let now = Instant::now();
                        idle.as_mut().reset((now + config.idle_timeout).into());
                        let mut stop = None;
                        if !handle_envelope(
                            &mut send,
                            &identity,
                            &peer,
                            envelope,
                            &mut seen,
                            &mut seen_set,
                            config.seen_limit,
                            config.max_text_bytes,
                            config.max_clipboard_bytes,
                            &events,
                            &mut stop,
                        ).await {
                            // The reason decides the label: a refused frame
                            // leaves a healthy stream, a failed write does not.
                            match stop {
                                Some(StopReason::AlreadyAnnounced) => {}
                                Some(StopReason::WriteFailed) => {
                                    disconnect(&connection, &events, "control write failed").await;
                                }
                                Some(StopReason::EventsClosed) => {
                                    disconnect(&connection, &events, "session event channel closed")
                                        .await;
                                }
                                _ => {
                                    disconnect(&connection, &events, "control envelope rejected")
                                        .await;
                                }
                            }
                            break;
                        }
                    }
                    None => {
                        // Say why when the reader knows: an oversized frame and
                        // a peer that walked away both close this channel.
                        let reason = ended
                            .lock()
                            .ok()
                            .and_then(|slot| slot.clone())
                            .unwrap_or_else(|| "control stream closed".into());
                        disconnect(&connection, &events, &reason).await;
                        break;
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(Command::SendText { message_id, text, reply }) => {
                        if text.len() > config.max_text_bytes {
                            let _ = reply.send(Err(SessionError::TextTooLarge(config.max_text_bytes)));
                            continue;
                        }
                        let payload = ChatText {
                            text,
                            copy_hint: false,
                            sequence,
                        };
                        sequence = sequence.saturating_add(1);
                        let mut envelope = make_envelope(
                            MessageKind::ChatText,
                            &identity,
                            Some(peer.session_id),
                            encode_payload(&payload),
                        );
                        envelope.message_id = message_id.as_bytes().to_vec();
                        if envelope_body_len(&envelope) > config.max_control_frame {
                            let _ = reply.send(Err(SessionError::TextTooLarge(config.max_text_bytes)));
                            continue;
                        }
                        if let Err(error) = write_envelope(&mut send, &envelope).await {
                            let _ = reply.send(Err(SessionError::Transport(error)));
                            disconnect(&connection, &events, "write failed").await;
                            break;
                        }
                        let _ = reply.send(Ok(message_id));
                    }
                    Some(Command::SendClipboardOffer { offer, reply }) => {
                        if offer.hop > MAX_CLIPBOARD_HOP {
                            let _ = reply.send(Err(SessionError::ClipboardHop(offer.hop)));
                            continue;
                        }
                        let payload = ClipboardOffer {
                            size_bytes: offer.size_bytes,
                            digest: offer.digest.to_vec(),
                            preview: offer.preview,
                            sequence,
                            ttl_ms: offer.ttl_ms,
                            origin_id: offer.origin_id.as_bytes().to_vec(),
                            hop: offer.hop,
                            sensitivity: offer.sensitivity as i32,
                            sensitivity_kinds: offer
                                .sensitivity_kinds
                                .iter()
                                .map(|kind| *kind as i32)
                                .collect(),
                            content_redacted: offer.content_redacted,
                            raw_preview: offer.raw_preview,
                        };
                        sequence = sequence.saturating_add(1);
                        let mut envelope = make_envelope(
                            MessageKind::ClipboardOffer,
                            &identity,
                            Some(peer.session_id),
                            encode_payload(&payload),
                        );
                        envelope.message_id = offer.offer_id.as_bytes().to_vec();
                        if let Err(error) = ensure_control_frame(&envelope, config.max_control_frame) {
                            let _ = reply.send(Err(error));
                            continue;
                        }
                        if let Err(error) = write_envelope(&mut send, &envelope).await {
                            let _ = reply.send(Err(SessionError::Transport(error)));
                            disconnect(&connection, &events, "write failed").await;
                            break;
                        }
                        let _ = reply.send(Ok(offer.offer_id));
                    }
                    Some(Command::SendClipboardText {
                        offer_id,
                        text,
                        digest,
                        reply,
                    }) => {
                        if text.len() > config.max_clipboard_bytes {
                            let _ = reply.send(Err(SessionError::ClipboardTooLarge(
                                config.max_clipboard_bytes,
                            )));
                            continue;
                        }
                        let payload = ClipboardText {
                            offer_id: offer_id.as_bytes().to_vec(),
                            text,
                            digest: digest.to_vec(),
                        };
                        let envelope = make_envelope(
                            MessageKind::ClipboardText,
                            &identity,
                            Some(peer.session_id),
                            encode_payload(&payload),
                        );
                        let message_id =
                            Uuid::from_slice(&envelope.message_id).unwrap_or(Uuid::nil());
                        if envelope_body_len(&envelope) > config.max_control_frame {
                            let _ = reply.send(Err(SessionError::ClipboardTooLarge(
                                config.max_clipboard_bytes,
                            )));
                            continue;
                        }
                        if let Err(error) = write_envelope(&mut send, &envelope).await {
                            let _ = reply.send(Err(SessionError::Transport(error)));
                            disconnect(&connection, &events, "write failed").await;
                            break;
                        }
                        let _ = reply.send(Ok(message_id));
                    }
                    Some(Command::SendClipboardAck {
                        offer_id,
                        accepted,
                        applied,
                        code,
                        message,
                        reply,
                    }) => {
                        let payload = ClipboardAck {
                            offer_id: offer_id.as_bytes().to_vec(),
                            accepted,
                            applied,
                            code,
                            message,
                        };
                        let envelope = make_envelope(
                            MessageKind::ClipboardAck,
                            &identity,
                            Some(peer.session_id),
                            encode_payload(&payload),
                        );
                        let message_id =
                            Uuid::from_slice(&envelope.message_id).unwrap_or(Uuid::nil());
                        if let Err(error) = ensure_control_frame(&envelope, config.max_control_frame) {
                            let _ = reply.send(Err(error));
                            continue;
                        }
                        if let Err(error) = write_envelope(&mut send, &envelope).await {
                            let _ = reply.send(Err(SessionError::Transport(error)));
                            disconnect(&connection, &events, "write failed").await;
                            break;
                        }
                        let _ = reply.send(Ok(message_id));
                    }
                    Some(Command::SendTransfer { message, reply }) => {
                        let (kind, payload) = encode_transfer(&message);
                        let envelope =
                            make_envelope(kind, &identity, Some(peer.session_id), payload);
                        let message_id =
                            Uuid::from_slice(&envelope.message_id).unwrap_or(Uuid::nil());
                        if let Err(error) = ensure_control_frame(&envelope, config.max_control_frame) {
                            let _ = reply.send(Err(error));
                            continue;
                        }
                        if let Err(error) = write_envelope(&mut send, &envelope).await {
                            let _ = reply.send(Err(SessionError::Transport(error)));
                            disconnect(&connection, &events, "write failed").await;
                            break;
                        }
                        let _ = reply.send(Ok(message_id));
                    }
                    Some(Command::Close) | None => {
                        connection.close(0u32.into(), b"closed");
                        break;
                    }
                }
            }
            _ = &mut idle => {
                disconnect(&connection, &events, "heartbeat timeout").await;
                break;
            }
            _ = heartbeat.tick() => {
                let ping = make_envelope(
                    MessageKind::Ping,
                    &identity,
                    Some(peer.session_id),
                    Vec::new(),
                );
                if write_envelope(&mut send, &ping).await.is_err() {
                    disconnect(&connection, &events, "ping failed").await;
                    break;
                }
            }
        }
    }

    reader.abort();
    connection.close(0u32.into(), b"closed");
}

/// Encoded Envelope body size, excluding the 4-byte frame prefix. This is the
/// value peer `max_control_frame` advertises (the protocol calls it the
/// encoded Envelope limit).
fn envelope_body_len(envelope: &fluxy_proto::Envelope) -> usize {
    fluxy_proto::encode_frame(envelope)
        .map(|frame| frame.len().saturating_sub(4))
        .unwrap_or(usize::MAX)
}

fn ensure_control_frame(
    envelope: &fluxy_proto::Envelope,
    limit: usize,
) -> Result<(), SessionError> {
    let len = envelope_body_len(envelope);
    if len > limit {
        Err(SessionError::Protocol(
            fluxy_proto::ProtoError::FrameTooLarge(len, limit),
        ))
    } else {
        Ok(())
    }
}

/// Why a control frame stopped the session.
///
pub(super) async fn disconnect(
    connection: &Connection,
    events: &mpsc::Sender<SessionEvent>,
    reason: &str,
) {
    let _ = events
        .send(SessionEvent::Disconnected {
            reason: reason.to_string(),
        })
        .await;
    connection.close(0u32.into(), b"disconnected");
}
