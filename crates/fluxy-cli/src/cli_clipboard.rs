//! The `clipboard` CLI command: offer text and wait for consent.

use super::*;

/// A classified clipboard offer plus the payload needed after acceptance.
struct PreparedClipboard {
    offer: ClipboardShareOffer,
    payload: String,
    digest: [u8; 32],
}

/// Classify and mask one CLI clipboard value using the persisted switches.
fn prepare_clipboard_offer(
    config: &AppConfig,
    text: String,
    offer_id: Uuid,
    origin_id: Uuid,
) -> Result<PreparedClipboard, Box<dyn std::error::Error>> {
    let detect = config.clipboard_detect_sensitive;
    let redact = config.clipboard_redact_sensitive;
    // Honor the same persisted detection/redaction switches as the desktop
    // app. With detection off the CLI behaves like the pre-feature sender;
    // with redaction on it sends only the masked payload and no raw preview.
    let report = if detect {
        fluxy_sensitive::classify_with_options(
            &text,
            &config.clipboard_custom_rules,
            false,
            config.clipboard_high_entropy_detection,
        )
    } else {
        fluxy_sensitive::SensitivityReport::default()
    };
    let sensitive = detect && report.is_sensitive();
    let masked = if sensitive {
        fluxy_sensitive::apply_masks(&text, &report)
    } else {
        text.clone()
    };
    let content_redacted = sensitive && redact;
    let preview: String = masked.chars().take(160).collect();
    let raw_full: String = text.chars().take(160).collect();
    let raw_preview = if sensitive && !content_redacted && raw_full != preview {
        raw_full
    } else {
        String::new()
    };
    let payload = if content_redacted { masked } else { text };
    if payload.len() > fluxy_net::MAX_CLIPBOARD_BYTES {
        return Err(format!(
            "clipboard text exceeds {} bytes",
            fluxy_net::MAX_CLIPBOARD_BYTES
        )
        .into());
    }
    let digest = *blake3::hash(payload.as_bytes()).as_bytes();
    let offer = ClipboardShareOffer {
        offer_id,
        size_bytes: payload.len() as u64,
        digest,
        preview,
        ttl_ms: 120_000,
        origin_id,
        hop: 0,
        sensitivity: report.level,
        sensitivity_kinds: report.kinds,
        content_redacted,
        raw_preview,
    };
    Ok(PreparedClipboard {
        offer,
        payload,
        digest,
    })
}

/// Send the offer and wait for consent, sending the payload only after an
/// accepted acknowledgement.
async fn send_and_wait_clipboard(
    mut session: ControlSession,
    prepared: PreparedClipboard,
) -> Result<(), Box<dyn std::error::Error>> {
    let PreparedClipboard {
        offer,
        payload,
        digest,
    } = prepared;
    let offer_id = offer.offer_id;
    session.send_clipboard_offer(offer).await?;
    println!(
        "clipboard-offer id={offer_id} size={} waiting-for-consent",
        payload.len()
    );

    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    let mut sent_text = false;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            session.close().await;
            return Err("timed out waiting for the receiver to confirm".into());
        }
        let event = tokio::time::timeout(remaining, session.next_event())
            .await
            .map_err(|_| "timed out waiting for the receiver to confirm")?
            .ok_or("session closed before the receiver confirmed")?;
        match event {
            SessionEvent::ClipboardAck {
                offer_id: ack_id,
                accepted,
                applied,
                code,
                message,
            } if ack_id == offer_id => {
                if applied {
                    println!("clipboard-applied id={offer_id}");
                    session.close().await;
                    return Ok(());
                }
                if !accepted {
                    println!("clipboard-rejected id={offer_id} code={code} message={message}");
                    session.close().await;
                    return Ok(());
                }
                if !code.is_empty() {
                    session.close().await;
                    return Err(
                        format!("receiver could not apply clipboard: {code} {message}").into(),
                    );
                }
                if !sent_text {
                    session
                        .send_clipboard_text(offer_id, payload.clone(), digest)
                        .await?;
                    sent_text = true;
                    println!("clipboard-text-sent id={offer_id}");
                }
            }
            SessionEvent::ClipboardAck {
                offer_id: ack_id, ..
            } => {
                eprintln!("ignoring clipboard acknowledgement for unknown offer {ack_id}");
            }
            SessionEvent::Disconnected { reason } => {
                return Err(format!("disconnected before clipboard completed: {reason}").into());
            }
            SessionEvent::Reconnected { .. } => {}
            SessionEvent::Message { .. } | SessionEvent::Ack { .. } => {}
            SessionEvent::ClipboardOffer { .. } | SessionEvent::ClipboardText { .. } => {}
            SessionEvent::TransferOffer { .. }
            | SessionEvent::TransferAccept { .. }
            | SessionEvent::TransferReject { .. }
            | SessionEvent::TransferProgress { .. }
            | SessionEvent::TransferComplete { .. }
            | SessionEvent::TransferDuplicate { .. }
            | SessionEvent::TransferError { .. }
            | SessionEvent::TransferPause { .. }
            | SessionEvent::TransferCancel { .. }
            | SessionEvent::TransferResume { .. } => {}
        }
    }
}

pub(super) async fn clipboard(
    paths: AppPaths,
    addr: SocketAddr,
    device: Uuid,
    text: String,
    dev_loopback: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if addr.ip().is_loopback() && !dev_loopback {
        return Err("loopback target requires --dev-loopback".into());
    }
    if text.is_empty() {
        return Err("clipboard text cannot be empty".into());
    }
    if text.len() > fluxy_net::MAX_CLIPBOARD_BYTES {
        return Err(format!(
            "clipboard text exceeds {} bytes",
            fluxy_net::MAX_CLIPBOARD_BYTES
        )
        .into());
    }
    paths.ensure()?;
    let config = AppConfig::load_or_default(&paths.config_file)?;
    let identity = IdentityStore::load_or_create(&paths.identity_file)?;
    let mut trust = TrustStore::load_or_default(&paths.trust_file)?;
    let client_tls =
        TlsIdentity::load_or_create(&paths.tls_cert_file, &paths.tls_key_file, "fluxy-desktop")?;
    let session = connect_trusted(addr, device, &identity, &client_tls, &mut trust).await?;
    let peer = session.peer();
    println!("resumed device={} name={}", peer.device_id, peer.name);

    let prepared = prepare_clipboard_offer(&config, text, Uuid::now_v7(), identity.device_id())?;
    send_and_wait_clipboard(session, prepared).await
}
