//! Handshake hello/transcript/capability wire helpers.

use super::*;

pub(super) async fn send_pair_rejection(
    send: &mut SendStream,
    identity: &Identity,
    session_id: Uuid,
    sas: &str,
    message: &str,
) {
    let reply = PairReply {
        accepted: false,
        sas: sas.to_string(),
        message: message.to_string(),
    };
    let envelope = make_envelope(
        MessageKind::PairReply,
        identity,
        Some(session_id),
        encode_payload(&reply),
    );
    let _ = write_envelope(send, &envelope).await;
}

pub(super) fn make_hello(
    identity: &Identity,
    tls: &TlsIdentity,
    nonce: [u8; 32],
    resuming: bool,
) -> Hello {
    let info = fluxy_sysinfo::cached();
    let mut hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        device_id: identity.device_id().as_bytes().to_vec(),
        name: device_name(),
        os: std::env::consts::OS.to_string(),
        cert_fingerprint: tls.fingerprint.to_vec(),
        nonce: nonce.to_vec(),
        public_key: identity.public_key().to_vec(),
        transcript_signature: Vec::new(),
        resuming,
        manufacturer: info.manufacturer.clone(),
        model: info.model.clone(),
        os_version: info.display_os(),
    };
    hello.transcript_signature = identity.sign(&hello_transcript(&hello)).to_bytes().to_vec();
    hello
}

pub(super) fn make_hello_ack(
    identity: &Identity,
    tls: &TlsIdentity,
    nonce: [u8; 32],
    resuming: bool,
) -> HelloAck {
    let info = fluxy_sysinfo::cached();
    let mut ack = HelloAck {
        protocol_version: PROTOCOL_VERSION,
        device_id: identity.device_id().as_bytes().to_vec(),
        name: device_name(),
        os: std::env::consts::OS.to_string(),
        cert_fingerprint: tls.fingerprint.to_vec(),
        nonce: nonce.to_vec(),
        transcript_signature: Vec::new(),
        public_key: identity.public_key().to_vec(),
        resuming,
        manufacturer: info.manufacturer.clone(),
        model: info.model.clone(),
        os_version: info.display_os(),
    };
    ack.transcript_signature = identity
        .sign(&hello_ack_transcript(&ack))
        .to_bytes()
        .to_vec();
    ack
}

pub(super) fn verify_hello(hello: &Hello, peer_cert: &[u8; 32]) -> Result<(), HandshakeError> {
    if hello.protocol_version != PROTOCOL_VERSION {
        return Err(HandshakeError::Identity("protocol version mismatch".into()));
    }
    if hello.cert_fingerprint.as_slice() != peer_cert {
        return Err(HandshakeError::Identity(
            "Hello cert fingerprint mismatch".into(),
        ));
    }
    let public = fixed::<32>(&hello.public_key, "Hello public key")?;
    Identity::verify_bytes(
        &public,
        &hello_transcript(hello),
        &hello.transcript_signature,
    )
    .map_err(|e| HandshakeError::Identity(e.to_string()))
}

pub(super) fn verify_hello_ack(ack: &HelloAck, peer_cert: &[u8; 32]) -> Result<(), HandshakeError> {
    if ack.protocol_version != PROTOCOL_VERSION {
        return Err(HandshakeError::Identity("protocol version mismatch".into()));
    }
    if ack.cert_fingerprint.as_slice() != peer_cert {
        return Err(HandshakeError::Identity(
            "HelloAck cert fingerprint mismatch".into(),
        ));
    }
    let public = fixed::<32>(&ack.public_key, "HelloAck public key")?;
    Identity::verify_bytes(
        &public,
        &hello_ack_transcript(ack),
        &ack.transcript_signature,
    )
    .map_err(|e| HandshakeError::Identity(e.to_string()))
}

pub(super) fn hello_transcript(hello: &Hello) -> Vec<u8> {
    transcript(
        b"fluxy-hello-v1",
        hello.protocol_version,
        &[
            &hello.device_id,
            hello.name.as_bytes(),
            hello.os.as_bytes(),
            &hello.cert_fingerprint,
            &hello.nonce,
            &hello.public_key,
            &[hello.resuming as u8],
        ],
    )
}

pub(super) fn hello_ack_transcript(ack: &HelloAck) -> Vec<u8> {
    transcript(
        b"fluxy-hello-ack-v1",
        ack.protocol_version,
        &[
            &ack.device_id,
            ack.name.as_bytes(),
            ack.os.as_bytes(),
            &ack.cert_fingerprint,
            &ack.nonce,
            &ack.public_key,
            &[ack.resuming as u8],
        ],
    )
}

pub(super) fn transcript(prefix: &[u8], version: u32, fields: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(prefix);
    out.extend_from_slice(&version.to_be_bytes());
    for field in fields {
        out.extend_from_slice(&(field.len() as u32).to_be_bytes());
        out.extend_from_slice(field);
    }
    out
}

pub(super) fn local_sas(identity: &Identity, tls: &TlsIdentity, nonce: [u8; 32]) -> SasInput {
    SasInput {
        device_id: identity.device_id(),
        nonce,
        cert_fingerprint: tls.fingerprint,
    }
}

pub(super) fn peer_sas(
    device: &[u8],
    nonce: [u8; 32],
    cert: [u8; 32],
) -> Result<SasInput, HandshakeError> {
    Ok(SasInput {
        device_id: uuid_from_slice(device)?,
        nonce,
        cert_fingerprint: cert,
    })
}

