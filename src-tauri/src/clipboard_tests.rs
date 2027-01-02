use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct FakeClipboard {
    text: Mutex<String>,
    writes: AtomicUsize,
    fail_message: Mutex<Option<String>>,
}

impl FakeClipboard {
    fn new() -> Self {
        Self {
            text: Mutex::new(String::new()),
            writes: AtomicUsize::new(0),
            fail_message: Mutex::new(None),
        }
    }

    fn fail_writes(&self, fail: bool) {
        *self.fail_message.lock().unwrap() = if fail {
            Some("clipboard operation timed out".into())
        } else {
            None
        };
    }

    fn fail_with(&self, message: &str) {
        *self.fail_message.lock().unwrap() = Some(message.to_string());
    }
}

impl TextClipboard for FakeClipboard {
    fn read_text(&self) -> Result<String, String> {
        Ok(self.text.lock().unwrap().clone())
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        if let Some(message) = self.fail_message.lock().unwrap().clone() {
            return Err(message);
        }
        *self.text.lock().unwrap() = text.to_string();
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn fixture() -> (Arc<FakeClipboard>, ClipboardState) {
    let clipboard = Arc::new(FakeClipboard::new());
    let state = ClipboardState::new(clipboard.clone());
    (clipboard, state)
}

#[test]
fn a_negotiated_clipboard_limit_rejects_text_larger_than_the_peer_allows() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let error = state
        .begin_outgoing_with_limit(device, "four".into(), 3)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_too_large");
    let draft = state
        .begin_outgoing_with_limit(device, "abc".into(), 3)
        .unwrap();
    assert_eq!(draft.size_bytes, 3);
}

#[test]
fn chat_local_writes_are_marked_recent_so_the_watcher_cannot_echo_them() {
    let (backend, state) = fixture();
    state.write_local("private chat text").unwrap();
    assert_eq!(backend.read_text().unwrap(), "private chat text");
    let digest = *blake3::hash(b"private chat text").as_bytes();
    assert!(state.is_recent_applied(&digest));
    let mut watcher = ClipboardWatcher::new();
    let recent = |digest: &[u8; 32]| state.is_recent_applied(digest);
    let now = Instant::now();
    assert!(watcher.poll("private chat text", now, &recent).is_none());
    assert!(
        watcher
            .poll("private chat text", now + CLIPBOARD_DEBOUNCE * 10, &recent)
            .is_none()
    );
}

#[test]
fn queued_chat_local_write_also_claims_the_recent_digest() {
    let (backend, state) = fixture();
    state.write_local_nowait("queued chat text").unwrap();
    assert_eq!(backend.read_text().unwrap(), "queued chat text");
    assert!(state.is_recent_applied(blake3::hash(b"queued chat text").as_bytes()));
}

#[test]
fn the_watcher_sends_only_after_the_value_has_been_stable() {
    let mut watcher = ClipboardWatcher::new();
    let none = |_: &[u8; 32]| false;
    let start = Instant::now();
    // First sighting only records the candidate.
    assert!(watcher.poll("hello", start, &none).is_none());
    // A different value restarts the debounce window.
    assert!(
        watcher
            .poll("hello!", start + CLIPBOARD_DEBOUNCE, &none)
            .is_none()
    );
    assert!(
        watcher
            .poll("hello!", start + CLIPBOARD_DEBOUNCE * 2, &none)
            .is_some()
    );
}

#[test]
fn the_watcher_never_sends_the_same_content_twice() {
    let mut watcher = ClipboardWatcher::new();
    let none = |_: &[u8; 32]| false;
    let start = Instant::now();
    assert!(watcher.poll("hello", start, &none).is_none());
    assert!(
        watcher
            .poll("hello", start + CLIPBOARD_DEBOUNCE, &none)
            .is_some()
    );
    // The same text stays quiet even after a long time.
    assert!(
        watcher
            .poll("hello", start + CLIPBOARD_DEBOUNCE * 10, &none)
            .is_none()
    );
    // New content is a new candidate.
    assert!(
        watcher
            .poll("world", start + CLIPBOARD_DEBOUNCE * 11, &none)
            .is_none()
    );
    assert!(
        watcher
            .poll("world", start + CLIPBOARD_DEBOUNCE * 12, &none)
            .is_some()
    );
}

#[test]
fn received_content_is_never_sent_back() {
    let mut watcher = ClipboardWatcher::new();
    let applied = *blake3::hash(b"from the peer").as_bytes();
    let recent = move |digest: &[u8; 32]| *digest == applied;
    let start = Instant::now();
    // The text is stable for a long time, so only the echo rule can stop it.
    assert!(watcher.poll("from the peer", start, &recent).is_none());
    assert!(
        watcher
            .poll("from the peer", start + CLIPBOARD_DEBOUNCE, &recent)
            .is_none()
    );
    assert!(
        watcher
            .poll("from the peer", start + CLIPBOARD_DEBOUNCE * 5, &recent)
            .is_none()
    );
    // Local content is unaffected by the ring.
    assert!(watcher.poll("typed here", start, &recent).is_none());
    assert!(
        watcher
            .poll("typed here", start + CLIPBOARD_DEBOUNCE, &recent)
            .is_some()
    );
}

#[test]
fn enabling_the_watcher_does_not_send_what_is_already_on_the_clipboard() {
    let mut watcher = ClipboardWatcher::new();
    let none = |_: &[u8; 32]| false;
    let start = Instant::now();
    // The switch is turned on while a password is on the clipboard.
    watcher.prime("correct horse battery staple");
    assert!(
        watcher
            .poll("correct horse battery staple", start, &none)
            .is_none()
    );
    assert!(
        watcher
            .poll(
                "correct horse battery staple",
                start + CLIPBOARD_DEBOUNCE * 10,
                &none
            )
            .is_none()
    );
    // What the user copies next is still sent.
    assert!(watcher.poll("next", start, &none).is_none());
    assert!(
        watcher
            .poll("next", start + CLIPBOARD_DEBOUNCE, &none)
            .is_some()
    );
}

#[test]
fn the_watcher_ignores_empty_and_oversized_content() {
    let mut watcher = ClipboardWatcher::new();
    let none = |_: &[u8; 32]| false;
    let start = Instant::now();
    assert!(watcher.poll("", start, &none).is_none());
    assert!(
        watcher
            .poll("", start + CLIPBOARD_DEBOUNCE, &none)
            .is_none()
    );
    let huge = "x".repeat(fluxy_net::MAX_CLIPBOARD_BYTES + 1);
    assert!(watcher.poll(&huge, start, &none).is_none());
    assert!(
        watcher
            .poll(&huge, start + CLIPBOARD_DEBOUNCE, &none)
            .is_none()
    );
    // Turning the switch off and on again starts from a fresh observation.
    assert!(watcher.poll("fresh", start, &none).is_none());
    watcher.reset();
    assert!(
        watcher
            .poll("fresh", start + CLIPBOARD_DEBOUNCE, &none)
            .is_none()
    );
    assert!(
        watcher
            .poll("fresh", start + CLIPBOARD_DEBOUNCE * 2, &none)
            .is_some()
    );
}

#[test]
fn a_counterless_tick_reuses_the_digest_of_unchanged_text() {
    let mut cache = ClipboardWatchCache::default();
    // No counter: the text comparison is what avoids the hash.
    assert!(cache.digest_if_unchanged("hello").is_none());
    cache.record(None, [1; 32], "hello", ClipboardSourceMark::None);
    assert_eq!(cache.digest_if_unchanged("hello"), Some([1; 32]));
    assert!(cache.digest_if_unchanged("world").is_none());
}

#[test]
fn an_unchanged_token_reuses_the_last_read() {
    let mut cache = ClipboardWatchCache::default();
    // Nothing has been read yet, so the first tick has to read.
    assert!(cache.reusable(Some(7)).is_none());

    cache.record(Some(7), [1; 32], "hello", ClipboardSourceMark::None);
    assert_eq!(
        cache.reusable(Some(7)),
        Some(([1; 32], "hello", ClipboardSourceMark::None))
    );
    // A changed counter forces a read, and so does resetting the cache
    // when the switch is turned off.
    assert!(cache.reusable(Some(8)).is_none());
    cache.reset();
    assert!(cache.reusable(Some(7)).is_none());

    // Platforms without a counter return None on every tick.
    cache.record(Some(7), [1; 32], "hello", ClipboardSourceMark::None);
    assert!(cache.reusable(None).is_none());
}

#[test]
fn outgoing_offer_waits_for_acceptance_before_text() {
    let (_, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state.begin_outgoing(device, "hello".into()).unwrap();
    assert_eq!(
        state.share(draft.offer_id).unwrap().state,
        ClipboardShareState::Offered
    );

    let (events, follow_up) = state.receive_ack(
        device,
        draft.offer_id,
        true,
        false,
        String::new(),
        String::new(),
    );
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::Accepted { .. }]
    ));
    match follow_up {
        Some(ClipboardFollowUp::SendText { text, digest, .. }) => {
            assert_eq!(text, "hello");
            assert_eq!(digest, draft.digest);
        }
        other => panic!("expected text follow up, got {other:?}"),
    }

    let (events, follow_up) = state.receive_ack(
        device,
        draft.offer_id,
        true,
        true,
        String::new(),
        String::new(),
    );
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::Applied { .. }]
    ));
    assert!(follow_up.is_none());
    assert_eq!(
        state.share(draft.offer_id).unwrap().state,
        ClipboardShareState::Applied
    );
}

