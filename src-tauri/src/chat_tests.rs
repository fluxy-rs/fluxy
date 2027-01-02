use super::*;
use crate::contract::{ClipboardSensitivity, ClipboardSensitivityKind};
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
    source_mark: Mutex<ClipboardSourceMark>,
}

impl FakeClipboard {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            text: Mutex::new(text.to_string()),
            source_mark: Mutex::new(ClipboardSourceMark::None),
        })
    }

    fn set(&self, text: &str) {
        *self.text.lock().unwrap() = text.to_string();
    }

    fn set_mark(&self, mark: ClipboardSourceMark) {
        *self.source_mark.lock().unwrap() = mark;
    }
}

impl TextClipboard for FakeClipboard {
    fn read_text(&self) -> Result<String, String> {
        Ok(self.text.lock().unwrap().clone())
    }

    fn read_content(&self) -> Result<ClipboardContent, String> {
        Ok(ClipboardContent {
            text: self.text.lock().unwrap().clone(),
            source_mark: *self.source_mark.lock().unwrap(),
        })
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

/// A clipboard backend whose write blocks until the test releases it, so a
/// watcher tick can run while the write is still pending.
struct DelayedClipboard {
    text: Mutex<String>,
    started: (Mutex<bool>, std::sync::Condvar),
    release: (Mutex<bool>, std::sync::Condvar),
}

impl DelayedClipboard {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            text: Mutex::new(text.to_string()),
            started: (Mutex::new(false), std::sync::Condvar::new()),
            release: (Mutex::new(false), std::sync::Condvar::new()),
        })
    }

    fn wait_started(&self) {
        let mut started = self.started.0.lock().unwrap();
        while !*started {
            started = self.started.1.wait(started).unwrap();
        }
    }

    fn allow_write(&self) {
        *self.release.0.lock().unwrap() = true;
        self.release.1.notify_all();
    }
}

impl TextClipboard for DelayedClipboard {
    fn read_text(&self) -> Result<String, String> {
        Ok(self.text.lock().unwrap().clone())
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        *self.started.0.lock().unwrap() = true;
        self.started.1.notify_all();
        let mut released = self.release.0.lock().unwrap();
        while !*released {
            released = self.release.1.wait(released).unwrap();
        }
        *self.text.lock().unwrap() = text.to_string();
        Ok(())
    }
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
            .map(|candidate| candidate.text),
        Some("typed on this device".to_string())
    );
}

