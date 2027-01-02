//! Tauri-facing IPC: the wire types live in the types module, the runtime that
//! produces them lives here.
//!
//! The split follows different reasons to change: a view gains a field when the
//! protocol or a screen needs one, while the runtime changes when behaviour does.

mod contract_commands;
mod contract_pairing;
mod contract_rules;
mod contract_settings;
mod contract_state;
mod types;

pub use types::*;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use fluxy_app::{AppConfig, Engine};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::chat::{ChatPeer, ChatRuntime};
use crate::clipboard::{
    CLIPBOARD_POLL_INTERVAL, ClipboardWatchCache, ClipboardWatcher, clipboard_change_token,
};
use crate::network::NetworkRuntime;
use crate::notify::Notifier;
use crate::startup::{StartupBackend, platform_backend};
use crate::transfer::TransferRuntime;

/// Process-wide event sequence and snapshot version.
pub struct EventHub {
    sender: broadcast::Sender<AppEventEnvelope>,
    seq: AtomicU64,
    snapshot_version: AtomicU64,
    started_at: Instant,
    started_at_ms: i64,
}

impl EventHub {
    pub fn new() -> Self {
        let (sender, _receiver) = broadcast::channel(1024);
        Self {
            sender,
            seq: AtomicU64::new(0),
            snapshot_version: AtomicU64::new(1),
            started_at: Instant::now(),
            started_at_ms: now_ms(),
        }
    }

    pub fn emit(&self, event: AppEvent) -> AppEventEnvelope {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let envelope = AppEventEnvelope {
            seq,
            snapshot_version: self.snapshot_version.load(Ordering::SeqCst),
            emitted_at_ms: now_ms(),
            event,
        };
        let _ = self.sender.send(envelope.clone());
        envelope
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEventEnvelope> {
        self.sender.subscribe()
    }

    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::SeqCst)
    }

    pub fn snapshot_version(&self) -> u64 {
        self.snapshot_version.load(Ordering::SeqCst)
    }

    pub fn bump_snapshot(&self) -> u64 {
        self.snapshot_version.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn started_at_ms(&self) -> i64 {
        self.started_at_ms
    }

    pub fn uptime_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    pub fn receiver_count(&self) -> usize {
        self.sender.receiver_count()
    }
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct AppState {
    engine: Arc<Mutex<Engine>>,
    pub hub: Arc<EventHub>,
    pub network: Arc<NetworkRuntime>,
    pub chat: Arc<ChatRuntime>,
    pub transfer: Arc<TransferRuntime>,
    pub notifier: Arc<Notifier>,
    /// Login-item backend. Injected so tests never touch the real Run key or
    /// autostart directory.
    startup: Arc<dyn StartupBackend>,
    /// Set before a deliberate quit so the window-close handler stops hiding.
    quitting: Arc<std::sync::atomic::AtomicBool>,
}

/// Resolve a trusted device id into a reachable peer: a live chat session
/// first, then the discovery table. A device that is neither is offline.
fn resolve_chat_peer(
    engine: &Arc<Mutex<Engine>>,
    network: &NetworkRuntime,
    chat: &ChatRuntime,
    device_id: &str,
) -> Result<ChatPeer, IpcError> {
    let id =
        Uuid::parse_str(device_id).map_err(|_| IpcError::internal("invalid chat device id"))?;
    let entry = engine
        .lock()
        .map_err(|_| IpcError::internal("engine state poisoned"))?
        .trusted_devices()
        .into_iter()
        .find(|entry| entry.device_id == id)
        .ok_or_else(|| IpcError {
            code: "not_trusted".into(),
            code_number: 4202,
            message: "device is not trusted for chat".into(),
            retryable: false,
        })?;
    if let Some(peer) = chat.known_peer(id) {
        return Ok(peer);
    }
    let nearby = network.nearby_peer(device_id).map_err(|_| IpcError {
        code: "peer_offline".into(),
        code_number: 4201,
        message: "device is not currently reachable on the LAN".into(),
        retryable: true,
    })?;
    let preference = engine
        .lock()
        .map(|engine| engine.config().ip_preference)
        .unwrap_or_default();
    let addr = nearby.socket_addr_for(preference).ok_or_else(|| IpcError {
        code: "peer_offline".into(),
        code_number: 4201,
        message: "device has no usable LAN address".into(),
        retryable: true,
    })?;
    Ok(ChatPeer {
        device_id: id,
        name: entry.name,
        platform: entry.platform,
        addr,
    })
}

/// Whether the user asked for automatic clipboard sending. Read on every
/// watcher tick so the switch takes effect without a restart.
fn auto_clipboard_enabled(engine: &Arc<Mutex<Engine>>) -> bool {
    engine
        .lock()
        .map(|engine| engine.config().auto_clipboard)
        .unwrap_or(false)
}

/// Every trusted device that is reachable right now.
fn online_trusted_peers(
    engine: &Arc<Mutex<Engine>>,
    network: &NetworkRuntime,
    chat: &ChatRuntime,
) -> Vec<ChatPeer> {
    let ids: Vec<String> = engine
        .lock()
        .map(|engine| {
            engine
                .trusted_devices()
                .iter()
                .map(|entry| entry.device_id.to_string())
                .collect()
        })
        .unwrap_or_default();
    ids.iter()
        .filter_map(|id| resolve_chat_peer(engine, network, chat, id).ok())
        .collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;