#[test]
fn incoming_text_is_not_written_before_acceptance() {
    let (clipboard, state) = fixture();
    let device = Uuid::now_v7();
    let digest = *blake3::hash(b"secret").as_bytes();
    let offers = state.receive_offer(device, Uuid::now_v7(), 6, digest, "secret".into(), 120_000);
    let offer_id = match offers.as_slice() {
        [ClipboardEvent::OfferReceived { offer_id, .. }] => Uuid::parse_str(offer_id).unwrap(),
        other => panic!("expected offer event, got {other:?}"),
    };
    let (_, ack) = state.apply_text(device, offer_id, "secret".into(), digest);
    assert_eq!(ack.code, "offer_not_accepted");
    assert_eq!(clipboard.writes.load(Ordering::SeqCst), 0);
    assert!(clipboard.read_text().unwrap().is_empty());
}

#[test]
fn accepted_text_is_verified_and_written_exactly_once() {
    let (clipboard, state) = fixture();
    let device = Uuid::now_v7();
    let text = "line one\nline two";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    let offer_id = Uuid::now_v7();
    state.receive_offer(
        device,
        offer_id,
        text.len() as u64,
        digest,
        text.into(),
        120_000,
    );
    let (ack, _) = state.accept(device, offer_id).unwrap();
    assert!(ack.accepted);

    let (events, ack) = state.apply_text(device, offer_id, text.into(), digest);
    assert!(ack.applied);
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::Applied { .. }]
    ));
    assert_eq!(clipboard.read_text().unwrap(), text);
    assert_eq!(clipboard.writes.load(Ordering::SeqCst), 1);
    assert_eq!(
        state.share(offer_id).unwrap().state,
        ClipboardShareState::Applied
    );
}

#[test]
fn applied_content_is_not_written_twice_or_sent_back() {
    let (clipboard, state) = fixture();
    let device = Uuid::now_v7();
    let text = "loop guard";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    let first = Uuid::now_v7();
    state.receive_offer(
        device,
        first,
        text.len() as u64,
        digest,
        text.into(),
        120_000,
    );
    state.accept(device, first).unwrap();
    let (_, ack) = state.apply_text(device, first, text.into(), digest);
    assert!(ack.applied);
    assert!(state.is_recent_applied(&digest));

    let second = Uuid::now_v7();
    state.receive_offer(
        device,
        second,
        text.len() as u64,
        digest,
        text.into(),
        120_000,
    );
    state.accept(device, second).unwrap();
    let (events, ack) = state.apply_text(device, second, text.into(), digest);
    assert!(!ack.applied);
    assert_eq!(ack.code, "duplicate_content");
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::ApplyFailed { .. }]
    ));
    assert_eq!(clipboard.writes.load(Ordering::SeqCst), 1);

    let error = state.begin_outgoing(device, text.into()).unwrap_err();
    assert_eq!(error.code, "clipboard_duplicate");
    assert!(state.begin_outgoing(device, "fresh text".into()).is_ok());
}