#[test]
fn copied_rule_export_stays_suppressed_while_on_the_clipboard() {
    let (_dir, runtime, backend) = watching_runtime("");
    let json = r#"{"version":1,"rules":[{"name":"Project","pattern":"PRJ-[0-9]{4}"}]}"#;
    runtime.copy_clipboard_text(json).unwrap();
    assert_eq!(backend.read_text().unwrap(), json);
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    assert!(runtime.clipboard.is_self_written_current(&digest));
    assert!(!runtime.clipboard.is_recent_applied(&digest));

    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    // Suppression is not tied to the recent-applied TTL or its 16-entry cap.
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
                start + Duration::from_secs(3600)
            )
            .is_none()
    );

    // Once the clipboard moves on, the self-written slot clears and ordinary
    // text is offered after the usual debounce.
    backend.set("ordinary text");
    let moved = start + Duration::from_secs(3601);
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, moved)
            .is_none()
    );
    let candidate = runtime
        .clipboard_watch_tick(
            &mut watcher,
            &mut cache,
            None,
            moved + Duration::from_secs(1),
        )
        .expect("ordinary clipboard text should be offered");
    assert_eq!(candidate.text, "ordinary text");

    // A manual copy of the JSON after moving away is ordinary input too.
    backend.set(json);
    let after = moved + Duration::from_secs(2);
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, after)
            .is_none()
    );
    let candidate = runtime
        .clipboard_watch_tick(
            &mut watcher,
            &mut cache,
            None,
            after + Duration::from_secs(1),
        )
        .expect("a manual re-copy should be offered");
    assert_eq!(candidate.text, json);

    // Export Copy is not treated as received content, so a deliberate manual
    // share is not rejected as a duplicate.
    let device = Uuid::now_v7();
    assert!(
        runtime
            .clipboard
            .begin_outgoing_with_policy(device, json.into(), 1024, true, false)
            .is_ok()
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
            .map(|candidate| candidate.text),
        Some("typed here".to_string())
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

fn offer(text: &str, origin_id: Option<Uuid>) -> IncomingClipboardOffer {
    IncomingClipboardOffer {
        offer_id: Uuid::now_v7(),
        size_bytes: text.len() as u64,
        digest: *blake3::hash(text.as_bytes()).as_bytes(),
        preview: text.to_string(),
        ttl_ms: 120_000,
        origin_id,
        raw_preview: String::new(),
        sensitivity: SensitivityLevel::Unspecified,
        sensitivity_kinds: Vec::new(),
        content_redacted: false,
    }
}

fn trust_with_policy(runtime: &ChatRuntime, device: Uuid, policy: fluxy_core::ClipboardPolicy) {
    let mut engine = runtime.engine.lock().unwrap();
    engine.insert_trust(entry(device)).unwrap();
    engine.set_clipboard_policy(&device, policy).unwrap();
}

const KEY_TEXT: &str = "OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz1234";
const KEY_MASKED: &str = "OPENAI_API_KEY=sk-••••••1234";

fn sensitive_offer(content_redacted: bool, raw_preview: Option<&str>) -> IncomingClipboardOffer {
    IncomingClipboardOffer {
        offer_id: Uuid::now_v7(),
        size_bytes: KEY_TEXT.len() as u64,
        digest: *blake3::hash(KEY_TEXT.as_bytes()).as_bytes(),
        preview: KEY_MASKED.to_string(),
        ttl_ms: 120_000,
        origin_id: None,
        raw_preview: raw_preview.unwrap_or_default().to_string(),
        sensitivity: SensitivityLevel::Secret,
        sensitivity_kinds: vec![SensitivityKind::ApiKey],
        content_redacted,
    }
}

#[test]
fn old_sender_preview_is_classified_locally_and_masked_for_display() {
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);
    let mut events = runtime.hub.subscribe();

    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, offer(KEY_TEXT, None))
            .unwrap()
            .is_none(),
        "Ask waits for the user"
    );
    let share = runtime.clipboard.snapshot().shares.remove(0);
    assert_eq!(share.preview, KEY_MASKED);
    assert_eq!(share.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        share.sensitivity_kinds,
        vec![ClipboardSensitivityKind::ApiKey]
    );
    assert!(!share.content_redacted);
    assert!(matches!(
        events.try_recv().map(|envelope| envelope.event),
        Ok(AppEvent::Clipboard {
            data: ClipboardEvent::OfferReceived {
                text_preview,
                raw_preview,
                ..
            }
        }) if text_preview == KEY_MASKED && raw_preview.as_deref() == Some(KEY_TEXT)
    ));
}

#[test]
fn new_metadata_offer_keeps_reveal_preview_and_redacted_offer_hides_it() {
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);

    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, sensitive_offer(false, Some(KEY_TEXT)),)
            .unwrap()
            .is_none()
    );
    let revealed = runtime.clipboard.snapshot().shares.remove(0);
    assert_eq!(revealed.preview, KEY_MASKED);
    assert_eq!(revealed.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(revealed.sensitivity, ClipboardSensitivity::Secret);
    assert!(!revealed.content_redacted);

    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, sensitive_offer(true, Some(KEY_TEXT)),)
            .unwrap()
            .is_none()
    );
    let redacted = runtime.clipboard.snapshot().shares.pop().unwrap();
    assert_eq!(redacted.preview, KEY_MASKED);
    assert!(redacted.raw_preview.is_none());
    assert!(redacted.content_redacted);
}

#[test]
fn sensitivity_policy_follows_the_global_settings_and_defaults() {
    let (_dir, runtime) = runtime();
    assert_eq!(runtime.clipboard_sensitivity_policy(), (true, false));
    {
        let mut engine = runtime.engine.lock().unwrap();
        engine.set_clipboard_detect_sensitive(false).unwrap();
        engine.set_clipboard_redact_sensitive(true).unwrap();
    }
    assert_eq!(runtime.clipboard_sensitivity_policy(), (false, true));
}

