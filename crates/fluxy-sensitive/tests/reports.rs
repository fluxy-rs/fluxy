//! Public type contracts: discriminants, conversions, serde names, defaults,
//! and report-level invariants.

mod common;

use common::{check, find_once};
use fluxy_sensitive::{
    MaskStyle, SensitiveSpan, SensitivityKind,
    SensitivityKind::*,
    SensitivityLevel,
    SensitivityLevel::{Ephemeral, Normal, Personal, Secret},
    SensitivityReport, apply_masks, classify,
};

fn all_levels() -> [SensitivityLevel; 5] {
    [
        SensitivityLevel::Unspecified,
        Normal,
        Personal,
        Secret,
        Ephemeral,
    ]
}

fn all_kinds() -> [SensitivityKind; 14] {
    [
        Unspecified,
        Password,
        ApiKey,
        PrivateKey,
        Jwt,
        Otp,
        BankCard,
        NationalId,
        CredentialUrl,
        SecretAssignment,
        Custom,
        Other,
        Iban,
        HighEntropy,
    ]
}

#[test]
fn level_discriminants_match_the_wire_values() {
    assert_eq!(SensitivityLevel::Unspecified as i32, 0);
    assert_eq!(Normal as i32, 1);
    assert_eq!(Personal as i32, 2);
    assert_eq!(Secret as i32, 3);
    assert_eq!(Ephemeral as i32, 4);
}

#[test]
fn kind_discriminants_match_the_wire_values() {
    assert_eq!(Unspecified as i32, 0);
    assert_eq!(Password as i32, 1);
    assert_eq!(ApiKey as i32, 2);
    assert_eq!(PrivateKey as i32, 3);
    assert_eq!(Jwt as i32, 4);
    assert_eq!(Otp as i32, 5);
    assert_eq!(BankCard as i32, 6);
    assert_eq!(NationalId as i32, 7);
    assert_eq!(CredentialUrl as i32, 8);
    assert_eq!(SecretAssignment as i32, 9);
    assert_eq!(Custom as i32, 10);
    assert_eq!(Other as i32, 11);
    assert_eq!(Iban as i32, 12);
    assert_eq!(HighEntropy as i32, 13);
}

#[test]
fn try_from_round_trips_every_level() {
    for level in all_levels() {
        let raw = i32::from(level);
        assert_eq!(raw, level as i32);
        assert_eq!(SensitivityLevel::try_from(raw), Ok(level));
    }
    assert_eq!(SensitivityLevel::try_from(5), Err(5));
    assert_eq!(SensitivityLevel::try_from(-1), Err(-1));
    assert_eq!(SensitivityLevel::try_from(i32::MAX), Err(i32::MAX));
}

#[test]
fn try_from_round_trips_every_kind() {
    for kind in all_kinds() {
        let raw = i32::from(kind);
        assert_eq!(raw, kind as i32);
        assert_eq!(SensitivityKind::try_from(raw), Ok(kind));
    }
    assert_eq!(SensitivityKind::try_from(14), Err(14));
    assert_eq!(SensitivityKind::try_from(-1), Err(-1));
    assert_eq!(SensitivityKind::try_from(i32::MIN), Err(i32::MIN));
}

#[test]
fn enums_serialize_and_deserialize_their_snake_case_names() {
    let levels = [
        (SensitivityLevel::Unspecified, "\"unspecified\""),
        (Normal, "\"normal\""),
        (Personal, "\"personal\""),
        (Secret, "\"secret\""),
        (Ephemeral, "\"ephemeral\""),
    ];
    for (level, json) in levels {
        assert_eq!(serde_json::to_string(&level).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<SensitivityLevel>(json).unwrap(),
            level
        );
    }

    let kinds = [
        (Unspecified, "\"unspecified\""),
        (Password, "\"password\""),
        (ApiKey, "\"api_key\""),
        (PrivateKey, "\"private_key\""),
        (Jwt, "\"jwt\""),
        (Otp, "\"otp\""),
        (BankCard, "\"bank_card\""),
        (NationalId, "\"national_id\""),
        (CredentialUrl, "\"credential_url\""),
        (SecretAssignment, "\"secret_assignment\""),
        (Custom, "\"custom\""),
        (Other, "\"other\""),
        (Iban, "\"iban\""),
        (HighEntropy, "\"high_entropy\""),
    ];
    for (kind, json) in kinds {
        assert_eq!(serde_json::to_string(&kind).unwrap(), json);
        assert_eq!(serde_json::from_str::<SensitivityKind>(json).unwrap(), kind);
    }
}