#[test]
fn digest_mismatch_never_writes() {
    let (clipboard, state) = fixture();
    let device = Uuid::now_v7();
    let text = "expected";
    let digest = *blake3::hash(text.as_bytes()).as_bytes();
    let offer_id = Uuid::now_v7();
    state.receive_offer(
        device,
        offer_id,
        text.len() as u64,
        digest,
        "expected".into(),
        120_000,
    );
    state.accept(device, offer_id).unwrap();

    let (events, ack) = state.apply_text(device, offer_id, "tampered".into(), digest);
    assert!(!ack.applied);
    assert_eq!(ack.code, "digest_mismatch");
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::ApplyFailed { .. }]
    ));
    assert_eq!(clipboard.writes.load(Ordering::SeqCst), 0);
}

#[test]
fn rejection_sends_decline_and_keeps_clipboard_untouched() {
    let (clipboard, state) = fixture();
    let device = Uuid::now_v7();
    let offer_id = Uuid::now_v7();
    state.receive_offer(
        device,
        offer_id,
        4,
        *blake3::hash(b"nope").as_bytes(),
        "nope".into(),
        120_000,
    );
    let (ack, event) = state.reject(device, offer_id).unwrap();
    assert!(!ack.accepted);
    assert!(matches!(event, ClipboardEvent::Rejected { .. }));
    assert_eq!(clipboard.writes.load(Ordering::SeqCst), 0);
    assert_eq!(
        state.share(offer_id).unwrap().state,
        ClipboardShareState::Rejected
    );
}

#[test]
fn oversized_offer_is_ignored() {
    let (_, state) = fixture();
    let events = state.receive_offer(
        Uuid::now_v7(),
        Uuid::now_v7(),
        (fluxy_net::MAX_CLIPBOARD_BYTES + 1) as u64,
        [0u8; 32],
        "too big".into(),
        120_000,
    );
    assert!(events.is_empty());
    assert!(state.snapshot().shares.is_empty());
}

#[test]
fn revoke_drops_the_peer_share() {
    let (_, state) = fixture();
    let device = Uuid::now_v7();
    let offer_id = Uuid::now_v7();
    state.receive_offer(
        device,
        offer_id,
        2,
        *blake3::hash(b"hi").as_bytes(),
        "hi".into(),
        120_000,
    );
    state.revoke(device);
    assert!(state.share(offer_id).is_none());
}

const KEY_TEXT: &str = "OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz1234";
const KEY_MASKED: &str = "OPENAI_API_KEY=sk-••••••1234";

#[test]
fn sensitive_preview_is_masked_and_raw_preview_is_kept_for_reveal() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(
            device,
            KEY_TEXT.into(),
            fluxy_net::MAX_CLIPBOARD_BYTES,
            true,
            false,
        )
        .unwrap();
    assert_eq!(draft.preview, KEY_MASKED);
    assert_eq!(draft.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(draft.sensitivity, SensitivityLevel::Secret);
    assert_eq!(draft.sensitivity_kinds, vec![SensitivityKind::ApiKey]);
    assert!(!draft.content_redacted);
    assert_eq!(draft.size_bytes, KEY_TEXT.len() as u64);
    assert_eq!(draft.digest, *blake3::hash(KEY_TEXT.as_bytes()).as_bytes());

    let share = state.share(draft.offer_id).unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert_eq!(share.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        share.sensitivity_kinds,
        vec![ClipboardSensitivityKind::ApiKey]
    );
    assert!(!share.content_redacted);
    assert!(!share.preview.contains("abcdefghijklmnopqrstuvwxyz"));
}

#[test]
fn redacted_payload_is_masked_and_keeps_no_raw_preview() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(
            device,
            KEY_TEXT.into(),
            fluxy_net::MAX_CLIPBOARD_BYTES,
            true,
            true,
        )
        .unwrap();
    assert_eq!(draft.preview, KEY_MASKED);
    assert!(draft.raw_preview.is_none());
    assert!(draft.content_redacted);
    assert_eq!(draft.size_bytes, KEY_MASKED.len() as u64);
    assert_eq!(
        draft.digest,
        *blake3::hash(KEY_MASKED.as_bytes()).as_bytes()
    );

    let share = state.share(draft.offer_id).unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert!(share.raw_preview.is_none());
    assert!(share.content_redacted);

    let (_, follow_up) = state.receive_ack(
        device,
        draft.offer_id,
        true,
        false,
        String::new(),
        String::new(),
    );
    match follow_up {
        Some(ClipboardFollowUp::SendText { text, digest, .. }) => {
            assert_eq!(text, KEY_MASKED);
            assert_eq!(digest, *blake3::hash(KEY_MASKED.as_bytes()).as_bytes());
            assert!(!text.contains("abcdefghijklmnopqrstuvwxyz"));
        }
        other => panic!("expected the masked text follow-up, got {other:?}"),
    }
}