#[test]
fn local_detection_off_shows_the_raw_preview_without_a_label() {
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);
    runtime
        .engine
        .lock()
        .unwrap()
        .set_clipboard_detect_sensitive(false)
        .unwrap();

    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, sensitive_offer(false, Some(KEY_TEXT)))
            .unwrap()
            .is_none()
    );
    let raw = runtime.clipboard.snapshot().shares.pop().unwrap();
    assert_eq!(raw.preview, KEY_TEXT);
    assert!(raw.raw_preview.is_none());
    assert_eq!(raw.sensitivity, ClipboardSensitivity::Normal);
    assert!(raw.sensitivity_kinds.is_empty());
    assert!(!raw.content_redacted);

    // A sender that already redacted has no raw preview to show; the local
    // switch cannot undo that, but it does not label the content either.
    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, sensitive_offer(true, Some(KEY_TEXT)))
            .unwrap()
            .is_none()
    );
    let redacted = runtime.clipboard.snapshot().shares.pop().unwrap();
    assert_eq!(redacted.preview, KEY_MASKED);
    assert!(redacted.raw_preview.is_none());
    assert_eq!(redacted.sensitivity, ClipboardSensitivity::Normal);
    assert!(redacted.sensitivity_kinds.is_empty());
    assert!(redacted.content_redacted);
}

#[test]
fn local_detection_on_masks_a_normal_sender_preview() {
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);

    let normal = IncomingClipboardOffer {
        offer_id: Uuid::now_v7(),
        size_bytes: KEY_TEXT.len() as u64,
        digest: *blake3::hash(KEY_TEXT.as_bytes()).as_bytes(),
        preview: KEY_TEXT.to_string(),
        ttl_ms: 120_000,
        origin_id: None,
        raw_preview: String::new(),
        sensitivity: SensitivityLevel::Normal,
        sensitivity_kinds: Vec::new(),
        content_redacted: false,
    };
    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, normal)
            .unwrap()
            .is_none()
    );
    let share = runtime.clipboard.snapshot().shares.pop().unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert_eq!(share.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        share.sensitivity_kinds,
        vec![ClipboardSensitivityKind::ApiKey]
    );
    assert!(!share.content_redacted);
}

#[test]
fn unknown_sensitivity_keeps_the_redaction_flag_and_no_reveal_preview() {
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);
    let mut redacted = sensitive_offer(true, Some(KEY_TEXT));
    redacted.sensitivity = SensitivityLevel::Unspecified;
    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, redacted)
            .unwrap()
            .is_none()
    );
    let share = runtime.clipboard.snapshot().shares.pop().unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert!(share.raw_preview.is_none());
    assert!(share.content_redacted);
}

#[test]
fn policy_rejection_keeps_the_preview_out_of_shares_and_events() {
    let (_dir, runtime) = runtime();
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Reject);
    let mut events = runtime.hub.subscribe();

    let ack = runtime
        .handle_clipboard_offer("Peer", device, offer("secret", None))
        .unwrap()
        .expect("a policy rejection is acknowledged");

    assert!(!ack.accepted);
    assert_eq!(ack.code, "policy_reject");
    assert!(runtime.clipboard.snapshot().shares.is_empty());
    assert!(runtime.clipboard.share(ack.offer_id).is_none());
    assert!(
        events.try_recv().is_err(),
        "a rejected offer must not be surfaced to the UI"
    );
}

#[test]
fn echo_and_duplicate_offers_are_declined_without_keeping_a_preview() {
    // The duplicate setup applies text through the clipboard backend, so use
    // the fake backend: the system clipboard may not exist on CI (or a
    // developer's), and the test must not overwrite it.
    let (_dir, runtime, _backend) = watching_runtime("");
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Auto);

    let local_id = runtime.identity().unwrap().device_id();
    let echo = runtime
        .handle_clipboard_offer("Peer", device, offer("secret", Some(local_id)))
        .unwrap()
        .expect("an echo is acknowledged");
    assert!(!echo.accepted);
    assert_eq!(echo.code, "echo_suppressed");
    assert!(runtime.clipboard.snapshot().shares.is_empty());

    let text = "already here";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    let first = Uuid::now_v7();
    runtime.clipboard.receive_offer(
        device,
        first,
        text.len() as u64,
        digest,
        text.into(),
        120_000,
    );
    runtime.clipboard.accept(device, first).unwrap();
    let (_, ack) = runtime
        .clipboard
        .apply_text(device, first, text.into(), digest);
    assert!(ack.applied);

    let duplicate = runtime
        .handle_clipboard_offer("Peer", device, offer(text, None))
        .unwrap()
        .expect("a duplicate is acknowledged");
    assert!(!duplicate.accepted);
    assert_eq!(duplicate.code, "duplicate_content");
    assert_eq!(
        runtime.clipboard.snapshot().shares.len(),
        1,
        "the duplicate must not add a share carrying its preview"
    );
}

