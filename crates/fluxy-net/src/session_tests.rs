use super::*;
use std::net::{IpAddr, Ipv4Addr};

use fluxy_core::{Identity, TrustStore};

use crate::handshake::{HandshakeError, client_pair};
use crate::transport::{accept, client_endpoint, connect, server_endpoint};

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn test_config() -> SessionConfig {
    SessionConfig {
        heartbeat_interval: Duration::from_millis(50),
        idle_timeout: Duration::from_millis(500),
        max_control_frame: fluxy_proto::MAX_CONTROL_FRAME,
        max_text_bytes: 32 * 1024,
        max_clipboard_bytes: MAX_CLIPBOARD_BYTES,
        seen_limit: 32,
    }
}

#[test]
fn outbound_bind_matches_the_remote_family() {
    assert_eq!(
        client_bind_address("192.168.1.20:49784".parse().unwrap()).to_string(),
        "0.0.0.0:0"
    );
    assert_eq!(
        client_bind_address("[2001:db8::20]:49784".parse().unwrap()).to_string(),
        "[::]:0"
    );
}

#[test]
fn backoff_matches_design_sequence() {
    let mut backoff = Backoff::deterministic();
    let delays: Vec<u64> = (0..7).map(|_| backoff.next_delay().as_secs()).collect();
    assert_eq!(delays, vec![1, 2, 4, 8, 15, 30, 30]);
    backoff.reset();
    assert_eq!(backoff.next_delay().as_secs(), 1);

    let mut jittered = Backoff::new();
    for (low, high) in [
        (800, 1200),
        (1600, 2400),
        (3200, 4800),
        (6400, 9600),
        (12_000, 18_000),
        (24_000, 30_000),
    ] {
        let millis = jittered.next_delay().as_millis() as u64;
        assert!(
            (low..=high).contains(&millis),
            "{millis} outside {low}..={high}"
        );
    }
}

#[tokio::test]
async fn chat_is_acked() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut trust = TrustStore::default();
        let peer = crate::handshake::server_pair(
            &connection,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut PairingLimiter::default(),
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &connection,
            &server_identity,
            &peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let event = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        control.close().await;
        event
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut trust = TrustStore::default();
    let peer = client_pair(
        &connection,
        &client_identity,
        &client_tls,
        &mut trust,
        |_| true,
    )
    .await
    .unwrap();
    let mut control =
        ControlSession::open_with_config(&connection, &client_identity, &peer, test_config(), None)
            .await
            .unwrap();
    let message_id = control.send_text("hello over control").await.unwrap();
    let ack = timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap();
    match ack {
        SessionEvent::Ack {
            message_id: ack_id,
            delivered,
        } => {
            assert_eq!(ack_id, message_id);
            assert!(delivered);
        }
        other => panic!("expected ACK, got {other:?}"),
    }

    match server_task.await.unwrap() {
        SessionEvent::Message { text, sequence, .. } => {
            assert_eq!(text, "hello over control");
            assert_eq!(sequence, 1);
        }
        other => panic!("expected message, got {other:?}"),
    }
    control.close().await;
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
}

#[tokio::test]
async fn a_transfer_duplicate_reaches_the_event_stream() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut trust = TrustStore::default();
        let peer = crate::handshake::server_pair(
            &connection,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut PairingLimiter::default(),
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &connection,
            &server_identity,
            &peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let event = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        control.close().await;
        event
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut trust = TrustStore::default();
    let peer = client_pair(
        &connection,
        &client_identity,
        &client_tls,
        &mut trust,
        |_| true,
    )
    .await
    .unwrap();
    let control =
        ControlSession::open_with_config(&connection, &client_identity, &peer, test_config(), None)
            .await
            .unwrap();
    let transfer_id = Uuid::now_v7();
    control
        .sender()
        .send_transfer(TransferMessage::Duplicate { transfer_id })
        .await
        .unwrap();

    match server_task.await.unwrap() {
        SessionEvent::TransferDuplicate { transfer_id: seen } => {
            assert_eq!(seen, transfer_id);
        }
        other => panic!("expected a duplicate event, got {other:?}"),
    }
    control.close().await;
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
}