#[test]
fn detection_off_leaves_text_and_preview_untouched() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    // Even with the redaction switch on, turning detection off means no
    // classification, no masking and no redaction.
    let draft = state
        .begin_outgoing_with_policy(
            device,
            KEY_TEXT.into(),
            fluxy_net::MAX_CLIPBOARD_BYTES,
            false,
            true,
        )
        .unwrap();
    assert_eq!(draft.preview, KEY_TEXT);
    assert!(draft.raw_preview.is_none());
    assert!(!draft.content_redacted);
    assert_eq!(draft.sensitivity, SensitivityLevel::Normal);
    assert!(draft.sensitivity_kinds.is_empty());
    assert_eq!(draft.size_bytes, KEY_TEXT.len() as u64);
    let share = state.share(draft.offer_id).unwrap();
    assert_eq!(share.sensitivity, ClipboardSensitivity::Normal);
    assert!(share.sensitivity_kinds.is_empty());
    assert!(!share.content_redacted);
    assert_eq!(share.preview, KEY_TEXT);
}

#[test]
fn incoming_metadata_is_stored_and_raw_preview_is_sanitized() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let offer_id = Uuid::now_v7();
    let digest = *blake3::hash(KEY_TEXT.as_bytes()).as_bytes();
    let events = state.receive_offer_with_meta(
        device,
        IncomingOffer {
            offer_id,
            size_bytes: KEY_TEXT.len() as u64,
            digest,
            preview: KEY_MASKED.into(),
            ttl_ms: 120_000,
            meta: IncomingOfferMeta {
                sensitivity: SensitivityLevel::Secret,
                sensitivity_kinds: vec![SensitivityKind::ApiKey],
                raw_preview: Some(KEY_TEXT.into()),
                content_redacted: false,
            },
        },
    );
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::OfferReceived {
            text_preview,
            raw_preview,
            sensitivity,
            sensitivity_kinds,
            content_redacted,
            ..
        }] if text_preview == KEY_MASKED
            && raw_preview.as_deref() == Some(KEY_TEXT)
            && *sensitivity == ClipboardSensitivity::Secret
            && sensitivity_kinds == &vec![ClipboardSensitivityKind::ApiKey]
            && !*content_redacted
    ));
    let share = state.share(offer_id).unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert_eq!(share.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        share.sensitivity_kinds,
        vec![ClipboardSensitivityKind::ApiKey]
    );
    assert!(!share.content_redacted);

    // A redacted offer must never expose a raw preview, even if a sender (or
    // a test) puts one on the wire.
    let masked_offer = Uuid::now_v7();
    let masked_text = "[••••••••]";
    let masked_digest = *blake3::hash(masked_text.as_bytes()).as_bytes();
    state.receive_offer_with_meta(
        device,
        IncomingOffer {
            offer_id: masked_offer,
            size_bytes: masked_text.len() as u64,
            digest: masked_digest,
            preview: masked_text.into(),
            ttl_ms: 120_000,
            meta: IncomingOfferMeta {
                sensitivity: SensitivityLevel::Secret,
                sensitivity_kinds: vec![SensitivityKind::Password],
                raw_preview: Some("secret".into()),
                content_redacted: true,
            },
        },
    );
    let redacted = state.share(masked_offer).unwrap();
    assert!(redacted.raw_preview.is_none());
    assert!(redacted.content_redacted);
    assert_eq!(redacted.preview, masked_text);
}

#[test]
fn legacy_preview_from_old_sender_is_classified_and_masked_locally() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let offer_id = Uuid::now_v7();
    let digest = *blake3::hash(KEY_TEXT.as_bytes()).as_bytes();
    let events = state.receive_offer(
        device,
        offer_id,
        KEY_TEXT.len() as u64,
        digest,
        KEY_TEXT.into(),
        120_000,
    );
    let share = state.share(offer_id).unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert_eq!(share.raw_preview.as_deref(), Some(KEY_TEXT));
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        share.sensitivity_kinds,
        vec![ClipboardSensitivityKind::ApiKey]
    );
    assert!(!share.content_redacted);
    assert!(matches!(
        events.as_slice(),
        [ClipboardEvent::OfferReceived {
            text_preview,
            raw_preview,
            ..
        }] if text_preview == KEY_MASKED && raw_preview.as_deref() == Some(KEY_TEXT)
    ));
}

#[test]
fn redaction_that_expands_past_the_limit_is_rejected_before_pending_state() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let text = "otp 123456";
    // The original text is 10 bytes (under the 16-byte limit), but the OTP
    // mask expands it past the limit.
    let error = state
        .begin_outgoing_with_policy(device, text.into(), 16, true, true)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_too_large");
    assert!(state.snapshot().shares.is_empty());
    // Without redaction the original still fits.
    assert!(
        state
            .begin_outgoing_with_policy(device, text.into(), 16, true, false)
            .is_ok()
    );
}

// ---------------------------------------------------------------------------
// Platform source markers, manual marks, and share overrides
// ---------------------------------------------------------------------------

#[test]
fn a_source_mark_hides_plain_text_as_a_password() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_source_mark(
            device,
            "hunter2".into(),
            1024,
            true,
            false,
            ClipboardSourceMark::KdePasswordManagerHint,
        )
        .unwrap();
    assert_eq!(draft.preview, "[••••••••]");
    assert_eq!(draft.raw_preview.as_deref(), Some("hunter2"));
    assert_eq!(draft.sensitivity, SensitivityLevel::Secret);
    assert_eq!(draft.sensitivity_kinds, vec![SensitivityKind::Password]);
    assert_eq!(draft.view.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        draft.view.sensitivity_kinds,
        vec![ClipboardSensitivityKind::Password]
    );
    assert!(!draft.content_redacted);
    let provenance = state.share_provenance(draft.offer_id);
    assert_eq!(
        provenance.source_mark,
        ClipboardSourceMark::KdePasswordManagerHint
    );
    assert_eq!(provenance.manual_mark, None);
}

#[test]
fn a_source_mark_with_redaction_replaces_the_payload_and_withholds_raw_preview() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_source_mark(
            device,
            "hunter2".into(),
            1024,
            true,
            true,
            ClipboardSourceMark::WindowsExcluded,
        )
        .unwrap();
    assert_eq!(draft.preview, "[••••••••]");
    assert_eq!(draft.raw_preview, None);
    assert!(draft.content_redacted);
    assert_eq!(
        state
            .outgoing
            .lock()
            .unwrap()
            .get(&draft.offer_id)
            .map(|pending| pending.text.as_str()),
        Some("[••••••••]")
    );
}

