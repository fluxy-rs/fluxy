//! AppState snapshot build plus chat and clipboard command adapters.

use super::*;

impl AppState {
    pub fn snapshot(&self) -> Result<AppSnapshot, IpcError> {
        self.snapshot_attempt(0)
    }

    /// Read the snapshot and accept it only when no event bumped the cursor
    /// while the state was being gathered. Cursor-before-read alone allowed a
    /// state change to leak into a snapshot carrying the older seq, so the
    /// frontend applied that event a second time.
    fn snapshot_attempt(&self, attempt: u8) -> Result<AppSnapshot, IpcError> {
        // Capture the cursor before reading mutable state. Any event emitted
        // after this point produces a visible seq/version gap, so the frontend
        // refetches instead of assuming this snapshot included that event.
        let snapshot_version = self.hub.snapshot_version();
        let seq = self.hub.seq();
        let (status, trusted, config) = {
            let engine = self.lock_engine()?;
            (
                EngineStatusView::from(engine.status()),
                engine.trusted_devices(),
                engine.config().clone(),
            )
        };
        let settings = self.settings_view(&config);
        let peers = self.network.peer_summaries(&trusted);
        // Discovery knows what a peer calls itself now; the trust file only has
        // what it called itself at pairing time. Adopt the live name so an
        // offline peer still shows the right label on the next start.
        {
            let observed: Vec<(uuid::Uuid, String)> = peers
                .iter()
                .filter(|peer| peer.trusted && !peer.name.trim().is_empty())
                .filter_map(|peer| {
                    peer.device_id
                        .parse::<uuid::Uuid>()
                        .ok()
                        .map(|id| (id, peer.name.clone()))
                })
                .collect();
            if let Ok(mut engine) = self.lock_engine() {
                let names = observed.iter().map(|(id, name)| (id, name.as_str()));
                let _ = engine.sync_peer_names(names);
            }
        }
        let network = self.network.status();
        let chat = self.chat.snapshot(&trusted, &peers);
        let clipboard = self.chat.clipboard_snapshot();

        let snapshot = AppSnapshot {
            snapshot_version,
            seq,
            status,
            peers,
            transfers: self.transfer.snapshot(),
            settings,
            network,
            chat,
            clipboard,
        };
        if snapshot_version == self.hub.snapshot_version() && seq == self.hub.seq() {
            return Ok(snapshot);
        }
        if attempt < 4 {
            return self.snapshot_attempt(attempt + 1);
        }
        // Under a continuous event storm, return the last read rather than a
        // failed IPC. Its old cursor still makes the frontend reconcile.
        Ok(snapshot)
    }

    fn chat_peer(&self, device_id: &str) -> Result<ChatPeer, IpcError> {
        resolve_chat_peer(&self.engine, &self.network, &self.chat, device_id)
    }

    pub fn chat_open(&self, device_id: &str) -> Result<(), IpcError> {
        let peer = self.chat_peer(device_id)?;
        self.chat.open(peer)
    }

    pub async fn chat_send(
        &self,
        device_id: &str,
        text: String,
    ) -> Result<crate::contract::ChatMessageView, IpcError> {
        let peer = self.chat_peer(device_id)?;
        self.chat.send(peer, text).await
    }

    pub async fn chat_retry(
        &self,
        device_id: &str,
        message_id: &str,
    ) -> Result<crate::contract::ChatMessageView, IpcError> {
        let peer = self.chat_peer(device_id)?;
        let message_id = Uuid::parse_str(message_id)
            .map_err(|_| IpcError::internal("invalid chat message id"))?;
        self.chat.retry(peer, message_id).await
    }

    pub async fn clipboard_share(&self, device_id: &str) -> Result<ClipboardShareView, IpcError> {
        let peer = self.chat_peer(device_id)?;
        self.chat.share_clipboard(peer).await
    }

    pub async fn clipboard_accept(
        &self,
        device_id: &str,
        offer_id: &str,
    ) -> Result<ClipboardShareView, IpcError> {
        let peer = self.chat_peer(device_id)?;
        let offer_id = Uuid::parse_str(offer_id)
            .map_err(|_| IpcError::internal("invalid clipboard offer id"))?;
        self.chat.accept_clipboard(peer, offer_id).await
    }

    pub async fn clipboard_reject(
        &self,
        device_id: &str,
        offer_id: &str,
    ) -> Result<ClipboardShareView, IpcError> {
        let peer = self.chat_peer(device_id)?;
        let offer_id = Uuid::parse_str(offer_id)
            .map_err(|_| IpcError::internal("invalid clipboard offer id"))?;
        self.chat.reject_clipboard(peer, offer_id).await
    }
}