#[test]
fn ask_policy_still_surfaces_the_preview_for_the_user_to_decide() {
    let (_dir, runtime) = runtime();
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Ask);
    let mut events = runtime.hub.subscribe();

    assert!(
        runtime
            .handle_clipboard_offer("Peer", device, offer("secret", None))
            .unwrap()
            .is_none(),
        "Ask waits for the user and sends no acknowledgement yet"
    );

    let shares = runtime.clipboard.snapshot().shares;
    assert_eq!(shares.len(), 1);
    assert_eq!(shares[0].preview, "secret");
    assert!(matches!(
        events.try_recv().map(|envelope| envelope.event),
        Ok(AppEvent::Clipboard {
            data: ClipboardEvent::OfferReceived { .. }
        })
    ));
    runtime
        .clipboard
        .accept(device, Uuid::parse_str(&shares[0].offer_id).unwrap())
        .expect("the offer stays pending until the user answers");
}

#[test]
fn auto_policy_accepts_and_still_keeps_the_offer_for_the_share_history() {
    let (_dir, runtime) = runtime();
    let device = Uuid::now_v7();
    trust_with_policy(&runtime, device, fluxy_core::ClipboardPolicy::Auto);
    let mut events = runtime.hub.subscribe();

    let ack = runtime
        .handle_clipboard_offer("Peer", device, offer("secret", None))
        .unwrap()
        .expect("auto-accept acknowledges the offer");

    assert!(ack.accepted);
    assert!(!ack.applied);
    let share = runtime.clipboard.share(ack.offer_id).unwrap();
    assert_eq!(share.state, crate::contract::ClipboardShareState::Accepted);
    assert_eq!(share.preview, "secret");
    assert!(matches!(
        events.try_recv().map(|envelope| envelope.event),
        Ok(AppEvent::Clipboard {
            data: ClipboardEvent::OfferReceived { .. }
        })
    ));
    assert!(matches!(
        events.try_recv().map(|envelope| envelope.event),
        Ok(AppEvent::Clipboard {
            data: ClipboardEvent::Accepted { .. }
        })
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

#[test]
fn a_watch_tick_carries_the_source_mark_from_the_same_read() {
    let (_dir, runtime, backend) = watching_runtime("");
    backend.set("hunter2");
    backend.set_mark(ClipboardSourceMark::KdePasswordManagerHint);
    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, None, start)
            .is_none()
    );
    let candidate = runtime
        .clipboard_watch_tick(
            &mut watcher,
            &mut cache,
            None,
            start + Duration::from_secs(1),
        )
        .expect("stable local text should be offered");
    assert_eq!(candidate.text, "hunter2");
    assert_eq!(
        candidate.source_mark,
        ClipboardSourceMark::KdePasswordManagerHint
    );
}

#[test]
fn an_unchanged_token_tick_keeps_the_cached_source_mark() {
    let (_dir, runtime, backend) = watching_runtime("");
    backend.set("hunter2");
    backend.set_mark(ClipboardSourceMark::AndroidSensitive);
    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    let start = Instant::now();
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, Some(4), start)
            .is_none()
    );
    // Change the marker behind the token's back: the unchanged token must
    // reuse the mark captured with the text it cached.
    backend.set_mark(ClipboardSourceMark::None);
    let candidate = runtime
        .clipboard_watch_tick(
            &mut watcher,
            &mut cache,
            Some(4),
            start + Duration::from_secs(1),
        )
        .expect("debounced text should be offered from the token cache");
    assert_eq!(candidate.text, "hunter2");
    assert_eq!(candidate.source_mark, ClipboardSourceMark::AndroidSensitive);
}