pub(crate) fn make_envelope(
    kind: MessageKind,
    identity: &Identity,
    session: Option<Uuid>,
    payload: Vec<u8>,
) -> Envelope {
    let mut message_id = Uuid::now_v7().as_bytes().to_vec();
    message_id[6] = 0x70;
    Envelope {
        protocol_version: PROTOCOL_VERSION,
        message_id,
        source_device_id: identity.device_id().as_bytes().to_vec(),
        session_id: session.unwrap_or_else(Uuid::nil).as_bytes().to_vec(),
        created_at_ms: now_ms(),
        kind: kind as i32,
        payload,
    }
}

pub(super) fn verify_trusted_peer(
    trust: &TrustStore,
    device_id: &[u8],
    public_key: &[u8],
    cert_fingerprint: &[u8],
) -> Result<(), HandshakeError> {
    let device_id = uuid_from_slice(device_id)?;
    let entry = trust.get(&device_id).ok_or_else(|| {
        HandshakeError::Untrusted(format!("{device_id} is not in the trust store"))
    })?;
    if entry.public_key.as_slice() != public_key {
        return Err(HandshakeError::Untrusted(
            "peer public key changed since pairing".into(),
        ));
    }
    if entry.cert_fingerprint.as_slice() != cert_fingerprint {
        return Err(HandshakeError::Untrusted(
            "peer certificate changed since pairing".into(),
        ));
    }
    Ok(())
}

pub(super) async fn send_error(
    send: &mut SendStream,
    identity: &Identity,
    session_id: Option<Uuid>,
    code: ErrorCode,
    message: &str,
) {
    let error = WireError {
        code: u32::from(code.as_u16()),
        message: message.to_string(),
        retryable: false,
    };
    let envelope = make_envelope(
        MessageKind::Error,
        identity,
        session_id,
        encode_payload(&error),
    );
    let _ = write_envelope(send, &envelope).await;
}

pub(super) fn ensure_kind(
    envelope: &Envelope,
    expected: MessageKind,
) -> Result<(), HandshakeError> {
    if envelope.kind == MessageKind::Error as i32 {
        // The server sends a stable ErrorCode and a message (for example Trust
        // after the peer was re-installed). Decode it instead of reporting
        // "expected HelloAck, got 6" and losing both the code and the reason.
        let error: WireError = decode_payload(&envelope.payload)?;
        return Err(if error.code == u32::from(ErrorCode::Trust.as_u16()) {
            HandshakeError::Untrusted(error.message)
        } else if error.code == u32::from(ErrorCode::Identity.as_u16()) {
            HandshakeError::Identity(error.message)
        } else if error.code == u32::from(ErrorCode::Timeout.as_u16()) {
            HandshakeError::Timeout
        } else {
            HandshakeError::Pairing(error.message)
        });
    }
    if envelope.kind != expected as i32 {
        return Err(HandshakeError::Pairing(format!(
            "expected {expected:?}, got {}",
            envelope.kind
        )));
    }
    Ok(())
}

pub(super) fn ensure_session(envelope: &Envelope, expected: Uuid) -> Result<(), HandshakeError> {
    if envelope.session_id.as_slice() != expected.as_bytes() {
        return Err(HandshakeError::Pairing("session mismatch".into()));
    }
    Ok(())
}

pub(super) fn default_capabilities() -> Capabilities {
    Capabilities {
        max_control_frame: fluxy_proto::MAX_CONTROL_FRAME as u32,
        max_chunk_size: 4 * 1024 * 1024,
        max_streams: 8,
        features: vec!["folder".into(), "resume".into(), "clipboard".into()],
        clipboard_max_bytes: 1024 * 1024,
    }
}

pub(super) fn negotiate_capabilities(local: &Capabilities, peer: &Capabilities) -> Capabilities {
    let features = local
        .features
        .iter()
        .filter(|feature| peer.features.contains(feature))
        .cloned()
        .collect();
    Capabilities {
        max_control_frame: local.max_control_frame.min(peer.max_control_frame),
        max_chunk_size: local.max_chunk_size.min(peer.max_chunk_size),
        max_streams: local.max_streams.min(peer.max_streams),
        features,
        clipboard_max_bytes: local.clipboard_max_bytes.min(peer.clipboard_max_bytes),
    }
}

pub(super) fn peer_certificate_fingerprint(connection: &Connection) -> Option<[u8; 32]> {
    let identity = connection.peer_identity()?;
    let certs = identity
        .downcast::<Vec<rustls::pki_types::CertificateDer<'static>>>()
        .ok()?;
    let cert = certs.first()?;
    Some(*blake3::hash(cert.as_ref()).as_bytes())
}

pub(super) fn fixed<const N: usize>(bytes: &[u8], field: &str) -> Result<[u8; N], HandshakeError> {
    bytes
        .try_into()
        .map_err(|_| HandshakeError::Identity(format!("{field} must be {N} bytes")))
}

pub(super) fn uuid_from_slice(bytes: &[u8]) -> Result<Uuid, HandshakeError> {
    Uuid::from_slice(bytes).map_err(|_| HandshakeError::Identity("invalid device id".into()))
}

pub(super) fn random_nonce() -> Result<[u8; 32], getrandom::Error> {
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce)?;
    Ok(nonce)
}
