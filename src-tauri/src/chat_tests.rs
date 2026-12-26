use super::*;
use fluxy_app::AppPaths;
use std::time::Duration;

fn runtime() -> (tempfile::TempDir, Arc<ChatRuntime>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let engine = Engine::load(paths).unwrap();
    let hub = Arc::new(EventHub::new());
    let runtime = ChatRuntime::new(Arc::new(Mutex::new(engine)), hub);
    (dir, runtime)
}

/// A clipboard backend that answers with whatever the test stored.
struct FakeClipboard {
    text: Mutex<String>,
}

impl FakeClipboard {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            text: Mutex::new(text.to_string()),
        })
    }

    fn set(&self, text: &str) {
        *self.text.lock().unwrap() = text.to_string();
    }
}

impl TextClipboard for FakeClipboard {
    fn read_text(&self) -> Result<String, String> {
        Ok(self.text.lock().unwrap().clone())
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        self.set(text);
        Ok(())
    }
}

fn watching_runtime(text: &str) -> (tempfile::TempDir, Arc<ChatRuntime>, Arc<FakeClipboard>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let engine = Engine::load(paths).unwrap();
    let hub = Arc::new(EventHub::new());
    let backend = FakeClipboard::new(text);
    let runtime = ChatRuntime::with_clipboard(
        Arc::new(Mutex::new(engine)),
        hub,
        Arc::new(Notifier::default()),
        backend.clone(),
    );
    (dir, runtime, backend)
}

/// T-10: the watcher must never offer back content that arrived from a
/// peer, however long it stays on the clipboard.
#[test]
fn the_watcher_never_sends_received_content_back() {
    let (_dir, runtime, backend) = watching_runtime("");
    let device = Uuid::now_v7();
    let offer_id = Uuid::now_v7();
    let text = "text from the peer";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    runtime.clipboard.receive_offer(
        device,
        offer_id,
        text.len() as u64,
        digest,
        "text from the p".into(),
        120_000,
    );
    runtime.clipboard.accept(device, offer_id).unwrap();
    let (events, ack) = runtime
        .clipboard
        .apply_text(device, offer_id, text.to_string(), digest);
    assert!(ack.applied);
    assert!(!events.is_empty());
    assert_eq!(backend.read_text().unwrap(), text);

    // The value is now on the local clipboard, so a watching device would
    // see it - but it was received, so it must stay quiet.
    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, start)
            .is_none()
    );
    assert!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                None,
                start + Duration::from_secs(5)
            )
            .is_none()
    );

    // Content the user copied locally is still sent after the debounce.
    backend.set("typed on this device");
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, start)
            .is_none()
    );
    assert_eq!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                None,
                start + Duration::from_secs(1)
            )
            .as_deref(),
        Some("typed on this device")
    );
}

fn entry(device_id: Uuid) -> TrustEntry {
    TrustEntry {
        device_id,
        name: "Peer".into(),
        platform: "test".into(),
        public_key: [1; 32],
        cert_fingerprint: [2; 32],
        paired_at_ms: 1,
        clipboard_policy: fluxy_core::ClipboardPolicy::Ask,
        auto_accept: fluxy_core::AutoAcceptPolicy::Inherit,
    }
}

fn outgoing(device_id: Uuid) -> ChatMessageView {
    ChatMessageView {
        message_id: Uuid::now_v7().to_string(),
        device_id: device_id.to_string(),
        direction: ChatDirection::Sent,
        text: "hello".into(),
        state: ChatMessageState::Sending,
        created_at_ms: now_ms(),
        sequence: 0,
        copy_hint: false,
        error_code: None,
        error_message: None,
        retryable: false,
    }
}

#[test]
fn enabling_the_watcher_records_but_does_not_send_the_current_clipboard() {
    let (_dir, runtime, _backend) = watching_runtime("a password copied earlier");
    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    // The shell primes the watcher the first time it sees the switch on.
    runtime.prime_clipboard_watch(&mut watcher);
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, start)
            .is_none()
    );
    assert!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                None,
                start + Duration::from_secs(30)
            )
            .is_none()
    );
}

#[test]
fn an_unchanged_token_still_sends_after_the_debounce() {
    let (_dir, runtime, _backend) = watching_runtime("typed here");
    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    // The first tick reads the clipboard and records it under the token.
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, Some(1), start)
            .is_none()
    );
    // The second sees the same token and reuses the text instead of
    // reading it again; the debounce still fires, so the value is sent.
    assert_eq!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                Some(1),
                start + Duration::from_secs(1)
            )
            .as_deref(),
        Some("typed here")
    );
}