#[test]
fn a_source_mark_is_ignored_when_detection_is_off() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_source_mark(
            device,
            "hunter2".into(),
            1024,
            false,
            true,
            ClipboardSourceMark::MacConcealedType,
        )
        .unwrap();
    assert_eq!(draft.preview, "hunter2");
    assert_eq!(draft.raw_preview, None);
    assert_eq!(draft.sensitivity, SensitivityLevel::Normal);
    assert!(!draft.content_redacted);
}

#[test]
fn marking_the_current_clipboard_sensitive_forces_whole_text_masking() {
    let (backend, state) = fixture();
    *backend.text.lock().unwrap() = "hunter2".into();
    state
        .mark_current_clipboard(ClipboardManualMark::Sensitive)
        .unwrap();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(device, "hunter2".into(), 1024, true, false)
        .unwrap();
    assert_eq!(draft.preview, "[••••••••]");
    assert_eq!(draft.raw_preview.as_deref(), Some("hunter2"));
    assert_eq!(draft.sensitivity_kinds, vec![SensitivityKind::Custom]);
    assert_eq!(
        state.share_provenance(draft.offer_id).manual_mark,
        Some(ClipboardManualMark::Sensitive)
    );
}

#[test]
fn marking_the_current_clipboard_not_sensitive_overrides_detection_and_source() {
    let (backend, state) = fixture();
    *backend.text.lock().unwrap() = KEY_TEXT.into();
    state
        .mark_current_clipboard(ClipboardManualMark::NotSensitive)
        .unwrap();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_source_mark(
            device,
            KEY_TEXT.into(),
            1024,
            true,
            true,
            ClipboardSourceMark::KdePasswordManagerHint,
        )
        .unwrap();
    assert_eq!(draft.preview, KEY_TEXT);
    assert_eq!(draft.raw_preview, None);
    assert_eq!(draft.sensitivity, SensitivityLevel::Normal);
    assert!(draft.sensitivity_kinds.is_empty());
    assert!(!draft.content_redacted);
    let provenance = state.share_provenance(draft.offer_id);
    assert_eq!(
        provenance.source_mark,
        ClipboardSourceMark::KdePasswordManagerHint
    );
    assert_eq!(
        provenance.manual_mark,
        Some(ClipboardManualMark::NotSensitive)
    );
    assert_eq!(
        state
            .outgoing
            .lock()
            .unwrap()
            .get(&draft.offer_id)
            .map(|pending| pending.text.as_str()),
        Some(KEY_TEXT)
    );
    // The mark is keyed by the exact text, so other values keep detecting.
    let other = state
        .begin_outgoing_with_policy(device, format!("{KEY_TEXT} tail"), 1024, true, false)
        .unwrap();
    assert_ne!(other.sensitivity, SensitivityLevel::Normal);
}

#[test]
fn marking_the_current_clipboard_with_detection_off_is_refused_by_the_command_gate() {
    // The ClipboardState method itself does not know the setting; the AppState
    // gate is tested in contract_tests. Here an empty clipboard is refused.
    let (_backend, state) = fixture();
    let error = state
        .mark_current_clipboard(ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_empty");
}

#[test]
fn marking_a_share_sensitive_masks_its_preview_and_keeps_raw_for_reveal() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state.begin_outgoing(device, "plain words".into()).unwrap();
    let marked = state
        .mark_share(draft.offer_id, ClipboardManualMark::Sensitive)
        .unwrap();
    assert_eq!(marked.preview, "[••••••••]");
    assert_eq!(marked.raw_preview.as_deref(), Some("plain words"));
    assert_eq!(marked.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        marked.sensitivity_kinds,
        vec![ClipboardSensitivityKind::Custom]
    );
    assert!(!marked.content_redacted);
    assert_eq!(state.share(draft.offer_id).unwrap().preview, "[••••••••]");
    assert_eq!(
        state.share_provenance(draft.offer_id).manual_mark,
        Some(ClipboardManualMark::Sensitive)
    );
}

#[test]
fn marking_a_share_not_sensitive_restores_the_raw_preview_and_clears_kinds() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state.begin_outgoing(device, KEY_TEXT.into()).unwrap();
    assert_ne!(draft.preview, KEY_TEXT);
    assert_eq!(draft.raw_preview.as_deref(), Some(KEY_TEXT));
    let marked = state
        .mark_share(draft.offer_id, ClipboardManualMark::NotSensitive)
        .unwrap();
    assert_eq!(marked.preview, KEY_TEXT);
    assert_eq!(marked.raw_preview, None);
    assert_eq!(marked.sensitivity, ClipboardSensitivity::Normal);
    assert!(marked.sensitivity_kinds.is_empty());
    assert_eq!(
        state.share_provenance(draft.offer_id).manual_mark,
        Some(ClipboardManualMark::NotSensitive)
    );
}

#[test]
fn a_redacted_share_cannot_be_marked_not_sensitive() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(device, KEY_TEXT.into(), 1024, true, true)
        .unwrap();
    assert!(draft.content_redacted);
    let error = state
        .mark_share(draft.offer_id, ClipboardManualMark::NotSensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_mark_redacted");
    let share = state.share(draft.offer_id).unwrap();
    assert_eq!(share.preview, KEY_MASKED);
    assert!(share.content_redacted);
    assert_eq!(share.sensitivity, ClipboardSensitivity::Secret);
}

