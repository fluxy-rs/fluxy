//! Trusted-session connect, retry and accept entry points.

use super::*;

/// Connect to an already-paired server, resume the authenticated session, and
/// open its multiplexed control stream.
pub async fn connect_trusted(
    addr: SocketAddr,
    server_device_id: Uuid,
    identity: &Identity,
    tls: &crate::tls::TlsIdentity,
    trust: &mut TrustStore,
) -> Result<ControlSession, SessionError> {
    connect_trusted_bound(addr, server_device_id, identity, tls, trust, None).await
}

/// Like connect_trusted, but pins the outbound UDP endpoint to the selected
/// interface. This is what makes a manual interface choice work for chat,
/// resume, retries and transfer reconnects (not just the inbound listener).
pub async fn connect_trusted_bound(
    addr: SocketAddr,
    server_device_id: Uuid,
    identity: &Identity,
    tls: &crate::tls::TlsIdentity,
    trust: &mut TrustStore,
    binding: Option<&InterfaceBinding>,
) -> Result<ControlSession, SessionError> {
    let fingerprint = trust
        .get(&server_device_id)
        .ok_or_else(|| SessionError::Untrusted(format!("{server_device_id} is not trusted")))?
        .cert_fingerprint;
    let endpoint =
        client_endpoint_bound(client_bind_address(addr), tls, fingerprint, binding).await?;
    tracing::info!(%addr, "dialling the peer");
    let connection = connect(&endpoint, addr).await?;
    tracing::info!(%addr, "quic handshake completed");
    let peer = handshake::client_resume(&connection, identity, tls, trust).await?;
    tracing::info!(%addr, "resume handshake completed");
    let session = ControlSession::open_with_config(
        &connection,
        identity,
        &peer,
        SessionConfig::from_peer(&peer),
        Some(endpoint),
    )
    .await;
    match &session {
        Ok(_) => tracing::info!(%addr, "control stream open"),
        Err(error) => tracing::warn!(%addr, %error, "control stream failed"),
    }
    session
}

/// Connect with bounded exponential backoff. The trust store is re-read on
/// every attempt, so a revocation during the retry window is respected.
pub async fn connect_trusted_with_retry(
    addr: SocketAddr,
    server_device_id: Uuid,
    identity: &Identity,
    tls: &crate::tls::TlsIdentity,
    trust: &mut TrustStore,
    backoff: &mut Backoff,
    max_attempts: u32,
) -> Result<ControlSession, SessionError> {
    let mut attempts = max_attempts.max(1);
    loop {
        match connect_trusted(addr, server_device_id, identity, tls, trust).await {
            Ok(session) => {
                backoff.reset();
                return Ok(session);
            }
            Err(error) => {
                attempts -= 1;
                if attempts == 0 || !error.is_retryable() {
                    return Err(error);
                }
                tokio::time::sleep(backoff.next_delay()).await;
            }
        }
    }
}

/// Server-side helper for one authenticated control session.
pub async fn accept_session<F>(
    connection: &Connection,
    identity: &Identity,
    tls: &crate::tls::TlsIdentity,
    trust: &mut TrustStore,
    limiter: &mut PairingLimiter,
    confirm: F,
) -> Result<ControlSession, SessionError>
where
    F: Fn(&str) -> bool + Send + Sync,
{
    let peer = handshake::server_pair(connection, identity, tls, trust, limiter, confirm).await?;
    ControlSession::accept(connection, identity, &peer).await
}