#[tokio::test]
async fn clipboard_offer_text_and_ack_round_trip() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let text = "clipboard text over mTLS";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    let offer_id = Uuid::now_v7();

    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut trust = TrustStore::default();
        let peer = crate::handshake::server_pair(
            &connection,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut PairingLimiter::default(),
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &connection,
            &server_identity,
            &peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let offer = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        match offer {
            SessionEvent::ClipboardOffer {
                offer_id: id,
                size_bytes,
                digest: received_digest,
                preview,
                ttl_ms,
                origin_id: received_origin,
                hop,
                sensitivity,
                sensitivity_kinds,
                content_redacted,
                raw_preview,
                ..
            } => {
                assert_eq!(id, offer_id);
                assert_eq!(size_bytes, text.len() as u64);
                assert_eq!(received_digest, digest);
                assert_eq!(preview, text);
                assert!(ttl_ms > 0);
                assert!(received_origin.is_some());
                assert_eq!(hop, 0);
                assert_eq!(sensitivity, fluxy_sensitive::SensitivityLevel::Secret);
                assert_eq!(
                    sensitivity_kinds,
                    vec![fluxy_sensitive::SensitivityKind::ApiKey]
                );
                assert!(!content_redacted);
                assert_eq!(raw_preview, text);
            }
            other => panic!("expected clipboard offer, got {other:?}"),
        }
        control
            .send_clipboard_ack(offer_id, true, false, "", "")
            .await
            .unwrap();
        let body = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        match body {
            SessionEvent::ClipboardText {
                offer_id: id,
                text: received,
                digest: received_digest,
            } => {
                assert_eq!(id, offer_id);
                assert_eq!(received, text);
                assert_eq!(received_digest, digest);
            }
            other => panic!("expected clipboard text, got {other:?}"),
        }
        control
            .send_clipboard_ack(offer_id, true, true, "", "")
            .await
            .unwrap();
        control.close().await;
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut trust = TrustStore::default();
    let peer = client_pair(
        &connection,
        &client_identity,
        &client_tls,
        &mut trust,
        |_| true,
    )
    .await
    .unwrap();
    let mut control =
        ControlSession::open_with_config(&connection, &client_identity, &peer, test_config(), None)
            .await
            .unwrap();

    let origin_id = client_identity.device_id();
    control
        .send_clipboard_offer(ClipboardShareOffer {
            offer_id,
            size_bytes: text.len() as u64,
            digest,
            preview: text.to_owned(),
            ttl_ms: 120_000,
            origin_id,
            hop: 0,
            sensitivity: fluxy_sensitive::SensitivityLevel::Secret,
            sensitivity_kinds: vec![fluxy_sensitive::SensitivityKind::ApiKey],
            content_redacted: false,
            raw_preview: text.to_owned(),
        })
        .await
        .unwrap();
    match timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap()
    {
        SessionEvent::ClipboardAck {
            offer_id: id,
            accepted,
            applied,
            ..
        } => {
            assert_eq!(id, offer_id);
            assert!(accepted);
            assert!(!applied);
        }
        other => panic!("expected clipboard accept ack, got {other:?}"),
    }

    control
        .send_clipboard_text(offer_id, text, digest)
        .await
        .unwrap();
    match timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap()
    {
        SessionEvent::ClipboardAck {
            offer_id: id,
            accepted,
            applied,
            ..
        } => {
            assert_eq!(id, offer_id);
            assert!(accepted);
            assert!(applied);
        }
        other => panic!("expected clipboard applied ack, got {other:?}"),
    }

    control.close().await;
    server_task.await.unwrap();
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
}

#[tokio::test]
async fn duplicate_send_id_is_acked_but_delivered_once() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut trust = TrustStore::default();
        let peer = crate::handshake::server_pair(
            &connection,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut PairingLimiter::default(),
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &connection,
            &server_identity,
            &peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let event = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        // Stay open long enough for both ACKs to be written.
        timeout(Duration::from_secs(2), control.next_event())
            .await
            .ok();
        control.close().await;
        event
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut trust = TrustStore::default();
    let peer = client_pair(
        &connection,
        &client_identity,
        &client_tls,
        &mut trust,
        |_| true,
    )
    .await
    .unwrap();
    let mut control =
        ControlSession::open_with_config(&connection, &client_identity, &peer, test_config(), None)
            .await
            .unwrap();
    let message_id = Uuid::now_v7();
    let first = control
        .send_text_with_id(message_id, "retry me")
        .await
        .unwrap();
    assert_eq!(first, message_id);
    let first_ack = timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        first_ack,
        SessionEvent::Ack {
            message_id: ack_id,
            delivered: true,
        } if ack_id == message_id
    ));
    let second = control
        .send_text_with_id(message_id, "retry me")
        .await
        .unwrap();
    assert_eq!(second, message_id);
    let second_ack = timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        second_ack,
        SessionEvent::Ack {
            message_id: ack_id,
            delivered: true,
        } if ack_id == message_id
    ));

    match server_task.await.unwrap() {
        SessionEvent::Message {
            message_id: id,
            text,
            ..
        } => {
            assert_eq!(id, message_id);
            assert_eq!(text, "retry me");
        }
        other => panic!("expected one message, got {other:?}"),
    }
    control.close().await;
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
}

