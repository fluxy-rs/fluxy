use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct FakeClipboard {
    text: Mutex<String>,
    writes: AtomicUsize,
}

impl FakeClipboard {
    fn new() -> Self {
        Self {
            text: Mutex::new(String::new()),
            writes: AtomicUsize::new(0),
        }
    }
}

impl TextClipboard for FakeClipboard {
    fn read_text(&self) -> Result<String, String> {
        Ok(self.text.lock().unwrap().clone())
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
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
    cache.record(None, [1; 32], "hello");
    assert_eq!(cache.digest_if_unchanged("hello"), Some([1; 32]));
    assert!(cache.digest_if_unchanged("world").is_none());
}

#[test]
fn an_unchanged_token_reuses_the_last_read() {
    let mut cache = ClipboardWatchCache::default();
    // Nothing has been read yet, so the first tick has to read.
    assert!(cache.reusable(Some(7)).is_none());

    cache.record(Some(7), [1; 32], "hello");
    assert_eq!(cache.reusable(Some(7)), Some(([1; 32], "hello")));
    // A changed counter forces a read, and so does resetting the cache
    // when the switch is turned off.
    assert!(cache.reusable(Some(8)).is_none());
    cache.reset();
    assert!(cache.reusable(Some(7)).is_none());

    // Platforms without a counter return None on every tick.
    cache.record(Some(7), [1; 32], "hello");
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
