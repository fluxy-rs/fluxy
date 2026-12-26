//! ChatRuntime construction, snapshot, message deletion and transfer accessors.

use super::*;

impl ChatRuntime {
    pub fn new(engine: Arc<Mutex<Engine>>, hub: Arc<EventHub>) -> Arc<Self> {
        Self::with_notifier(engine, hub, Arc::new(Notifier::default()))
    }

    pub fn with_notifier(
        engine: Arc<Mutex<Engine>>,
        hub: Arc<EventHub>,
        notifier: Arc<Notifier>,
    ) -> Arc<Self> {
        Self::with_clipboard(engine, hub, notifier, Arc::new(SystemClipboard::new()))
    }

    /// Build a runtime over an explicit clipboard backend. The desktop shell
    /// passes the system clipboard; tests pass a fake one so the automatic
    /// watcher can be driven without a real clipboard server.
    pub fn with_clipboard(
        engine: Arc<Mutex<Engine>>,
        hub: Arc<EventHub>,
        notifier: Arc<Notifier>,
        backend: Arc<dyn TextClipboard>,
    ) -> Arc<Self> {
        Arc::new(Self {
            engine,
            hub,
            messages: Mutex::new(VecDeque::new()),
            sessions: Mutex::new(HashMap::new()),
            clipboard: ClipboardState::new(backend),
            notifier,
            transfer: Mutex::new(None),
            address_book: Mutex::new(None),
            outbound_binding: Mutex::new(None),
            next_generation: AtomicU64::new(1),
        })
    }

    /// Install the discovery-backed address lookup. Called by the network runtime
    /// once both halves exist.
    pub fn set_address_book(&self, resolver: PeerResolver) {
        if let Ok(mut slot) = self.address_book.lock() {
            *slot = Some(resolver);
        }
    }

    /// NetworkRuntime calls this after every successful bind.
    pub fn set_outbound_binding(&self, binding: Option<InterfaceBinding>) {
        if let Ok(mut slot) = self.outbound_binding.lock() {
            *slot = binding;
        }
    }

    pub(crate) fn outbound_binding(&self) -> Option<InterfaceBinding> {
        self.outbound_binding
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// The address discovery last reported for a peer, if any.
    pub fn current_addr(&self, device_id: &Uuid) -> Option<SocketAddr> {
        self.address_book
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().and_then(|resolve| resolve(*device_id)))
            .map(|peer| peer.addr)
    }

    /// The address discovery last reported for a peer, or the caller's fallback.
    pub(super) fn freshest(&self, device_id: &Uuid, fallback: SocketAddr) -> SocketAddr {
        self.current_addr(device_id).unwrap_or(fallback)
    }

    pub fn snapshot(&self, trusted: &[TrustEntry], peers: &[PeerSummary]) -> ChatSnapshot {
        let messages = self
            .messages
            .lock()
            .map(|messages| messages.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let sessions = self
            .sessions
            .lock()
            .map(|sessions| {
                sessions
                    .iter()
                    .map(|(id, entry)| (*id, entry.connected))
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        let mut conversations = trusted
            .iter()
            .map(|entry| {
                let id = entry.device_id;
                let summary = peers.iter().find(|peer| peer.device_id == id.to_string());
                let connected = sessions.get(&id).copied().unwrap_or(false);
                let session_state = if connected {
                    "connected"
                } else if sessions.contains_key(&id) {
                    "connecting"
                } else {
                    "idle"
                };
                let last = messages
                    .iter()
                    .rev()
                    .find(|message| message.device_id == id.to_string());
                ChatConversationView {
                    device_id: id.to_string(),
                    name: entry.name.clone(),
                    platform: entry.platform.clone(),
                    online: summary.map(|peer| peer.online).unwrap_or(false) || connected,
                    session_state: session_state.into(),
                    last_message: last.map(|message| preview(&message.text)),
                    last_at_ms: last.map(|message| message.created_at_ms).unwrap_or(0),
                }
            })
            .collect::<Vec<_>>();
        conversations.sort_by(|a, b| {
            b.last_at_ms
                .cmp(&a.last_at_ms)
                .then_with(|| a.name.cmp(&b.name))
        });
        ChatSnapshot {
            conversations,
            messages,
        }
    }

    /// Delete one message from this device's in-memory transcript. The peer
    /// still has its copy: the protocol has no recall. The conversation preview
    /// is derived from the same list, so it stops showing the text too.
    pub fn delete_message(&self, message_id: &str) -> bool {
        let removed = self
            .messages
            .lock()
            .map(|mut messages| {
                let before = messages.len();
                messages.retain(|message| message.message_id != message_id);
                messages.len() < before
            })
            .unwrap_or(false);
        if removed {
            self.hub.bump_snapshot();
        }
        removed
    }

    pub fn open(self: &Arc<Self>, peer: ChatPeer) -> Result<(), IpcError> {
        self.check_trusted(peer.device_id)?;
        self.ensure_session(peer)?;
        Ok(())
    }

    /// Connect the transfer runtime after both have been constructed.
    pub fn attach_transfer(&self, transfer: Arc<TransferRuntime>) {
        if let Ok(mut slot) = self.transfer.lock() {
            *slot = Some(transfer);
        }
    }

    pub(super) fn transfer(&self) -> Option<Arc<TransferRuntime>> {
        self.transfer.lock().ok().and_then(|slot| slot.clone())
    }

    /// The control-stream handles for an established session, if any.
    pub fn transfer_session(&self, device_id: Uuid) -> Option<TransferSession> {
        let sessions = self.sessions.lock().ok()?;
        let entry = sessions.get(&device_id)?;
        if !entry.connected {
            return None;
        }
        let sender = entry.control.lock().ok()?.clone()?;
        let connection = entry.connection.lock().ok()?.clone()?;
        let session_id = entry.session_id.lock().ok().and_then(|slot| *slot)?;
        Some(TransferSession {
            sender,
            connection,
            session_id,
            capabilities: entry.capabilities.clone(),
        })
    }

    pub(super) fn end_session(&self, device_id: Uuid, generation: u64, reason: &str) {
        tracing::info!(%device_id, %reason, "chat session ended");
        let removed = self
            .sessions
            .lock()
            .map(|mut sessions| {
                if sessions
                    .get(&device_id)
                    .is_some_and(|entry| entry.generation == generation)
                {
                    sessions.remove(&device_id);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if !removed {
            return;
        }
        self.fail_pending(
            device_id,
            "connection_lost",
            "the message was not acknowledged before the session ended",
            true,
        );
        self.emit(ChatEvent::Disconnected {
            device_id: device_id.to_string(),
            reason: reason.into(),
            at_ms: now_ms(),
        });
    }
}