#[tokio::test]
async fn resume_rejects_changed_client_certificate() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        let mut trust = TrustStore::default();
        let mut limiter = PairingLimiter::default();
        let first = accept(&server).await.unwrap();
        let _ = crate::handshake::server_pair(
            &first,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();
        let second = accept(&server).await.unwrap();
        let result = crate::handshake::server_pair(
            &second,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await;
        first.close(0u32.into(), b"done");
        result
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let mut trust = TrustStore::default();
    let first_endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let first = connect(&first_endpoint, addr).await.unwrap();
    let _ = client_pair(&first, &client_identity, &client_tls, &mut trust, |_| true)
        .await
        .unwrap();
    first.close(0u32.into(), b"reconnect");
    first_endpoint.wait_idle().await;

    let changed_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let second_endpoint = client_endpoint(loopback(), &changed_tls, server_fingerprint)
        .await
        .unwrap();
    let second = connect(&second_endpoint, addr).await.unwrap();
    let result =
        crate::handshake::client_resume(&second, &client_identity, &changed_tls, &mut trust).await;
    assert!(result.is_err());

    let server_result = server_task.await.unwrap();
    assert!(matches!(server_result, Err(HandshakeError::Untrusted(_))));
    second.close(0u32.into(), b"done");
    second_endpoint.wait_idle().await;
}

#[tokio::test]
async fn persistent_session_reconnects_after_drop() {
    let server_identity = Identity::generate();
    let server_id = server_identity.device_id();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        let mut trust = TrustStore::default();
        let mut limiter = PairingLimiter::default();

        let first = accept(&server).await.unwrap();
        let _first_peer = crate::handshake::server_pair(
            &first,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();

        let second = accept(&server).await.unwrap();
        let second_peer = crate::handshake::server_pair(
            &second,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &second,
            &server_identity,
            &second_peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let before = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        control.close().await;
        second.close(0u32.into(), b"drop");

        let third = accept(&server).await.unwrap();
        let third_peer = crate::handshake::server_pair(
            &third,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &third,
            &server_identity,
            &third_peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        let after = timeout(Duration::from_secs(5), control.next_event())
            .await
            .unwrap()
            .unwrap();
        control.close().await;
        first.close(0u32.into(), b"done");
        (before, after, second_peer.resumed, third_peer.resumed)
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let mut trust = TrustStore::default();
    let first_endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let first = connect(&first_endpoint, addr).await.unwrap();
    let _peer = client_pair(&first, &client_identity, &client_tls, &mut trust, |_| true)
        .await
        .unwrap();
    first.close(0u32.into(), b"reconnect");
    first_endpoint.wait_idle().await;

    let mut persistent =
        PersistentSession::connect(addr, server_id, client_identity, client_tls, trust)
            .await
            .unwrap();
    persistent.send_text("before drop").await.unwrap();

    let mut reconnected = false;
    for _ in 0..6 {
        match timeout(Duration::from_secs(6), persistent.next_event())
            .await
            .unwrap()
            .unwrap()
        {
            SessionEvent::Reconnected { .. } => {
                reconnected = true;
                break;
            }
            SessionEvent::Ack { .. } => continue,
            other => panic!("unexpected event before reconnect: {other:?}"),
        }
    }
    assert!(reconnected);
    persistent.send_text("after reconnect").await.unwrap();
    let ack = timeout(Duration::from_secs(3), persistent.next_event())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        ack,
        SessionEvent::Ack {
            delivered: true,
            ..
        }
    ));

    let (before, after, second_resumed, third_resumed) = server_task.await.unwrap();
    assert!(second_resumed);
    assert!(third_resumed);
    match before {
        SessionEvent::Message { text, .. } => assert_eq!(text, "before drop"),
        other => panic!("expected first message, got {other:?}"),
    }
    match after {
        SessionEvent::Message { text, .. } => assert_eq!(text, "after reconnect"),
        other => panic!("expected second message, got {other:?}"),
    }
}

#[tokio::test]
async fn heartbeat_prevents_idle_disconnect() {
    let server_identity = Identity::generate();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let connection = accept(&server).await.unwrap();
        let mut trust = TrustStore::default();
        let peer = crate::handshake::server_pair(
            &connection,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut PairingLimiter::default(),
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &connection,
            &server_identity,
            &peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        timeout(Duration::from_secs(3), control.next_event())
            .await
            .unwrap()
            .unwrap()
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let connection = connect(&endpoint, addr).await.unwrap();
    let mut trust = TrustStore::default();
    let peer = client_pair(
        &connection,
        &client_identity,
        &client_tls,
        &mut trust,
        |_| true,
    )
    .await
    .unwrap();
    let mut control =
        ControlSession::open_with_config(&connection, &client_identity, &peer, test_config(), None)
            .await
            .unwrap();

    tokio::time::sleep(Duration::from_millis(700)).await;
    control.send_text("still alive").await.unwrap();
    let ack = timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        ack,
        SessionEvent::Ack {
            delivered: true,
            ..
        }
    ));

    match server_task.await.unwrap() {
        SessionEvent::Message { text, .. } => assert_eq!(text, "still alive"),
        other => panic!("expected message, got {other:?}"),
    }
    control.close().await;
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
}

#[tokio::test]
async fn trusted_resume_skips_sas_and_opens_control() {
    let server_identity = Identity::generate();
    let server_id = server_identity.device_id();
    let server_tls = crate::tls::TlsIdentity::generate("server").unwrap();
    let server_fingerprint = server_tls.fingerprint;
    let server = server_endpoint(&server_tls, loopback()).await.unwrap();
    let addr = server.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        let mut trust = TrustStore::default();
        let mut limiter = PairingLimiter::default();

        let first = accept(&server).await.unwrap();
        let first_peer = crate::handshake::server_pair(
            &first,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();

        let second = accept(&server).await.unwrap();
        let second_peer = crate::handshake::server_pair(
            &second,
            &server_identity,
            &server_tls,
            &mut trust,
            &mut limiter,
            |_| true,
        )
        .await
        .unwrap();
        let mut control = ControlSession::accept_with_config(
            &second,
            &server_identity,
            &second_peer,
            test_config(),
            None,
        )
        .await
        .unwrap();
        first.close(0u32.into(), b"reconnect");
        let event = timeout(Duration::from_secs(2), control.next_event())
            .await
            .unwrap()
            .unwrap();
        control.close().await;
        (first_peer.resumed, second_peer.resumed, event)
    });

    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let mut trust = TrustStore::default();

    let first_endpoint = client_endpoint(loopback(), &client_tls, server_fingerprint)
        .await
        .unwrap();
    let first = connect(&first_endpoint, addr).await.unwrap();
    let first_peer = client_pair(&first, &client_identity, &client_tls, &mut trust, |_| true)
        .await
        .unwrap();
    assert!(!first_peer.resumed);
    first.close(0u32.into(), b"reconnect");
    first_endpoint.wait_idle().await;

    let mut control = connect_trusted(addr, server_id, &client_identity, &client_tls, &mut trust)
        .await
        .unwrap();
    assert!(control.peer().resumed);
    control.send_text("after resume").await.unwrap();
    let ack = timeout(Duration::from_secs(2), control.next_event())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        ack,
        SessionEvent::Ack {
            delivered: true,
            ..
        }
    ));

    let (first_resumed, second_resumed, event) = server_task.await.unwrap();
    assert!(!first_resumed);
    assert!(second_resumed);
    match event {
        SessionEvent::Message { text, .. } => assert_eq!(text, "after resume"),
        other => panic!("expected message, got {other:?}"),
    }

    control.close().await;
}