#[test]
fn incoming_message_is_deduplicated_and_visible_in_snapshot() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    let message_id = Uuid::now_v7();
    runtime.record_incoming(peer, message_id, "first".into(), 4, false);
    runtime.record_incoming(peer, message_id, "duplicate".into(), 5, true);

    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert_eq!(snapshot.messages.len(), 1);
    assert_eq!(snapshot.messages[0].text, "first");
    assert_eq!(snapshot.messages[0].state, ChatMessageState::Received);
    assert_eq!(
        snapshot.conversations[0].last_message.as_deref(),
        Some("first")
    );
}

#[test]
fn ack_marks_only_sending_messages_delivered() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    let message = outgoing(peer);
    let message_id = Uuid::parse_str(&message.message_id).unwrap();
    runtime.push_message(message);
    runtime.record_ack(peer, message_id, true);

    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert_eq!(snapshot.messages[0].state, ChatMessageState::Delivered);
    assert!(!snapshot.messages[0].retryable);
}

#[test]
fn pending_messages_fail_when_the_session_ends() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    let message = outgoing(peer);
    runtime.push_message(message);
    runtime.fail_pending(peer, "connection_lost", "lost", true);

    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert_eq!(snapshot.messages[0].state, ChatMessageState::Failed);
    assert_eq!(
        snapshot.messages[0].error_code.as_deref(),
        Some("connection_lost")
    );
    assert!(snapshot.messages[0].retryable);
}

#[test]
fn reset_clears_the_memory_only_transcript() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    runtime.push_message(outgoing(peer));
    runtime.reset();
    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert!(snapshot.messages.is_empty());
}

#[test]
fn reset_connections_keeps_the_transcript_and_fails_unacknowledged_messages() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    let (sender, _receiver) = mpsc::channel(4);
    runtime.sessions.lock().unwrap().insert(
        peer,
        SessionEntry {
            generation: 1,
            connected: true,
            sender,
            peer: ChatPeer {
                device_id: peer,
                name: "peer".to_string(),
                platform: "test".to_string(),
                addr: "127.0.0.1:42420".parse().unwrap(),
            },
            control: Mutex::new(None),
            connection: Mutex::new(None),
            session_id: Mutex::new(None),
            capabilities: None,
        },
    );
    runtime.push_message(outgoing(peer));
    runtime.reset_connections();
    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert_eq!(snapshot.messages.len(), 1);
    assert_eq!(snapshot.messages[0].state, ChatMessageState::Failed);
    assert_eq!(
        snapshot.messages[0].error_code.as_deref(),
        Some("connection_lost")
    );
    assert!(snapshot.messages[0].retryable);
}

#[test]
fn transcript_is_bounded() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    for _ in 0..(MAX_MESSAGES + 3) {
        runtime.push_message(outgoing(peer));
    }
    let snapshot = runtime.snapshot(&[entry(peer)], &[]);
    assert_eq!(snapshot.messages.len(), MAX_MESSAGES);
}

#[test]
fn clipboard_policy_decisions_are_explicit() {
    assert_eq!(
        decide_offer(ClipboardReceivePolicy::Ask, false, false),
        OfferDecision::Ask
    );
    assert_eq!(
        decide_offer(ClipboardReceivePolicy::Auto, false, false),
        OfferDecision::Auto
    );
    assert!(matches!(
        decide_offer(ClipboardReceivePolicy::Reject, false, false),
        OfferDecision::Reject {
            code: "policy_reject",
            ..
        }
    ));
    assert!(matches!(
        decide_offer(ClipboardReceivePolicy::Auto, true, false),
        OfferDecision::Reject {
            code: "echo_suppressed",
            ..
        }
    ));
    assert!(matches!(
        decide_offer(ClipboardReceivePolicy::Auto, false, true),
        OfferDecision::Reject {
            code: "duplicate_content",
            ..
        }
    ));
}

#[test]
fn deleting_a_message_removes_it_from_the_transcript_and_preview() {
    let (_dir, runtime) = runtime();
    let device = Uuid::now_v7();
    let message = outgoing(device);
    let message_id = message.message_id.clone();
    runtime.messages.lock().unwrap().push_back(message);

    let trust = entry(device);
    let before = runtime.snapshot(std::slice::from_ref(&trust), &[]);
    assert_eq!(
        before.conversations[0].last_message.as_deref(),
        Some("hello")
    );

    assert!(runtime.delete_message(&message_id));
    let after = runtime.snapshot(std::slice::from_ref(&trust), &[]);
    assert!(after.messages.is_empty());
    assert_eq!(after.conversations[0].last_message, None);
    assert!(!runtime.delete_message(&message_id));
}
