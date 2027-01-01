//! CLI serve loop: listener setup, session acceptance and per-connection dispatch.

use super::*;

/// Summary line for a clipboard offer in the headless CLI.
///
/// The preview is deliberately absent: an older sender's preview is raw, and a
/// headless log must not carry clipboard text at all. Dropping it is safer than
/// trying to classify and mask it a second time (which would also double-mask
/// an already masked preview).
fn offer_summary(offer_id: &Uuid, size_bytes: u64, ttl_ms: u64) -> String {
    format!("clipboard-offer id={offer_id} size={size_bytes} ttl_ms={ttl_ms}")
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn serve(
    paths: AppPaths,
    listen: Option<SocketAddr>,
    dev_loopback: bool,
    once: bool,
    interface: Option<String>,
    address: Option<IpAddr>,
    ipv6: bool,
    accept_files: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (listen, binding, selection) = match listen {
        Some(listen) => {
            if listen.ip().is_loopback() && !dev_loopback {
                return Err("loopback listener requires --dev-loopback".into());
            }
            let binding = pin_for(listen.ip(), interface.as_deref())?;
            (listen, binding, None)
        }
        None => {
            let selection = pick_selection(interface.as_deref(), address, dev_loopback, ipv6)
                .map_err(|error| error.to_string())?;
            (
                selection.socket_addr(0),
                Some(selection.binding()),
                Some(selection),
            )
        }
    };
    let interface = match (&selection, &interface) {
        // The mDNS layer (if-addrs/mdns-sd) names interfaces its own way: the
        // friendly name on Windows, the platform name elsewhere.
        (Some(selection), _) => Some(selection.interface.discovery_name().to_string()),
        (None, Some(name)) => Some(name.clone()),
        (None, None) => None,
    };
    paths.ensure()?;
    let app_config = AppConfig::load_or_default(&paths.config_file)?;
    // The mDNS advertisement already used device_name, but the handshake fell
    // back to $HOSTNAME because this global was never set. Same name, same app.
    fluxy_net::set_local_device_name(app_config.device_name.clone());
    let identity = IdentityStore::load_or_create(&paths.identity_file)?;
    let mut trust = TrustStore::load_or_default(&paths.trust_file)?;
    let tls =
        TlsIdentity::load_or_create(&paths.tls_cert_file, &paths.tls_key_file, "fluxy-desktop")?;
    let (endpoint, pinned) = server_endpoint_bound(&tls, listen, binding.as_ref()).await?;
    let actual = endpoint.local_addr()?;
    println!("listen={actual}");
    if let Some(selection) = &selection {
        println!("selection={selection}");
    }
    println!("interface_pinned={pinned}");
    println!("device={}", identity.device_id());
    println!("fingerprint={}", hex::encode(tls.fingerprint));

    let _discovery = if actual.ip().is_loopback() {
        println!("discovery=disabled-loopback");
        None
    } else {
        let discovery_config = DiscoveryConfig {
            interface,
            // Only the bound address: the listener is on one address and one
            // family, so advertising the other addresses on the adapter would
            // send a peer to a socket that has no listener.
            address: Some(actual.ip()),
            allow_loopback: false,
            ..DiscoveryConfig::default()
        };
        match MdnsDiscovery::advertise(
            identity.device_id(),
            &app_config.device_name,
            std::env::consts::OS,
            actual.port(),
            tls.fingerprint,
            discovery_config,
        )
        .await
        {
            Ok(discovery) => {
                println!("discovery=mdns service={SERVICE_TYPE}");
                Some(discovery)
            }
            Err(error) => {
                println!("discovery=unavailable error={error}");
                None
            }
        }
    };
    std::io::stdout().flush()?;

    // The long-running server needs its own driver when it is asked to accept
    // files; a plain serve only prints the offer.
    let driver = if accept_files {
        Some(HeadlessTransfer::from_paths(
            &paths,
            TransferConfig::default(),
        )?)
    } else {
        None
    };

    let mut limiter = PairingLimiter::default();
    loop {
        let connection = accept(&endpoint).await?;
        let accepted = accept_session(
            &connection,
            &identity,
            &tls,
            &mut trust,
            &mut limiter,
            confirm_sas,
        )
        .await;
        // Persist trust as soon as pairing committed. The control stream can
        // still fail (for example when the peer closes it right after
        // pairing); losing the trust entry would make that a silent failure.
        trust.save(&paths.trust_file)?;
        let mut session = match accepted {
            Ok(session) => session,
            Err(error) => {
                eprintln!("connection rejected: {error}");
                if once {
                    return Err(error.into());
                }
                continue;
            }
        };
        let peer = session.peer();
        if peer.resumed {
            println!("resumed device={} name={}", peer.device_id, peer.name);
        } else {
            println!(
                "paired device={} name={} sas={}",
                peer.device_id, peer.name, peer.sas
            );
        }
        println!("control ready");
        std::io::stdout().flush()?;

        // A scripted peer may close without waiting for the QUIC close handshake,
        // and the loop can only accept the next connection once this session
        // ends. An idle session is therefore closed by the server rather than
        // left to the transport timeout, which would block every later peer.
        loop {
            let event = match tokio::time::timeout(IDLE_SESSION_TIMEOUT, session.next_event()).await
            {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(_) => {
                    println!("idle timeout; closing the session");
                    std::io::stdout().flush()?;
                    session.close().await;
                    break;
                }
            };
            match event {
                SessionEvent::Message { text, .. } => {
                    println!("message: {text}");
                    std::io::stdout().flush()?;
                }
                SessionEvent::Ack { message_id, .. } => println!("ack: {message_id}"),
                SessionEvent::ClipboardOffer {
                    offer_id,
                    size_bytes,
                    ttl_ms,
                    ..
                } => {
                    println!("{}", offer_summary(&offer_id, size_bytes, ttl_ms));
                    std::io::stdout().flush()?;
                    // The headless CLI has no secure way to ask the user for
                    // consent, so it never writes an incoming clipboard.
                    let _ = session
                        .sender()
                        .send_clipboard_ack(
                            offer_id,
                            false,
                            false,
                            "cli_no_consent",
                            "headless CLI cannot confirm clipboard writes",
                        )
                        .await;
                }
                SessionEvent::ClipboardText { text, .. } => {
                    println!("clipboard-text bytes={} (not displayed)", text.len());
                    std::io::stdout().flush()?;
                }
                SessionEvent::ClipboardAck {
                    offer_id,
                    accepted,
                    applied,
                    code,
                    ..
                } => println!(
                    "clipboard-ack id={offer_id} accepted={accepted} applied={applied} code={code}"
                ),
                SessionEvent::Reconnected { reason } => {
                    println!("reconnected after: {reason}")
                }
                SessionEvent::Disconnected { reason } => {
                    println!("disconnected: {reason}");
                    break;
                }
                SessionEvent::TransferOffer { .. } => {
                    let Some(offer) = OfferView::from_event(&event) else {
                        continue;
                    };
                    println!(
                        "transfer-offer file={} size={}",
                        offer.file_name, offer.file_size
                    );
                    std::io::stdout().flush()?;
                    let Some(driver) = driver.as_ref() else {
                        continue;
                    };
                    let printer = ProgressPrinter::new("recv");
                    let started = std::time::Instant::now();
                    let connection = session.connection();
                    let sender = session.sender();
                    let session_id = session.session_id();
                    let result = driver
                        .receive(
                            &connection,
                            &sender,
                            session_id,
                            &identity,
                            offer.clone(),
                            Some(&|done: u64, total: u64| printer.report(done, total)),
                        )
                        .await;
                    match result {
                        Ok(outcome) => println!(
                            "FLUXY_XFER role=recv status=ok transfer={} file={} size={} bytes={} elapsed_ms={}",
                            outcome.transfer_id,
                            outcome.file_name,
                            outcome.file_size,
                            outcome.bytes_written,
                            started.elapsed().as_millis(),
                        ),
                        Err(error) => {
                            println!(
                                "FLUXY_XFER role=recv status=error transfer={} error={error}",
                                offer.transfer_id
                            );
                            std::io::stdout().flush()?;
                        }
                    }
                    std::io::stdout().flush()?;
                }
                SessionEvent::TransferProgress {
                    bytes_done,
                    bytes_total,
                    ..
                } => println!("transfer-progress {bytes_done}/{bytes_total}"),
                SessionEvent::TransferComplete { transfer_id } => {
                    println!("transfer-complete id={transfer_id}")
                }
                SessionEvent::TransferDuplicate { transfer_id } => {
                    println!("transfer-duplicate id={transfer_id}")
                }
                SessionEvent::TransferError { code, message, .. } => {
                    println!("transfer-error code={code} message={message}")
                }
                SessionEvent::TransferAccept { .. }
                | SessionEvent::TransferReject { .. }
                | SessionEvent::TransferPause { .. }
                | SessionEvent::TransferCancel { .. }
                | SessionEvent::TransferResume { .. } => {}
            }
        }
        if once {
            break;
        }
        eprintln!("waiting for a reconnect");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::offer_summary;
    use uuid::Uuid;

    #[test]
    fn the_offer_summary_never_carries_the_preview() {
        let line = offer_summary(&Uuid::nil(), 48, 120_000);
        assert_eq!(
            line,
            "clipboard-offer id=00000000-0000-0000-0000-000000000000 size=48 ttl_ms=120000"
        );
        assert!(!line.contains("preview"));
        assert!(!line.contains("sk-"));
    }
}