#[tokio::test]
async fn untrusted_server_is_rejected_before_connecting() {
    let client_identity = Identity::generate();
    let client_tls = crate::tls::TlsIdentity::generate("client").unwrap();
    let mut trust = TrustStore::default();
    let error = match connect_trusted(
        SocketAddr::from(([127, 0, 0, 1], 9)),
        Uuid::now_v7(),
        &client_identity,
        &client_tls,
        &mut trust,
    )
    .await
    {
        Ok(_) => panic!("untrusted server unexpectedly connected"),
        Err(error) => error,
    };
    assert!(matches!(error, SessionError::Untrusted(_)));
    assert!(trust.is_empty());
}

#[test]
fn session_config_clamps_to_negotiated_control_frame_and_clipboard_limits() {
    let peer = PeerSession {
        device_id: Uuid::now_v7(),
        name: "peer".into(),
        platform: "test".into(),
        manufacturer: String::new(),
        model: String::new(),
        os_version: String::new(),
        public_key: [1; 32],
        cert_fingerprint: [2; 32],
        sas: "123456".into(),
        session_id: Uuid::now_v7(),
        capabilities: fluxy_proto::Capabilities {
            max_control_frame: 8192,
            clipboard_max_bytes: 1024,
            ..Default::default()
        },
        resumed: false,
    };
    let config = SessionConfig::from_peer(&peer);
    assert_eq!(config.max_control_frame, 8192);
    assert_eq!(
        config.max_text_bytes,
        SessionConfig::default().max_text_bytes
    );
    assert_eq!(config.max_clipboard_bytes, 1024);
    let defaults = SessionConfig::default();
    let unspecified = SessionConfig::from_peer(&PeerSession {
        capabilities: fluxy_proto::Capabilities::default(),
        ..peer
    });
    assert_eq!(unspecified.max_text_bytes, defaults.max_text_bytes);
    assert_eq!(
        unspecified.max_clipboard_bytes,
        defaults.max_clipboard_bytes
    );
}
