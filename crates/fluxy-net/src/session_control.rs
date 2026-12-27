//! ControlSession lifecycle, sender creation and shutdown.

use super::*;

impl ControlSession {
    pub async fn open(
        connection: &Connection,
        identity: &Identity,
        peer: &PeerSession,
    ) -> Result<Self, SessionError> {
        Self::open_with_config(
            connection,
            identity,
            peer,
            SessionConfig::from_peer(peer),
            None,
        )
        .await
    }

    pub async fn open_with_config(
        connection: &Connection,
        identity: &Identity,
        peer: &PeerSession,
        config: SessionConfig,
        endpoint: Option<Endpoint>,
    ) -> Result<Self, SessionError> {
        let (send, recv) = connection
            .open_bi()
            .await
            .map_err(|e| SessionError::Transport(TransportError::Stream(e.to_string())))?;
        Ok(Self::start(
            connection.clone(),
            identity,
            peer.clone(),
            send,
            recv,
            config,
            endpoint,
        ))
    }

    pub async fn accept(
        connection: &Connection,
        identity: &Identity,
        peer: &PeerSession,
    ) -> Result<Self, SessionError> {
        Self::accept_with_config(
            connection,
            identity,
            peer,
            SessionConfig::from_peer(peer),
            None,
        )
        .await
    }

    pub async fn accept_with_config(
        connection: &Connection,
        identity: &Identity,
        peer: &PeerSession,
        config: SessionConfig,
        endpoint: Option<Endpoint>,
    ) -> Result<Self, SessionError> {
        tracing::info!(remote = %connection.remote_address(), "waiting for the peer control stream");
        let (send, recv) = match connection.accept_bi().await {
            Ok(pair) => {
                tracing::info!("peer control stream accepted");
                pair
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    reason = ?connection.close_reason(),
                    "accepting the peer control stream failed"
                );
                return Err(SessionError::Transport(TransportError::Stream(
                    error.to_string(),
                )));
            }
        };
        Ok(Self::start(
            connection.clone(),
            identity,
            peer.clone(),
            send,
            recv,
            config,
            endpoint,
        ))
    }

    pub fn peer(&self) -> &PeerSession {
        &self.peer
    }

    pub fn session_id(&self) -> Uuid {
        self.peer.session_id
    }

    pub async fn next_event(&mut self) -> Option<SessionEvent> {
        self.events.recv().await
    }

    /// The underlying QUIC connection. Transfer tasks open their own
    /// bidirectional data stream on it while this session keeps the control
    /// stream.
    pub fn connection(&self) -> Connection {
        self.connection.clone()
    }

    pub fn sender(&self) -> ControlSender {
        ControlSender {
            commands: self.commands.clone(),
        }
    }

    pub async fn send_text(&self, text: impl Into<String>) -> Result<Uuid, SessionError> {
        self.sender().send_text(text).await
    }

    /// Send with a caller-supplied id. Retrying an unacknowledged message must
    /// reuse its original id so the receiver can deduplicate it.
    pub async fn send_text_with_id(
        &self,
        message_id: Uuid,
        text: impl Into<String>,
    ) -> Result<Uuid, SessionError> {
        self.sender().send_text_with_id(message_id, text).await
    }

    pub async fn send_clipboard_offer(
        &self,
        offer: ClipboardShareOffer,
    ) -> Result<Uuid, SessionError> {
        self.sender().send_clipboard_offer(offer).await
    }

    pub async fn send_clipboard_text(
        &self,
        offer_id: Uuid,
        text: impl Into<String>,
        digest: [u8; 32],
    ) -> Result<Uuid, SessionError> {
        self.sender()
            .send_clipboard_text(offer_id, text, digest)
            .await
    }

    pub async fn send_clipboard_ack(
        &self,
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Result<Uuid, SessionError> {
        self.sender()
            .send_clipboard_ack(offer_id, accepted, applied, code, message)
            .await
    }

    pub async fn close(mut self) {
        // Queue Close behind any ACK the actor still owes, then give it a
        // bounded moment to process that command and send CONNECTION_CLOSE.
        // Aborting immediately (the old behaviour) lost the close frame and
        // could also cut off a reply queued just before it.
        let _ = self.commands.send(Command::Close).await;
        let _ = timeout(Duration::from_secs(1), &mut self.task).await;
        self.task.abort();
    }

    fn start(
        connection: Connection,
        identity: &Identity,
        peer: PeerSession,
        send: SendStream,
        recv: RecvStream,
        config: SessionConfig,
        endpoint: Option<Endpoint>,
    ) -> Self {
        // Chat, clipboard and transfer negotiation all ride this stream. Bulk
        // chunk data uses its own uni streams, so scheduling control frames at
        // a higher priority keeps chat responsive while a transfer saturates
        // the link (acceptance T-06).
        let _ = send.set_priority(CONTROL_STREAM_PRIORITY);
        let (commands, command_rx) = mpsc::channel(16);
        let (events, event_rx) = mpsc::channel(64);
        let (incoming, incoming_rx) = mpsc::channel(32);

        // The reader is the only layer that knows why the control stream
        // ended; the actor just sees the channel close.
        let ended = std::sync::Arc::new(std::sync::Mutex::new(None));
        let reader = tokio::spawn(read_loop(recv, incoming, ended.clone()));
        let task = tokio::spawn(actor_loop(
            connection.clone(),
            identity.clone(),
            peer.clone(),
            send,
            incoming_rx,
            command_rx,
            events,
            config,
            reader,
            ended,
        ));

        Self {
            peer,
            connection,
            commands,
            events: event_rx,
            task,
            _endpoint: endpoint,
        }
    }
}

impl Drop for ControlSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}