#[test]
fn marking_an_unknown_share_reports_it_missing() {
    let (_backend, state) = fixture();
    let error = state
        .mark_share(Uuid::now_v7(), ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_share_missing");
    let error = state
        .mark_share_by_id("not-a-uuid", ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_share_missing");
}

#[test]
fn an_unchanged_token_cache_keeps_the_source_mark() {
    let mut cache = ClipboardWatchCache::default();
    cache.record(
        Some(9),
        [3; 32],
        "hunter2",
        ClipboardSourceMark::AndroidSensitive,
    );
    assert_eq!(
        cache.reusable(Some(9)),
        Some(([3; 32], "hunter2", ClipboardSourceMark::AndroidSensitive))
    );
    assert_eq!(cache.digest_if_unchanged("hunter2"), Some([3; 32]));
}

#[test]
fn a_manual_sensitive_mark_with_redaction_masks_the_whole_payload() {
    let (backend, state) = fixture();
    *backend.text.lock().unwrap() = "hunter2".into();
    state
        .mark_current_clipboard(ClipboardManualMark::Sensitive)
        .unwrap();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(device, "hunter2".into(), 1024, true, true)
        .unwrap();
    assert_eq!(draft.preview, "[••••••••]");
    assert_eq!(draft.raw_preview, None);
    assert!(draft.content_redacted);
    assert_eq!(
        state
            .outgoing
            .lock()
            .unwrap()
            .get(&draft.offer_id)
            .map(|pending| pending.text.as_str()),
        Some("[••••••••]")
    );
}

#[test]
fn marking_a_redacted_share_sensitive_hides_its_partial_preview() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(device, KEY_TEXT.into(), 1024, true, true)
        .unwrap();
    assert_eq!(draft.preview, KEY_MASKED);
    let marked = state
        .mark_share(draft.offer_id, ClipboardManualMark::Sensitive)
        .unwrap();
    assert_eq!(marked.preview, "[••••••••]");
    assert_eq!(marked.raw_preview, None);
    assert!(marked.content_redacted);
    assert_eq!(marked.sensitivity, ClipboardSensitivity::Secret);
    assert_eq!(
        marked.sensitivity_kinds,
        vec![ClipboardSensitivityKind::Custom]
    );
}

#[test]
fn manual_marks_are_never_evicted_during_the_session() {
    let (backend, state) = fixture();
    for index in 0..32 {
        *backend.text.lock().unwrap() = format!("unprefixed-secret-{index}");
        state
            .mark_current_clipboard(ClipboardManualMark::Sensitive)
            .unwrap();
    }
    let device = Uuid::now_v7();
    let draft = state
        .begin_outgoing_with_policy(device, "unprefixed-secret-0".into(), 1024, true, false)
        .unwrap();
    assert_eq!(draft.preview, "[••••••••]");
}

#[cfg(not(target_os = "android"))]
#[test]
fn a_desktop_read_is_stable_only_across_one_clipboard_version() {
    let marked = ClipboardSourceMark::KdePasswordManagerHint;
    let unmarked = ClipboardSourceMark::None;
    assert!(read_was_stable(Some(1), Some(1), None, unmarked, "a", None));
    assert!(!read_was_stable(
        Some(1),
        Some(2),
        None,
        unmarked,
        "a",
        None
    ));
    assert!(read_was_stable(
        None,
        None,
        Some(marked),
        marked,
        "a",
        Some("a")
    ));
    assert!(!read_was_stable(
        None,
        None,
        Some(marked),
        marked,
        "a",
        Some("b")
    ));
    assert!(!read_was_stable(
        None,
        None,
        Some(marked),
        marked,
        "a",
        None
    ));
    // Identical text supplied first by a marked owner and then by an unmarked
    // one must not be accepted just because the text reread matches.
    assert!(!read_was_stable(
        None,
        None,
        Some(marked),
        unmarked,
        "same text",
        Some("same text")
    ));
    assert!(!read_was_stable(
        None,
        None,
        Some(unmarked),
        marked,
        "same text",
        Some("same text")
    ));
    // A counter on one side only falls back to the text recheck.
    assert!(read_was_stable(
        Some(1),
        None,
        None,
        unmarked,
        "a",
        Some("a")
    ));
    assert!(!read_was_stable(
        Some(1),
        None,
        None,
        unmarked,
        "a",
        Some("b")
    ));
}

#[test]
fn custom_rules_mask_outgoing_and_legacy_previews() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let rules = vec![fluxy_sensitive::CustomRule {
        id: "rule-project".into(),
        name: "Project codes".into(),
        pattern: "PROJ-1234".into(),
        mode: fluxy_sensitive::RuleMatchMode::Keyword,
        case_sensitive: true,
        kind: SensitivityKind::Custom,
        mask: fluxy_sensitive::MaskStyle::KeepEnds { head: 2, tail: 2 },
        enabled: true,
        priority: 10,
    }];
    let text = "tag PROJ-1234 end";
    let draft = state
        .begin_outgoing_with_context(
            device,
            text.into(),
            1024,
            OutgoingPolicy {
                detect: true,
                redact: false,
                high_entropy: false,
                source_mark: ClipboardSourceMark::None,
                rules: &rules,
            },
        )
        .unwrap();
    assert_eq!(draft.preview, "tag PR••••••34 end");
    assert_eq!(draft.raw_preview.as_deref(), Some(text));
    assert_eq!(draft.sensitivity, SensitivityLevel::Secret);
    assert_eq!(draft.sensitivity_kinds, vec![SensitivityKind::Custom]);

    // The old-sender fallback classifies the received preview with the same
    // local rules, so a peer with detection off cannot bypass them.
    let (masked, meta) = IncomingOfferMeta::classify_legacy_preview(text, &rules, false);
    assert_eq!(masked, "tag PR••••••34 end");
    assert_eq!(meta.sensitivity_kinds, vec![SensitivityKind::Custom]);
    assert_eq!(meta.raw_preview.as_deref(), Some(text));

    // Disabled rules are ignored.
    let mut disabled = rules[0].clone();
    disabled.enabled = false;
    let (masked, meta) = IncomingOfferMeta::classify_legacy_preview(text, &[disabled], false);
    assert_eq!(masked, text);
    assert!(meta.raw_preview.is_none());
}