#[test]
fn reports_and_spans_round_trip_through_serde() {
    let report = classify("password=hunter2");
    let json = serde_json::to_string(&report).unwrap();
    assert_eq!(
        json,
        "{\"level\":\"secret\",\"kinds\":[\"secret_assignment\"],\"spans\":[{\"start\":9,\"end\":16,\"kind\":\"secret_assignment\"}]}"
    );
    let back: SensitivityReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back, report);

    let span = SensitiveSpan {
        start: 9,
        end: 16,
        kind: SecretAssignment,
        mask: None,
    };
    let span_json = "{\"start\":9,\"end\":16,\"kind\":\"secret_assignment\"}";
    assert_eq!(serde_json::to_string(&span).unwrap(), span_json);
    assert_eq!(
        serde_json::from_str::<SensitiveSpan>(span_json).unwrap(),
        span
    );
}

#[test]
fn default_report_is_normal_and_not_sensitive() {
    let report = SensitivityReport::default();
    assert_eq!(report.level, Normal);
    assert_eq!(report.level, SensitivityLevel::default());
    assert!(report.kinds.is_empty());
    assert!(report.spans.is_empty());
    assert!(!report.is_sensitive());
    assert_eq!(report, classify("just an ordinary sentence"));
}

#[test]
fn is_sensitive_is_true_when_level_is_not_normal_or_a_span_exists() {
    let empty = SensitivityReport::default();
    assert!(!empty.is_sensitive());

    let level_only = |level| SensitivityReport {
        level,
        kinds: Vec::new(),
        spans: Vec::new(),
    };
    assert!(!level_only(Normal).is_sensitive());
    assert!(level_only(SensitivityLevel::Unspecified).is_sensitive());
    assert!(level_only(Ephemeral).is_sensitive());
    assert!(level_only(Personal).is_sensitive());
    assert!(level_only(Secret).is_sensitive());

    let span = SensitiveSpan {
        start: 0,
        end: 1,
        kind: Otp,
        mask: None,
    };
    assert!(
        SensitivityReport {
            level: Normal,
            kinds: Vec::new(),
            spans: vec![span.clone()],
        }
        .is_sensitive()
    );
    assert!(
        !SensitivityReport {
            level: Normal,
            kinds: vec![Otp],
            spans: Vec::new(),
        }
        .is_sensitive()
    );
    assert!(
        SensitivityReport {
            level: Normal,
            kinds: vec![SecretAssignment],
            spans: vec![span],
        }
        .is_sensitive()
    );
}

#[test]
fn classified_levels_follow_severity_for_each_content_kind() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let token = format!("ghp_{}", "A".repeat(36));
    let secret_samples = [
        "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----".to_string(),
        format!("token {jwt} end"),
        format!("key {token} end"),
        "postgres://app:pass@db/x".to_string(),
        "password=hunter2".to_string(),
    ];
    for sample in secret_samples {
        let report = classify(&sample);
        assert_eq!(report.level, Secret, "{sample:?}");
        assert!(report.is_sensitive());
    }

    for sample in [
        "card 4111 1111 1111 1111".to_string(),
        "id 11010519491231002X".to_string(),
        "iban DE89 3704 0044 0532 0130 00".to_string(),
    ] {
        let report = classify(&sample);
        assert_eq!(report.level, Personal, "{sample:?}");
    }

    let report = classify("OTP 123456");
    assert_eq!(report.level, Ephemeral);

    let normal = classify("nothing here");
    assert_eq!(normal.level, Normal);
    assert!(!normal.is_sensitive());
}