#[test]
fn network_reset_keeps_manual_marks_but_session_reset_clears_them() {
    let (_dir, runtime, backend) = watching_runtime("hunter2");
    backend.set("hunter2");
    runtime
        .mark_clipboard_current(ClipboardManualMark::Sensitive)
        .unwrap();
    let device = Uuid::now_v7();
    let before = runtime
        .clipboard
        .begin_outgoing_with_policy(device, "hunter2".into(), 1024, true, false)
        .unwrap();
    assert_eq!(before.preview, "[••••••••]");
    // A listener rebind / network selection change is not a session end.
    runtime.reset_connections();
    let after_network = runtime
        .clipboard
        .begin_outgoing_with_policy(device, "hunter2".into(), 1024, true, false)
        .unwrap();
    assert_eq!(after_network.preview, "[••••••••]");
    // Identity rotation ends the session and drops the in-memory mark.
    runtime.reset();
    let after_session = runtime
        .clipboard
        .begin_outgoing_with_policy(device, "hunter2".into(), 1024, true, false)
        .unwrap();
    assert_eq!(after_session.preview, "hunter2");
}

#[test]
fn marking_a_share_emits_an_updated_event() {
    let (_dir, runtime) = runtime();
    let peer = Uuid::now_v7();
    let draft = runtime
        .clipboard
        .begin_outgoing(peer, "plain words".into())
        .unwrap();
    let mut events = runtime.hub.subscribe();
    let marked = runtime
        .mark_clipboard_share(&draft.offer_id.to_string(), ClipboardManualMark::Sensitive)
        .unwrap();
    assert_eq!(marked.preview, "[••••••••]");
    match events.try_recv().map(|envelope| envelope.event) {
        Ok(AppEvent::Clipboard {
            data: ClipboardEvent::Updated { share },
        }) => {
            assert_eq!(share.offer_id, draft.offer_id.to_string());
            assert_eq!(share.preview, "[••••••••]");
            assert_eq!(share.raw_preview.as_deref(), Some("plain words"));
        }
        other => panic!("expected clipboard update event, got {other:?}"),
    }
}

#[test]
fn cached_watcher_tick_during_a_delayed_rule_copy_keeps_the_export_suppressed() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let engine = Engine::load(paths).unwrap();
    let backend = DelayedClipboard::new("old clipboard contents");
    let runtime = ChatRuntime::with_clipboard(
        Arc::new(Mutex::new(engine)),
        Arc::new(EventHub::new()),
        Arc::new(Notifier::default()),
        backend.clone(),
    );
    let json = r#"{"version":1,"rules":[{"name":"Project","pattern":"PRJ-[0-9]{4}"}]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();

    let mut watcher = ClipboardWatcher::new();
    let mut cache = ClipboardWatchCache::default();
    watcher.prime("old clipboard contents");
    let start = Instant::now();
    // Cache the previous token/text; it is already "seen" so it is not offered.
    assert!(
        runtime
            .clipboard_watch_tick(&mut watcher, &mut cache, Some(7), start)
            .is_none()
    );

    let copy_runtime = runtime.clone();
    let copy = std::thread::spawn(move || copy_runtime.copy_clipboard_text(json));
    backend.wait_started();
    // The export Copy has recorded its pending digest and is blocked in the
    // backend write. A 300 ms tick reuses the cached old clipboard value and
    // must not clear the pending export guard.
    assert!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                Some(7),
                start + Duration::from_millis(300)
            )
            .is_none()
    );

    backend.allow_write();
    copy.join().unwrap().unwrap();
    // The write has landed. Ticks over the next debounce window must still
    // suppress the export.
    assert!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                Some(8),
                start + Duration::from_millis(600)
            )
            .is_none()
    );
    assert!(
        runtime
            .clipboard_watch_tick(
                &mut watcher,
                &mut cache,
                Some(8),
                start + Duration::from_secs(2)
            )
            .is_none()
    );
    assert!(runtime.clipboard.is_self_written_current(&digest));
}