#[test]
fn self_written_rule_copy_survives_expiry_eviction_and_rebind() {
    let (backend, state) = fixture();
    let json = r#"{"version":1,"rules":[{"name":"Project","pattern":"PRJ-[0-9]{4}"}]}"#;
    state.write_local_suppressed(json).unwrap();
    assert_eq!(backend.read_text().unwrap(), json);
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    assert!(!state.is_recent_applied(&digest));
    assert!(state.is_self_written_current(&digest));

    // A deliberate manual share of the copied export is not a duplicate.
    let device = Uuid::now_v7();
    assert!(
        state
            .begin_outgoing_with_policy(device, json.into(), 1024, true, false)
            .is_ok()
    );

    // Emulate TTL expiry and 16-entry eviction in the recent cache, then a
    // listener rebind that clears that cache. Self-written suppression must
    // survive because the export is still on the clipboard.
    for index in 0..20 {
        let newer = *blake3::hash(format!("newer-{index}").as_bytes()).as_bytes();
        state.claim_applied(newer);
        state.complete_applied(newer, true);
    }
    state.reset_connections();
    assert!(!state.is_recent_applied(&digest));
    assert!(state.is_self_written_current(&digest));

    let mut watcher = ClipboardWatcher::new();
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let start = Instant::now();
    assert!(watcher.poll(json, start, &ignored).is_none());
    assert!(
        watcher
            .poll(json, start + Duration::from_secs(3600), &ignored)
            .is_none()
    );

    // One stale observation of another value does not clear the settled guard;
    // seeing it consistently twice does, so a manual copy is ordinary again.
    let other = *blake3::hash(b"other clipboard text").as_bytes();
    assert!(!state.is_self_written_current(&other));
    assert!(state.self_written.lock().unwrap().current.is_some());
    assert!(!state.is_self_written_current(&other));
    assert!(!state.is_self_written_current(&digest));
}

