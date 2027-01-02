use super::*;
use fluxy_app::{AppConfig, AppPaths};
use fluxy_core::{TrustEntry, TrustStore};
use uuid::Uuid;

fn trust_entry() -> TrustEntry {
    TrustEntry {
        device_id: Uuid::now_v7(),
        name: "peer".into(),
        platform: "test".into(),
        public_key: [1; 32],
        cert_fingerprint: [2; 32],
        paired_at_ms: 1_700_000_000_000,
        clipboard_policy: fluxy_core::ClipboardPolicy::Ask,
        auto_accept: fluxy_core::AutoAcceptPolicy::Inherit,
    }
}

/// Login-item backend that records what the shell asked for and can be told
/// to fail, so the switch is tested without touching the real Run key.
#[derive(Default)]
struct FakeStartup {
    enabled: Mutex<bool>,
    fail: bool,
    calls: Mutex<Vec<bool>>,
}

impl FakeStartup {
    fn failing() -> Arc<Self> {
        Arc::new(Self {
            enabled: Mutex::new(false),
            fail: true,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn enabled(&self) -> bool {
        *self.enabled.lock().unwrap()
    }
}

impl StartupBackend for FakeStartup {
    fn is_enabled(&self) -> Result<bool, String> {
        Ok(self.enabled())
    }

    fn set_enabled(&self, enabled: bool, _exe: &std::path::Path) -> Result<(), String> {
        self.calls.lock().unwrap().push(enabled);
        if self.fail {
            return Err("the login item could not be written".into());
        }
        *self.enabled.lock().unwrap() = enabled;
        Ok(())
    }

    fn location(&self) -> String {
        "test login item".into()
    }
}

fn state_with_startup(startup: Arc<FakeStartup>) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let engine = Engine::load(paths).unwrap();
    (dir, AppState::with_startup(engine, startup))
}

fn state_with_trust() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(dir.path().to_path_buf());
    paths.ensure().unwrap();
    let mut trust = TrustStore::default();
    trust.insert(trust_entry());
    trust.save(&paths.trust_file).unwrap();
    let engine = Engine::load(paths).unwrap();
    (dir, AppState::new(engine))
}

/// A reload that fails must leave the switch, the file and the logger
/// agreeing. No subscriber exists under test, so the reload always fails.
#[test]
fn a_failed_reload_keeps_the_switch_off() {
    let (dir, state) = state_with_startup(Arc::new(FakeStartup::default()));
    let config_file = AppPaths::from_root(dir.path().to_path_buf()).config_file;
    assert!(!state.snapshot().unwrap().settings.debug_logging);

    assert!(state.set_debug_logging(true).is_err());

    // Snapshot, memory and disk must all still say off: a rollback that
    // only fixed the first two would leave a restart switching debug on.
    assert!(!state.snapshot().unwrap().settings.debug_logging);
    assert!(!state.lock_engine().unwrap().config().debug_logging);
    assert!(
        !AppConfig::load_or_default(&config_file)
            .unwrap()
            .debug_logging
    );
}
#[test]
fn the_login_item_follows_the_switch_and_is_persisted() {
    let startup = Arc::new(FakeStartup::default());
    let (dir, state) = state_with_startup(startup.clone());
    // Off by default, and the location is always reported for diagnostics.
    assert!(!state.snapshot().unwrap().settings.autostart);
    assert_eq!(
        state.snapshot().unwrap().settings.autostart_location,
        "test login item"
    );

    let enabled = state.set_autostart(true).unwrap();
    assert!(enabled.autostart);
    assert!(startup.enabled());
    assert!(state.snapshot().unwrap().settings.autostart);
    let config = AppConfig::load_or_default(&dir.path().join("config.json")).unwrap();
    assert!(config.autostart);

    let disabled = state.set_autostart(false).unwrap();
    assert!(!disabled.autostart);
    assert!(!startup.enabled());
    assert_eq!(startup.calls.lock().unwrap().clone(), vec![true, false]);
}

#[test]
fn a_rejected_login_item_leaves_the_preference_alone() {
    let startup = FakeStartup::failing();
    let (dir, state) = state_with_startup(startup);
    let error = state.set_autostart(true).unwrap_err();
    assert_eq!(error.code, "autostart_failed");
    assert_eq!(error.code_number, 4601);
    assert!(!state.snapshot().unwrap().settings.autostart);
    let config = AppConfig::load_or_default(&dir.path().join("config.json")).unwrap();
    assert!(!config.autostart);
}

#[test]
fn startup_repairs_a_login_item_that_went_missing() {
    let startup = Arc::new(FakeStartup::default());
    let (_dir, state) = state_with_startup(startup.clone());
    state.set_autostart(true).unwrap();
    // A cleaner removed the item while the preference stayed on.
    *startup.enabled.lock().unwrap() = false;
    state.reconcile_autostart();
    assert!(startup.enabled());

    // Nothing is written while the preference is off.
    state.set_autostart(false).unwrap();
    state.reconcile_autostart();
    assert!(!startup.enabled());
}

#[test]
fn every_settings_change_keeps_the_login_item_location() {
    let startup = Arc::new(FakeStartup::default());
    let (_dir, state) = state_with_startup(startup);
    let name = state.snapshot().unwrap().settings.device_name;
    // Re-saving the same name skips the network restart this test does not
    // need; the point is that the location survives every settings reply.
    assert_eq!(
        state.set_auto_clipboard(true).unwrap().autostart_location,
        "test login item"
    );
    assert_eq!(
        state.set_notifications(false).unwrap().autostart_location,
        "test login item"
    );
    assert_eq!(
        state
            .set_transfer_concurrency(3)
            .unwrap()
            .autostart_location,
        "test login item"
    );
    assert_eq!(
        state.set_device_name(name).unwrap().autostart_location,
        "test login item"
    );
    assert_eq!(
        state.snapshot().unwrap().settings.autostart_location,
        "test login item"
    );
}

#[test]
fn closing_the_window_hides_until_the_tray_quits() {
    let startup = Arc::new(FakeStartup::default());
    let (_dir, state) = state_with_startup(startup);
    // M3-04: a closed window keeps receiving in the tray.
    assert!(state.should_hide_on_close());
    assert!(!state.is_quitting());
    state.begin_quit();
    assert!(!state.should_hide_on_close());
    assert!(state.is_quitting());
}

#[test]
fn the_tray_help_entry_asks_the_frontend_for_the_help_page() {
    let startup = Arc::new(FakeStartup::default());
    let (_dir, state) = state_with_startup(startup);
    let mut receiver = state.hub.subscribe();
    state.request_help();
    match receiver.try_recv().unwrap().event {
        AppEvent::Shell {
            data: ShellEvent::HelpRequested,
        } => {}
        other => panic!("expected a help request, got {other:?}"),
    }
}

/// The settings page relies on these failures being 2003 with a message it
/// can act on. A valid selection would start a real listener, so only the
/// rejection paths are exercised here.
#[test]
fn a_bad_network_selection_is_rejected_with_2003() {
    let (_dir, state) = state_with_trust();

    let bad_mode = state
        .set_network_selection("sometimes", None, None)
        .expect_err("an unknown mode");
    assert_eq!(bad_mode.code, "network_unavailable");
    assert_eq!(bad_mode.code_number, 2003);
    assert!(bad_mode.message.contains("sometimes"));

    let bad_address = state
        .set_network_selection(
            "manual",
            Some("Wi-Fi".into()),
            Some("not-an-address".into()),
        )
        .expect_err("an unparsable address");
    assert_eq!(bad_address.code_number, 2003);

    let missing_interface = state
        .set_network_selection("manual", None, Some("192.168.1.20".into()))
        .expect_err("a manual pick without an interface");
    assert_eq!(missing_interface.code_number, 2003);
    assert!(missing_interface.message.contains("interface"));

    let missing_address = state
        .set_network_selection("manual", Some("Wi-Fi".into()), None)
        .expect_err("a manual pick without an address");
    assert_eq!(missing_address.code_number, 2003);
    assert!(missing_address.message.contains("address"));

    // An empty string is the same as no value at all, which is what an
    // untouched form control sends.
    let blank = state
        .set_network_selection("manual", Some("  ".into()), Some("".into()))
        .expect_err("blank fields");
    assert_eq!(blank.code_number, 2003);
}

#[test]
fn a_bad_ip_preference_is_rejected_with_2003() {
    let (_dir, state) = state_with_trust();
    let error = state
        .set_ip_preference("sometimes")
        .expect_err("an unknown preference");
    assert_eq!(error.code, "network_unavailable");
    assert_eq!(error.code_number, 2003);
    assert!(error.message.contains("ipv4 or ipv6"));
}

#[test]
fn a_link_local_pairing_address_is_rejected_with_2003() {
    let (_dir, state) = state_with_trust();
    let error = state
        .pair_manual("fe80::1%Wi-Fi:42420".into(), "00".repeat(64))
        .expect_err("a link-local pairing target");
    assert_eq!(error.code, "network_unavailable");
    assert_eq!(error.code_number, 2003);
    assert!(error.message.contains("link-local"));
}

#[test]
fn event_sequence_is_monotonic_and_shared() {
    let hub = EventHub::new();
    let mut receiver = hub.subscribe();
    let first = hub.emit(AppEvent::Engine {
        data: EngineEvent::Heartbeat { uptime_ms: 1 },
    });
    let second = hub.emit(AppEvent::Engine {
        data: EngineEvent::Heartbeat { uptime_ms: 2 },
    });

    assert_eq!(first.seq + 1, second.seq);
    assert_eq!(first.snapshot_version, hub.snapshot_version());
    assert_eq!(receiver.try_recv().unwrap().seq, first.seq);
    assert_eq!(receiver.try_recv().unwrap().seq, second.seq);
}

#[test]
fn lifecycle_events_are_observed() {
    let (_dir, state) = state_with_trust();
    let expected_name = state.status().unwrap().device_name;
    let mut receiver = state.hub.subscribe();

    state.emit_started();
    match receiver.try_recv().unwrap().event {
        AppEvent::Engine {
            data: EngineEvent::Started { device_name, .. },
        } => assert_eq!(device_name, expected_name),
        other => panic!("expected engine start, got {other:?}"),
    }

    state.emit_stopped();
    match receiver.try_recv().unwrap().event {
        AppEvent::Engine {
            data: EngineEvent::Stopped { .. },
        } => {}
        other => panic!("expected engine stop, got {other:?}"),
    }
}

#[test]
fn event_envelope_has_stable_category_and_type_tags() {
    let hub = EventHub::new();
    let envelope = hub.emit(AppEvent::Engine {
        data: EngineEvent::Heartbeat { uptime_ms: 42 },
    });
    let value = serde_json::to_value(envelope).unwrap();
    assert_eq!(value["event"]["category"], "engine");
    assert_eq!(value["event"]["data"]["type"], "heartbeat");
    assert_eq!(value["event"]["data"]["uptime_ms"], 42);
}

#[test]
fn snapshot_lists_trusted_devices_and_settings() {
    let (_dir, state) = state_with_trust();
    let snapshot = state.snapshot().unwrap();

    assert_eq!(snapshot.snapshot_version, 1);
    assert_eq!(snapshot.peers.len(), 1);
    assert_eq!(snapshot.peers[0].name, "peer");
    assert!(snapshot.peers[0].trusted);
    assert_eq!(
        snapshot.settings.device_name,
        state.status().unwrap().device_name
    );
    assert!(snapshot.transfers.is_empty());
}

#[test]
fn renaming_the_device_updates_the_snapshot_and_persists() {
    let (dir, state) = state_with_trust();
    let renamed = state.set_device_name("  Bench\tTop  ".into()).unwrap();
    assert_eq!(renamed.device_name, "BenchTop");
    assert_eq!(state.status().unwrap().device_name, "BenchTop");
    assert_eq!(state.snapshot().unwrap().settings.device_name, "BenchTop");

    let config = AppConfig::load_or_default(&dir.path().join("config.json")).unwrap();
    assert_eq!(config.device_name, "BenchTop");
}

#[test]
fn the_notification_preference_reaches_the_notifier_and_the_snapshot() {
    let (_dir, state) = state_with_trust();
    assert!(state.notifier.enabled());

    let muted = state.set_notifications(false).unwrap();
    assert!(!muted.notifications);
    assert!(!state.notifier.enabled());
    assert!(!state.snapshot().unwrap().settings.notifications);

    let restored = state.set_notifications(true).unwrap();
    assert!(restored.notifications);
    assert!(state.notifier.enabled());
}

#[test]
fn automatic_clipboard_sending_is_off_by_default_and_persists() {
    let (dir, state) = state_with_trust();
    // The plan requires the watcher to be off until the user asks for it.
    assert!(!state.snapshot().unwrap().settings.auto_clipboard);
    assert!(!auto_clipboard_enabled(&state.engine));

    let enabled = state.set_auto_clipboard(true).unwrap();
    assert!(enabled.auto_clipboard);
    assert!(state.snapshot().unwrap().settings.auto_clipboard);
    assert!(auto_clipboard_enabled(&state.engine));

    let config = AppConfig::load_or_default(&dir.path().join("config.json")).unwrap();
    assert!(config.auto_clipboard);

    let disabled = state.set_auto_clipboard(false).unwrap();
    assert!(!disabled.auto_clipboard);
    assert!(!auto_clipboard_enabled(&state.engine));
}

#[test]
fn clipboard_sensitivity_switches_default_and_persist() {
    let (dir, state) = state_with_trust();
    let snapshot = state.snapshot().unwrap();
    assert!(snapshot.settings.clipboard_detect_sensitive);
    assert!(!snapshot.settings.clipboard_redact_sensitive);
    assert!(!snapshot.settings.clipboard_high_entropy_detection);

    let detect = state.set_clipboard_detect_sensitive(false).unwrap();
    assert!(!detect.clipboard_detect_sensitive);
    assert!(!state.clipboard_detection_enabled());
    let redact = state.set_clipboard_redact_sensitive(true).unwrap();
    assert!(redact.clipboard_redact_sensitive);
    assert!(!redact.clipboard_detect_sensitive);
    let entropy = state.set_clipboard_high_entropy_detection(true).unwrap();
    assert!(entropy.clipboard_high_entropy_detection);

    let config = AppConfig::load_or_default(&dir.path().join("config.json")).unwrap();
    assert!(!config.clipboard_detect_sensitive);
    assert!(config.clipboard_redact_sensitive);
    assert!(config.clipboard_high_entropy_detection);
    let live = state.snapshot().unwrap().settings;
    assert!(!live.clipboard_detect_sensitive);
    assert!(live.clipboard_redact_sensitive);
    assert!(live.clipboard_high_entropy_detection);
}

#[test]
fn iban_and_high_entropy_kinds_round_trip() {
    use fluxy_sensitive::SensitivityKind as WireKind;

    for (wire, contract) in [
        (WireKind::Iban, ClipboardSensitivityKind::Iban),
        (WireKind::HighEntropy, ClipboardSensitivityKind::HighEntropy),
    ] {
        assert_eq!(ClipboardSensitivityKind::from(wire), contract);
        assert_eq!(WireKind::from(contract), wire);
    }
    assert_eq!(
        serde_json::to_value(ClipboardSensitivityKind::Iban).unwrap(),
        "iban"
    );
    assert_eq!(
        serde_json::to_value(ClipboardSensitivityKind::HighEntropy).unwrap(),
        "high_entropy"
    );
}

#[test]
fn reporting_a_false_positive_is_refused_while_detection_is_off() {
    let (dir, state) = state_with_trust();
    let offer_id = "0193a000-0000-7000-8000-000000000001";
    state.set_clipboard_detect_sensitive(false).unwrap();
    let error = state.report_clipboard_false_positive(offer_id).unwrap_err();
    assert_eq!(error.code, "clipboard_report_disabled");
    assert!(!error.retryable);
    assert!(
        !dir.path()
            .join(crate::clipboard_reports::REPORT_FILE_NAME)
            .exists()
    );

    // With detection back on the gate lets the request through and the only
    // remaining reason to refuse is that the share does not exist.
    state.set_clipboard_detect_sensitive(true).unwrap();
    let error = state.report_clipboard_false_positive(offer_id).unwrap_err();
    assert_eq!(error.code, "clipboard_share_missing");
    assert!(
        !dir.path()
            .join(crate::clipboard_reports::REPORT_FILE_NAME)
            .exists()
    );
}

#[test]
fn clipboard_policy_is_per_device_and_persisted() {
    let (dir, state) = state_with_trust();
    let peer_id = state.snapshot().unwrap().peers[0].device_id.clone();
    let mut receiver = state.hub.subscribe();

    state
        .clipboard_set_policy(&peer_id, ClipboardReceivePolicy::Auto)
        .unwrap();
    let snapshot = state.snapshot().unwrap();
    assert_eq!(
        snapshot.peers[0].clipboard_policy,
        ClipboardReceivePolicy::Auto
    );
    assert!(state.hub.snapshot_version() >= 2);
    assert!(matches!(
        receiver.try_recv().unwrap().event,
        AppEvent::Trust {
            data: TrustEvent::Updated { .. }
        }
    ));

    let paths = AppPaths::from_root(dir.path().to_path_buf());
    let trust = TrustStore::load_or_default(&paths.trust_file).unwrap();
    assert_eq!(
        trust.clipboard_policy(&Uuid::parse_str(&peer_id).unwrap()),
        Some(fluxy_core::ClipboardPolicy::Auto)
    );

    let error = state
        .clipboard_set_policy(&Uuid::now_v7().to_string(), ClipboardReceivePolicy::Reject)
        .unwrap_err();
    assert_eq!(error.code, "not_trusted");
}

#[test]
fn restoring_the_default_receive_dir_updates_the_runtime_root() {
    let (dir, state) = state_with_trust();
    let custom = dir.path().join("custom received");
    state
        .set_receive_dir(Some(custom.to_string_lossy().into_owned()))
        .unwrap();
    assert_eq!(state.transfer.receive_root(), custom);

    state.set_receive_dir(None).unwrap();
    let expected = dir.path().join("received");
    assert_eq!(state.transfer.receive_root(), expected);
    assert_eq!(
        state.snapshot().unwrap().settings.receive_dir,
        expected.to_string_lossy()
    );
}

#[test]
fn rotation_bumps_snapshot_and_emits_trust_removal() {
    let (_dir, state) = state_with_trust();
    let old_id = state.status().unwrap().device_id;
    let peer_id = state.snapshot().unwrap().peers[0].device_id.clone();
    let mut receiver = state.hub.subscribe();

    let status = state.rotate_identity().unwrap();
    assert!(state.hub.snapshot_version() >= 2);
    let snapshot = state.snapshot().unwrap();
    assert_eq!(snapshot.snapshot_version, state.hub.snapshot_version());
    assert!(snapshot.peers.is_empty());
    assert!(snapshot.chat.messages.is_empty());
    assert_ne!(status.device_id, old_id);

    match receiver.try_recv().unwrap().event {
        AppEvent::Trust {
            data: TrustEvent::Removed { device_id },
        } => assert_eq!(device_id, peer_id),
        other => panic!("expected trust removal, got {other:?}"),
    }
}

#[test]
fn manual_marking_is_refused_while_detection_is_off() {
    let (_dir, state) = state_with_trust();
    let offer_id = "0193a000-0000-7000-8000-000000000001";
    state.set_clipboard_detect_sensitive(false).unwrap();
    let error = state
        .mark_clipboard_current(ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_mark_unavailable");
    let error = state
        .mark_clipboard_share(offer_id, ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_mark_unavailable");

    // With detection back on, the gate lets the call through and only the
    // missing share refuses it.
    state.set_clipboard_detect_sensitive(true).unwrap();
    let error = state
        .mark_clipboard_share(offer_id, ClipboardManualMark::Sensitive)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_share_missing");
}

#[test]
fn custom_clipboard_rules_validate_persist_and_import() {
    let (_dir, state) = state_with_trust();
    let rule = ClipboardCustomRule {
        id: "rule-project".into(),
        name: "Project codes".into(),
        pattern: "PROJ-[0-9]{4}".into(),
        mode: ClipboardRuleMatch::Regex,
        case_sensitive: false,
        kind: ClipboardSensitivityKind::Custom,
        mask: ClipboardRuleMask::KeepEnds { head: 2, tail: 2 },
        enabled: true,
        priority: 5,
    };
    assert_eq!(
        state.save_clipboard_rules(vec![rule.clone()]).unwrap(),
        vec![rule.clone()]
    );
    assert_eq!(state.clipboard_rules().unwrap(), vec![rule.clone()]);

    // Export is a versioned envelope and imports back to the same list.
    let exported = state.export_clipboard_rules().unwrap();
    assert!(exported.contains("\"version\": 1"), "{exported}");
    assert_eq!(state.import_clipboard_rules(&exported).unwrap(), vec![rule]);

    // A bare array is accepted, and a missing id and surrounding name
    // whitespace are normalized before persistence.
    let bare = r#"[
        {"id":"","name":"  Project codes  ","pattern":"PROJ-[0-9]{4}","mode":"regex","kind":"custom","mask":{"type":"keep_ends","head":2,"tail":2},"priority":7}
    ]"#;
    let imported = state.import_clipboard_rules(bare).unwrap();
    assert_eq!(imported.len(), 1);
    assert!(!imported[0].id.is_empty());
    assert_eq!(imported[0].name, "Project codes");
    assert_eq!(
        imported[0].mask,
        ClipboardRuleMask::KeepEnds { head: 2, tail: 2 }
    );
    assert_eq!(imported[0].priority, 7);

    // An invalid regex or unsupported version is rejected and the previous
    // list stays in force.
    let bad = r#"{"version":1,"rules":[{"name":"bad","pattern":"(unclosed","mode":"regex","kind":"custom"}]}"#;
    let error = state.import_clipboard_rules(bad).unwrap_err();
    assert_eq!(error.code, "clipboard_rule_invalid");
    assert!(!error.retryable);
    assert_eq!(
        state.import_clipboard_rules("not json").unwrap_err().code,
        "clipboard_rule_invalid"
    );
    let error = state
        .import_clipboard_rules(r#"{"version":99,"rules":[]}"#)
        .unwrap_err();
    assert_eq!(error.code, "clipboard_rule_invalid");
    assert_eq!(state.clipboard_rules().unwrap().len(), 1);

    // Validation messages count rules from one, and a rejected save or import
    // never replaces the list that is already stored.
    let mut invalid = imported[0].clone();
    invalid.id = "bad-mask".into();
    invalid.pattern = "x".into();
    invalid.mask = ClipboardRuleMask::KeepEnds { head: 9, tail: 0 };
    let error = state.save_clipboard_rules(vec![invalid]).unwrap_err();
    assert_eq!(error.code, "clipboard_rule_invalid");
    assert_eq!(error.message, "Rule 1: mask head 9 exceeds maximum 8");
    let two = r#"[
        {"name":"ok","pattern":"x","kind":"custom"},
        {"name":"bad","pattern":"y","kind":"custom","mask":{"type":"keep_ends","head":0,"tail":9}}
    ]"#;
    let error = state.import_clipboard_rules(two).unwrap_err();
    assert_eq!(error.message, "Rule 2: mask tail 9 exceeds maximum 8");
    let kept = state.clipboard_rules().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name, "Project codes");
    assert_eq!(
        kept[0].mask,
        ClipboardRuleMask::KeepEnds { head: 2, tail: 2 }
    );
}
