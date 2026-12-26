//! High-level persistent control session that reconnects and dedupes chat.

use super::*;

/// A control session that transparently resumes after a disconnect. Callers
/// must keep reading next_event; a successful reconnect emits
/// SessionEvent::Reconnected before new messages arrive.
pub struct PersistentSession {
    addr: SocketAddr,
    server_id: Uuid,
    identity: Identity,
    tls: crate::tls::TlsIdentity,
    trust: TrustStore,
    backoff: Backoff,
    max_attempts: u32,
    session: Option<ControlSession>,
    seen: VecDeque<Uuid>,
    seen_set: HashSet<Uuid>,
}

impl PersistentSession {
    pub async fn connect(
        addr: SocketAddr,
        server_id: Uuid,
        identity: Identity,
        tls: crate::tls::TlsIdentity,
        trust: TrustStore,
    ) -> Result<Self, SessionError> {
        let mut persistent = Self {
            addr,
            server_id,
            identity,
            tls,
            trust,
            backoff: Backoff::new(),
            max_attempts: 8,
            session: None,
            seen: VecDeque::new(),
            seen_set: HashSet::new(),
        };
        let session = connect_trusted_with_retry(
            addr,
            server_id,
            &persistent.identity,
            &persistent.tls,
            &mut persistent.trust,
            &mut persistent.backoff,
            persistent.max_attempts,
        )
        .await?;
        persistent.session = Some(session);
        Ok(persistent)
    }

    pub fn peer(&self) -> Option<&PeerSession> {
        self.session.as_ref().map(ControlSession::peer)
    }

    pub fn trust(&self) -> &TrustStore {
        &self.trust
    }

    pub async fn send_text(&self, text: impl Into<String>) -> Result<Uuid, SessionError> {
        self.session
            .as_ref()
            .ok_or(SessionError::Closed)?
            .send_text(text)
            .await
    }

    pub async fn next_event(&mut self) -> Option<SessionEvent> {
        loop {
            let event = match self.session.as_mut() {
                Some(session) => session.next_event().await,
                None => None,
            };
            match event {
                Some(SessionEvent::Message { message_id, .. }) if !self.record_seen(message_id) => {
                    continue;
                }
                Some(SessionEvent::Disconnected { reason }) => {
                    if let Some(session) = self.session.take() {
                        session.close().await;
                    }
                    return self.reconnect(reason).await;
                }
                Some(event) => return Some(event),
                None => {
                    if let Some(session) = self.session.take() {
                        session.close().await;
                    }
                    return self.reconnect("control session ended".to_string()).await;
                }
            }
        }
    }

    fn record_seen(&mut self, message_id: Uuid) -> bool {
        if !self.seen_set.insert(message_id) {
            return false;
        }
        self.seen.push_back(message_id);
        const LIMIT: usize = 1024;
        if self.seen.len() > LIMIT
            && let Some(old) = self.seen.pop_front()
        {
            self.seen_set.remove(&old);
        }
        true
    }

    async fn reconnect(&mut self, reason: String) -> Option<SessionEvent> {
        match connect_trusted_with_retry(
            self.addr,
            self.server_id,
            &self.identity,
            &self.tls,
            &mut self.trust,
            &mut self.backoff,
            self.max_attempts,
        )
        .await
        {
            Ok(session) => {
                self.session = Some(session);
                Some(SessionEvent::Reconnected { reason })
            }
            Err(error) => Some(SessionEvent::Disconnected {
                reason: format!("reconnect failed: {error}"),
            }),
        }
    }
}