#[test]
fn kinds_are_unique_in_order_of_first_appearance() {
    let first = format!("ghp_{}", "A".repeat(36));
    let second = format!("ghp_{}", "B".repeat(36));
    let text = format!(
        "a {first} card 4111 1111 1111 1111 b {second} id 11010519491231002X c password=hunter2"
    );
    let report = classify(&text);
    check(&text, &report);
    assert_eq!(
        report.kinds,
        vec![ApiKey, BankCard, NationalId, SecretAssignment]
    );
    assert_eq!(report.level, Secret);
    assert_eq!(report.spans.len(), 5);

    let (first_start, first_end) = find_once(&text, &first);
    let (second_start, second_end) = find_once(&text, &second);
    assert_eq!(
        (report.spans[0].start, report.spans[0].end),
        (first_start, first_end)
    );
    assert_eq!(
        (report.spans[2].start, report.spans[2].end),
        (second_start, second_end)
    );

    let masked = apply_masks(&text, &report);
    assert!(masked.contains("ghp_••••••AAAA"));
    assert!(masked.contains("ghp_••••••BBBB"));
    assert!(masked.contains("[•••• 1111]"));
    assert!(masked.contains("[••••••••]"));
}

#[test]
fn secret_outranks_personal_and_ephemeral_regardless_of_order() {
    let cases = [
        ("OTP 123456 password=abc123", Secret),
        ("password=abc123 OTP 123456", Secret),
        ("card 4111 1111 1111 1111 password=abc123", Secret),
        ("OTP 123456 card 4111 1111 1111 1111", Personal),
        ("card 4111 1111 1111 1111 OTP 123456", Personal),
    ];
    for (text, level) in cases {
        let report = classify(text);
        assert_eq!(report.level, level, "{text:?}");
        check(text, &report);
    }
}

#[test]
fn mask_style_serde_and_default_match_the_config_shape() {
    assert_eq!(MaskStyle::default(), MaskStyle::Hidden);
    assert_eq!(
        serde_json::to_string(&MaskStyle::Hidden).unwrap(),
        "{\"type\":\"hidden\"}"
    );
    let hidden: MaskStyle = serde_json::from_str("{\"type\":\"hidden\"}").unwrap();
    assert_eq!(hidden, MaskStyle::Hidden);

    let keep = MaskStyle::KeepEnds { head: 2, tail: 3 };
    let json = "{\"type\":\"keep_ends\",\"head\":2,\"tail\":3}";
    assert_eq!(serde_json::to_string(&keep).unwrap(), json);
    assert_eq!(serde_json::from_str::<MaskStyle>(json).unwrap(), keep);

    // Structurally valid but outside policy: validation rejects it, not serde.
    assert_eq!(
        serde_json::from_str::<MaskStyle>("{\"type\":\"keep_ends\",\"head\":0,\"tail\":0}")
            .unwrap(),
        MaskStyle::KeepEnds { head: 0, tail: 0 }
    );
}

#[test]
fn span_mask_round_trips_and_is_omitted_when_none() {
    let hidden = SensitiveSpan {
        start: 1,
        end: 4,
        kind: Custom,
        mask: Some(MaskStyle::Hidden),
    };
    let json = "{\"start\":1,\"end\":4,\"kind\":\"custom\",\"mask\":{\"type\":\"hidden\"}}";
    assert_eq!(serde_json::to_string(&hidden).unwrap(), json);
    assert_eq!(serde_json::from_str::<SensitiveSpan>(json).unwrap(), hidden);

    let keep = SensitiveSpan {
        start: 0,
        end: 5,
        kind: Other,
        mask: Some(MaskStyle::KeepEnds { head: 1, tail: 2 }),
    };
    let json = "{\"start\":0,\"end\":5,\"kind\":\"other\",\"mask\":{\"type\":\"keep_ends\",\"head\":1,\"tail\":2}}";
    assert_eq!(serde_json::to_string(&keep).unwrap(), json);
    assert_eq!(serde_json::from_str::<SensitiveSpan>(json).unwrap(), keep);

    // A span written before masks existed loads with no override and keeps
    // its old serialized shape.
    let old = SensitiveSpan {
        start: 0,
        end: 1,
        kind: Otp,
        mask: None,
    };
    let json = "{\"start\":0,\"end\":1,\"kind\":\"otp\"}";
    assert_eq!(serde_json::from_str::<SensitiveSpan>(json).unwrap(), old);
    assert_eq!(serde_json::to_string(&old).unwrap(), json);
}
