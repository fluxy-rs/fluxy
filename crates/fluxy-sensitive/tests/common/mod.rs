//! Shared assertions for the integration tests.
#![allow(dead_code)]

use fluxy_sensitive::{
    SensitiveSpan, SensitivityKind, SensitivityLevel, SensitivityReport, apply_masks, classify,
};

pub const HIDDEN: &str = "[••••••••]";

pub fn find_once(text: &str, raw: &str) -> (usize, usize) {
    let start = text
        .find(raw)
        .unwrap_or_else(|| panic!("{raw:?} not found in {text:?}"));
    assert!(
        text[start + raw.len()..].find(raw).is_none(),
        "{raw:?} occurs more than once in {text:?}"
    );
    (start, start + raw.len())
}

pub fn expected_level(kinds: &[SensitivityKind]) -> SensitivityLevel {
    use SensitivityKind::{
        ApiKey, BankCard, CredentialUrl, Custom, HighEntropy, Iban, Jwt, NationalId, Other, Otp,
        Password, PrivateKey, SecretAssignment,
    };
    if kinds.iter().any(|kind| {
        matches!(
            kind,
            Password
                | ApiKey
                | PrivateKey
                | Jwt
                | CredentialUrl
                | SecretAssignment
                | Custom
                | Other
                | HighEntropy
        )
    }) {
        SensitivityLevel::Secret
    } else if kinds
        .iter()
        .any(|kind| matches!(kind, BankCard | NationalId | Iban))
    {
        SensitivityLevel::Personal
    } else if kinds.iter().any(|kind| matches!(kind, Otp)) {
        SensitivityLevel::Ephemeral
    } else {
        SensitivityLevel::Normal
    }
}

/// Check every report invariant and return the report.
pub fn check(text: &str, report: &SensitivityReport) -> SensitivityReport {
    let mut kinds = Vec::new();
    let mut previous_end = 0;
    for (index, span) in report.spans.iter().enumerate() {
        assert!(
            span.start < span.end,
            "empty span in {report:?} for {text:?}"
        );
        assert!(
            span.end <= text.len(),
            "out-of-range span in {report:?} for {text:?}"
        );
        assert!(
            text.is_char_boundary(span.start) && text.is_char_boundary(span.end),
            "span not on char boundaries in {report:?} for {text:?}"
        );
        if index > 0 {
            assert!(
                previous_end <= span.start,
                "unsorted or overlapping spans in {report:?}"
            );
        }
        previous_end = span.end;
        if !kinds.contains(&span.kind) {
            kinds.push(span.kind);
        }
    }
    assert_eq!(report.kinds, kinds, "kinds order for {text:?}");
    assert_eq!(
        report.level,
        expected_level(&report.kinds),
        "level for {text:?}"
    );
    assert_ne!(
        report.level,
        SensitivityLevel::Unspecified,
        "classify never emits Unspecified for {text:?}"
    );
    assert_eq!(
        report.is_sensitive(),
        report.level != SensitivityLevel::Normal || !report.spans.is_empty(),
        "is_sensitive for {text:?}"
    );
    // apply_masks is total; calling it here also proves no panic for this input.
    let _masked = apply_masks(text, report);
    report.clone()
}

pub fn classify_checked(text: &str) -> SensitivityReport {
    let report = classify(text);
    check(text, &report)
}

pub fn assert_no_spans(text: &str) {
    let report = classify_checked(text);
    assert_eq!(
        report,
        SensitivityReport::default(),
        "expected no spans for {text:?}"
    );
    assert!(!report.is_sensitive(), "expected normal for {text:?}");
    assert_eq!(apply_masks(text, &report), text);
}

pub fn assert_one(
    text: &str,
    start: usize,
    end: usize,
    kind: SensitivityKind,
    masked: &str,
) -> SensitivityReport {
    let report = classify_checked(text);
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start,
            end,
            kind,
            mask: None
        }],
        "spans for {text:?}"
    );
    assert_eq!(report.kinds, vec![kind], "kinds for {text:?}");
    assert_eq!(report.level, expected_level(&[kind]), "level for {text:?}");
    assert!(report.is_sensitive());
    assert_eq!(
        apply_masks(text, &report),
        masked,
        "masked output for {text:?}"
    );
    report
}

pub fn assert_one_raw(
    text: &str,
    raw: &str,
    kind: SensitivityKind,
    masked: &str,
) -> SensitivityReport {
    let (start, end) = find_once(text, raw);
    assert_one(text, start, end, kind, masked)
}

pub fn assert_spans(
    text: &str,
    expected: &[(usize, usize, SensitivityKind)],
    masked: &str,
) -> SensitivityReport {
    let report = classify_checked(text);
    let spans: Vec<SensitiveSpan> = expected
        .iter()
        .map(|&(start, end, kind)| SensitiveSpan {
            start,
            end,
            kind,
            mask: None,
        })
        .collect();
    assert_eq!(report.spans, spans, "spans for {text:?}");
    let mut kinds = Vec::new();
    for &(_, _, kind) in expected {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    assert_eq!(report.kinds, kinds, "kinds for {text:?}");
    assert_eq!(report.level, expected_level(&report.kinds));
    assert_eq!(
        apply_masks(text, &report),
        masked,
        "masked output for {text:?}"
    );
    report
}