#[test]
fn failed_or_timed_out_writes_keep_self_written_suppression() {
    let (backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    backend.fail_writes(true);
    assert!(state.write_local_suppressed(json).is_err());
    // The failed write may still have reached the clipboard later, so the
    // digest stays suppressed and the watcher never offers it.
    assert!(state.is_self_written_current(&digest));
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();
    assert!(watcher.poll(json, start, &ignored).is_none());
    assert!(
        watcher
            .poll(json, start + CLIPBOARD_DEBOUNCE * 10, &ignored)
            .is_none()
    );

    // A previous self-written value is not exposed when a later write times out.
    backend.fail_writes(false);
    let earlier = "earlier app-written value";
    state.write_local(earlier).unwrap();
    let earlier_digest = *blake3::hash(earlier.as_bytes()).as_bytes();
    backend.fail_writes(true);
    let later = "later write that timed out";
    assert!(state.write_local(later).is_err());
    let later_digest = *blake3::hash(later.as_bytes()).as_bytes();
    assert!(state.is_self_written_current(&earlier_digest));
    assert!(state.is_self_written_current(&later_digest));

    // Plain observed content clears the settled guard after two consecutive
    // mismatches, but a timed-out attempt stays pending and suppressed.
    let other = *blake3::hash(b"typed elsewhere").as_bytes();
    assert!(!state.is_self_written_current(&other));
    assert!(!state.is_self_written_current(&other));
    assert!(!state.is_self_written_current(&earlier_digest));
    assert!(state.is_self_written_current(&later_digest));
}

#[test]
fn a_pre_write_tick_does_not_clear_a_pending_self_written_digest() {
    let (backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    // The write starts while the clipboard still holds old non-app content.
    state.begin_self_written(digest);
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();
    assert!(
        watcher
            .poll("old clipboard contents", start, &ignored)
            .is_none()
    );
    // That mismatched observation must not drop the pending write's guard.
    assert!(
        state
            .self_written
            .lock()
            .unwrap()
            .pending
            .iter()
            .any(|pending| pending.digest == digest)
    );

    // The write now lands; the watcher still never offers it.
    backend.write_text(json).unwrap();
    let seq = state
        .self_written
        .lock()
        .unwrap()
        .pending
        .iter()
        .find(|pending| pending.digest == digest)
        .unwrap()
        .seq;
    state.settle_self_written(seq, digest);
    assert!(state.is_self_written_current(&digest));
    assert!(
        watcher
            .poll(json, start + Duration::from_secs(1), &ignored)
            .is_none()
    );
    assert!(
        watcher
            .poll(json, start + Duration::from_secs(2), &ignored)
            .is_none()
    );
}

#[test]
fn a_stale_pre_write_observation_after_settle_keeps_the_export_guard() {
    let (_backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    state.write_local_suppressed(json).unwrap();

    // A watcher read of the previous clipboard text X, taken before the write
    // landed, is evaluated only after the write has already settled.
    let old = *blake3::hash(b"old clipboard contents").as_bytes();
    assert!(!state.is_self_written_current(&old));
    assert!(state.is_self_written_current(&digest));

    // The next observation sees the real export and keeps the guard.
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();
    assert!(watcher.poll(json, start, &ignored).is_none());
    assert!(
        watcher
            .poll(json, start + CLIPBOARD_DEBOUNCE * 10, &ignored)
            .is_none()
    );
    assert!(state.self_written.lock().unwrap().current.is_some());
}

#[test]
fn moving_to_empty_or_oversized_clipboard_clears_settled_self_written_guard() {
    let (_backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();

    state.write_local_suppressed(json).unwrap();
    assert!(watcher.poll("", start, &ignored).is_none());
    assert!(state.self_written.lock().unwrap().current.is_some());
    assert!(
        watcher
            .poll("", start + Duration::from_secs(1), &ignored)
            .is_none()
    );
    assert!(!state.is_self_written_current(&digest));

    state.write_local_suppressed(json).unwrap();
    let oversized = "x".repeat(fluxy_net::MAX_CLIPBOARD_BYTES + 1);
    assert!(
        watcher
            .poll(&oversized, start + Duration::from_secs(2), &ignored)
            .is_none()
    );
    assert!(state.self_written.lock().unwrap().current.is_some());
    assert!(
        watcher
            .poll(&oversized, start + Duration::from_secs(3), &ignored)
            .is_none()
    );
    assert!(!state.is_self_written_current(&digest));
}

#[test]
fn moving_to_another_self_written_value_releases_the_older_digest() {
    let (backend, state) = fixture();
    let first = r#"{"version":1,"rules":[]}"#;
    let second = "received chat text";
    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();

    state.write_local_suppressed(first).unwrap();
    state.write_local(second).unwrap();
    assert!(watcher.poll(second, start, &ignored).is_none());

    // Once the clipboard moves on to the other self-written value, manually
    // copying the older rule JSON is ordinary input and can be offered.
    backend.write_text(first).unwrap();
    assert!(
        watcher
            .poll(first, start + Duration::from_secs(1), &ignored)
            .is_none()
    );
    assert_eq!(
        watcher.poll(first, start + Duration::from_secs(2), &ignored),
        Some(first.to_string())
    );
}

#[test]
fn many_later_write_attempts_do_not_evict_current_or_pending_guards() {
    let (_backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    state.write_local_suppressed(json).unwrap();
    let pending: Vec<[u8; 32]> = (0..80)
        .map(|index| *blake3::hash(format!("pending-{index}").as_bytes()).as_bytes())
        .collect();
    for digest in &pending {
        state.begin_self_written(*digest);
    }
    let written = state.self_written.lock().unwrap();
    assert_eq!(
        written.current.as_ref().map(|current| current.digest),
        Some(digest)
    );
    assert_eq!(written.pending.len(), pending.len());
    assert!(
        written
            .pending
            .iter()
            .any(|entry| entry.digest == pending[0])
    );
    assert!(
        written
            .pending
            .iter()
            .any(|entry| entry.digest == pending[79])
    );
}

#[test]
fn repeated_text_writes_keep_the_last_attempt_current_and_suppressed() {
    let (backend, state) = fixture();
    let (first, second) = ("received A", "received B");
    state.write_local_nowait(first).unwrap();
    state.write_local_nowait(second).unwrap();
    state.write_local_nowait(first).unwrap();
    assert_eq!(backend.read_text().unwrap(), first);
    let digest = *blake3::hash(first.as_bytes()).as_bytes();
    let written = state.self_written.lock().unwrap();
    assert_eq!(
        written.current.as_ref().map(|current| current.digest),
        Some(digest)
    );
    assert!(written.pending.is_empty());
    drop(written);

    let ignored = |digest: &[u8; 32]| {
        let recent = state.is_recent_applied(digest);
        let self_written = state.is_self_written_current(digest);
        recent || self_written
    };
    let mut watcher = ClipboardWatcher::new();
    let start = Instant::now();
    assert!(watcher.poll(first, start, &ignored).is_none());
    assert!(
        watcher
            .poll(first, start + CLIPBOARD_DEBOUNCE * 10, &ignored)
            .is_none()
    );
}

#[test]
fn concurrent_self_written_writes_keep_current_in_step_with_the_clipboard() {
    let (backend, state) = fixture();
    let state = Arc::new(state);
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for text in ["concurrent one", "concurrent two"] {
        let state = Arc::clone(&state);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            state.write_local_suppressed(text).unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let final_text = backend.read_text().unwrap();
    let final_digest = *blake3::hash(final_text.as_bytes()).as_bytes();
    let written = state.self_written.lock().unwrap();
    assert_eq!(
        written.current.as_ref().map(|current| current.digest),
        Some(final_digest)
    );
    assert!(written.pending.is_empty());
}

#[test]
fn definite_write_failure_releases_the_pending_guard() {
    let (backend, state) = fixture();
    let json = r#"{"version":1,"rules":[]}"#;
    let digest = *blake3::hash(json.as_bytes()).as_bytes();
    backend.fail_with("the clipboard is busy; try again shortly");
    assert_eq!(
        state.write_local_suppressed(json).unwrap_err().code,
        "clipboard_unavailable"
    );
    let written = state.self_written.lock().unwrap();
    assert!(written.current.is_none());
    assert!(written.pending.is_empty());
    drop(written);
    assert!(!state.is_self_written_current(&digest));
}

#[test]
fn a_late_completion_cannot_replace_a_newer_self_written_current_value() {
    let (_backend, state) = fixture();
    let older = *blake3::hash(b"older app write").as_bytes();
    let newer = *blake3::hash(b"newer app write").as_bytes();
    let older_seq = state.begin_self_written(older);
    let newer_seq = state.begin_self_written(newer);
    state.settle_self_written(newer_seq, newer);
    state.settle_self_written(older_seq, older);
    let written = state.self_written.lock().unwrap();
    assert_eq!(
        written.current.as_ref().map(|current| current.digest),
        Some(newer)
    );
    assert!(written.pending.is_empty());
}

#[test]
fn outgoing_policy_high_entropy_is_opt_in() {
    let (_backend, state) = fixture();
    let device = Uuid::now_v7();
    let token = "Xk9mP2vQ7rT4wZ8nB3cF6hJ1";
    let text = format!("token {token} end");
    let policy = |high_entropy| OutgoingPolicy {
        detect: true,
        redact: false,
        high_entropy,
        source_mark: ClipboardSourceMark::None,
        rules: &[],
    };

    let plain = state
        .begin_outgoing_with_context(device, text.clone(), 1024, policy(false))
        .unwrap();
    assert_eq!(plain.preview, text);
    assert_eq!(plain.sensitivity, SensitivityLevel::Normal);
    assert!(plain.view.sensitivity_kinds.is_empty());

    let detected = state
        .begin_outgoing_with_context(device, text.clone(), 1024, policy(true))
        .unwrap();
    assert_eq!(detected.preview, "token [••••••••] end");
    assert_eq!(detected.raw_preview.as_deref(), Some(text.as_str()));
    assert_eq!(detected.sensitivity, SensitivityLevel::Secret);
    assert_eq!(
        detected.view.sensitivity_kinds,
        vec![ClipboardSensitivityKind::HighEntropy]
    );
}
