//! Mask shapes, stale-report safety, and property-style invariants over a
//! corpus of positive samples.

mod common;

use common::check;
use fluxy_sensitive::{
    MaskStyle, SensitiveSpan, SensitivityKind,
    SensitivityKind::*,
    SensitivityLevel,
    SensitivityLevel::{Normal, Secret},
    SensitivityReport, apply_masks, classify, mask_kind,
};

const HIDDEN: &str = "[••••••••]";

fn git_token() -> String {
    format!("ghp_{}", "A".repeat(36))
}

// ---------------------------------------------------------------------------
// mask_kind shapes
// ---------------------------------------------------------------------------

#[test]
fn hidden_kinds_reveal_no_characters() {
    let kinds = [
        Password,
        PrivateKey,
        Jwt,
        NationalId,
        SecretAssignment,
        Custom,
        Other,
        HighEntropy,
        Unspecified,
    ];
    for kind in kinds {
        assert_eq!(mask_kind("hunter2", kind), HIDDEN, "{kind:?}");
        assert_eq!(mask_kind("", kind), HIDDEN, "{kind:?}");
        assert_eq!(mask_kind("[••••]", kind), HIDDEN, "{kind:?}");
    }
}

#[test]
fn short_secret_masks_use_the_fixed_eight_bullets() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let key = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAK\n-----END RSA PRIVATE KEY-----";
    let cases = [
        (Password, "hunter2"),
        (PrivateKey, key),
        (Jwt, jwt),
        (NationalId, "11010519491231002X"),
        (SecretAssignment, "abc123"),
        (HighEntropy, "Xk9mP2vQ7rT4wZ8nB3cF6hJ1"),
    ];
    for (kind, raw) in cases {
        let mask = mask_kind(raw, kind);
        assert_eq!(mask, HIDDEN, "{kind:?}");
        for ch in raw.chars() {
            assert!(!mask.contains(ch), "{kind:?} mask leaked {ch:?}");
        }
    }
}

#[test]
fn otp_mask_reveals_only_the_digit_count_and_clamps() {
    assert_eq!(mask_kind("1234", Otp), "[••••]");
    assert_eq!(mask_kind("12345", Otp), "[•••••]");
    assert_eq!(mask_kind("123456", Otp), "[••••••]");
    assert_eq!(mask_kind("12345678", Otp), "[••••••••]");
    assert_eq!(mask_kind("123456789", Otp), "[•••••••••]");
    assert_eq!(
        mask_kind(&"9".repeat(12), Otp),
        format!("[{}]", "•".repeat(12))
    );
    assert_eq!(
        mask_kind(&"9".repeat(20), Otp),
        format!("[{}]", "•".repeat(12))
    );
    // Short and digit-free values clamp up to four bullets and show no chars.
    assert_eq!(mask_kind("12", Otp), "[••••]");
    assert_eq!(mask_kind("abc", Otp), "[••••]");
    assert_eq!(mask_kind("", Otp), "[••••]");
    assert_eq!(mask_kind("12a345", Otp), "[•••••]");
    for raw in ["1234", "123456", &"9".repeat(20), "12a345"] {
        let mask = mask_kind(raw, Otp);
        for ch in raw.chars() {
            assert!(!mask.contains(ch), "OTP mask leaked {ch:?}");
        }
    }
}

#[test]
fn bank_card_mask_shows_only_the_last_four_digits() {
    assert_eq!(mask_kind("4111 1111 1111 1111", BankCard), "[•••• 1111]");
    assert_eq!(mask_kind("4111-1111-1111-1234", BankCard), "[•••• 1234]");
    assert_eq!(mask_kind("4111111111111111", BankCard), "[•••• 1111]");
    assert_eq!(mask_kind("5500000000000004", BankCard), "[•••• 0004]");
    assert_eq!(mask_kind("4222222222222", BankCard), "[•••• 2222]");
    // Too few digits: reveal nothing at all.
    assert_eq!(mask_kind("411", BankCard), HIDDEN);
    assert_eq!(mask_kind("", BankCard), HIDDEN);
    assert_eq!(mask_kind("abcd", BankCard), HIDDEN);
}

#[test]
fn credential_url_mask_is_only_the_password_bullets() {
    assert_eq!(mask_kind("hunter2", CredentialUrl), "••••");
    assert_eq!(mask_kind("p:a:s:s", CredentialUrl), "••••");
    assert_eq!(mask_kind("", CredentialUrl), "••••");
}

#[test]
fn api_key_mask_shows_the_longest_known_prefix_and_last_four() {
    let full = git_token();
    assert_eq!(mask_kind(&full, ApiKey), "ghp_••••••AAAA");
    assert_eq!(
        mask_kind(&format!("sk-proj-{}", "B".repeat(16)), ApiKey),
        "sk-proj-••••••BBBB"
    );
    assert_eq!(
        mask_kind(&format!("sk-ant-{}", "C".repeat(20)), ApiKey),
        "sk-ant-••••••CCCC"
    );
    assert_eq!(
        mask_kind(&format!("sk_live_{}", "D".repeat(20)), ApiKey),
        "sk_live_••••••DDDD"
    );
    assert_eq!(
        mask_kind(&format!("github_pat_{}", "E".repeat(30)), ApiKey),
        "github_pat_••••••EEEE"
    );
    assert_eq!(
        mask_kind(&format!("xoxb-{}", "F".repeat(20)), ApiKey),
        "xoxb-••••••FFFF"
    );
    assert_eq!(
        mask_kind(&format!("AKIA{}", "G1H2J3K4L5M6N7P8"), ApiKey),
        "AKIA••••••N7P8"
    );
}

#[test]
fn api_key_mask_requires_prefix_length_plus_ten_characters() {
    // "sk-" is three characters, so thirteen characters reveal prefix and
    // suffix; twelve reveal nothing.
    assert_eq!(mask_kind("sk-abcdefghij", ApiKey), "sk-••••••ghij");
    assert_eq!(mask_kind("sk-abcdefghi", ApiKey), HIDDEN);
    // Unknown or too-short prefixes reveal nothing.
    assert_eq!(mask_kind("hunter2hunter2hunter2", ApiKey), HIDDEN);
    assert_eq!(mask_kind("ghp_short", ApiKey), HIDDEN);
    assert_eq!(mask_kind("ghp_", ApiKey), HIDDEN);
    assert_eq!(mask_kind("", ApiKey), HIDDEN);
    assert_eq!(mask_kind("xghp_abcdefghijklmnopqrst", ApiKey), HIDDEN);
    assert_eq!(mask_kind("sk-proj-abc", ApiKey), HIDDEN);
    // The threshold counts characters, not UTF-8 bytes.
    let nine_wide = format!("sk-{}", "é".repeat(9));
    assert!(nine_wide.len() > 13);
    assert_eq!(mask_kind(&nine_wide, ApiKey), HIDDEN);
}

// ---------------------------------------------------------------------------
// apply_masks on hand-built reports
// ---------------------------------------------------------------------------

fn report(level: SensitivityLevel, spans: &[(usize, usize, SensitivityKind)]) -> SensitivityReport {
    SensitivityReport {
        level,
        kinds: Vec::new(),
        spans: spans
            .iter()
            .map(|&(start, end, kind)| SensitiveSpan {
                start,
                end,
                kind,
                mask: None,
            })
            .collect(),
    }
}

fn report_with_mask(
    spans: &[(usize, usize, SensitivityKind, Option<MaskStyle>)],
) -> SensitivityReport {
    SensitivityReport {
        level: Secret,
        kinds: Vec::new(),
        spans: spans
            .iter()
            .map(|&(start, end, kind, mask)| SensitiveSpan {
                start,
                end,
                kind,
                mask,
            })
            .collect(),
    }
}

#[test]
fn empty_report_and_empty_text_are_unchanged() {
    let text = "nothing to mask here";
    assert_eq!(apply_masks(text, &SensitivityReport::default()), text);
    assert_eq!(apply_masks("", &SensitivityReport::default()), "");
    assert_eq!(
        apply_masks("", &report(Secret, &[(0, 0, SecretAssignment)])),
        ""
    );
}

#[test]
fn report_level_does_not_gate_masking() {
    let text = "password=hunter2";
    let span = (9, 16, SecretAssignment);
    // A Normal level with a span still gets masked.
    let stale = report(Normal, &[span]);
    assert!(stale.is_sensitive());
    assert_eq!(apply_masks(text, &stale), "password=[••••••••]");
    // A Secret level without spans does not invent masks.
    let empty = report(Secret, &[]);
    assert!(empty.is_sensitive());
    assert_eq!(apply_masks(text, &empty), text);
}

#[test]
fn unsorted_spans_are_applied_in_text_order() {
    let text = "0123456789";
    let result = apply_masks(
        text,
        &report(
            SensitivityLevel::Secret,
            &[(7, 9, SecretAssignment), (1, 3, SecretAssignment)],
        ),
    );
    assert_eq!(result, "0[••••••••]3456[••••••••]9");
}

#[test]
fn overlapping_spans_keep_the_earliest_and_skip_the_rest() {
    let text = "0123456789";
    // (1, 4) is an OTP of three digits (clamped to four bullets); it overlaps
    // (2, 5), which must be skipped.
    let result = apply_masks(
        text,
        &report(
            SensitivityLevel::Ephemeral,
            &[(2, 5, SecretAssignment), (1, 4, Otp)],
        ),
    );
    assert_eq!(result, "0[••••]456789");

    // Same start: the longer span is chosen, so the contained one is skipped.
    let result = apply_masks(
        text,
        &report(
            SensitivityLevel::Secret,
            &[(2, 5, Otp), (2, 8, SecretAssignment)],
        ),
    );
    assert_eq!(result, "01[••••••••]89");
}

#[test]
fn duplicate_and_adjacent_spans_are_handled() {
    let result = apply_masks(
        "abcdef",
        &report(SensitivityLevel::Secret, &[(0, 3, Otp), (0, 3, Otp)]),
    );
    assert_eq!(result, "[••••]def");

    let result = apply_masks(
        "abcdef",
        &report(SensitivityLevel::Secret, &[(0, 3, Otp), (3, 6, BankCard)]),
    );
    assert_eq!(result, "[••••][••••••••]");

    // The wider span at the same start swallows the narrow one.
    let result = apply_masks(
        "0123456789",
        &report(
            SensitivityLevel::Secret,
            &[(3, 5, Otp), (0, 10, SecretAssignment)],
        ),
    );
    assert_eq!(result, HIDDEN);
}

#[test]
fn out_of_range_and_empty_spans_are_skipped_without_panicking() {
    let text = "short text";
    let spans = [
        (0, 999, SecretAssignment),
        (50, 70, ApiKey),
        (11, 11, Otp),
        (8, 3, BankCard),
        (12, 13, Otp),
        (5, 5, Jwt),
    ];
    let result = apply_masks(text, &report(Secret, &spans));
    assert_eq!(result, text);

    let result = apply_masks(
        text,
        &report(Secret, &[(0, 999, SecretAssignment), (0, 5, Otp)]),
    );
    assert_eq!(result, "[••••] text");
}

#[test]
fn spans_off_character_boundaries_are_skipped_without_panicking() {
    let text = "éa"; // é is two bytes: [0, 2), a is [2, 3)
    for spans in [
        vec![(0, 1, SecretAssignment)],
        vec![(1, 2, SecretAssignment)],
        vec![(0, 1, Otp), (1, 3, BankCard)],
        vec![(1, 3, Otp), (0, 1, SecretAssignment)],
    ] {
        assert_eq!(
            apply_masks(text, &report(Secret, &spans)),
            text,
            "{spans:?}"
        );
    }
    // Valid boundaries on the same string work exactly.
    assert_eq!(
        apply_masks(text, &report(Secret, &[(0, 2, Otp)])),
        "[••••]a"
    );
    assert_eq!(
        apply_masks(text, &report(Secret, &[(2, 3, Otp)])),
        "é[••••]"
    );
    assert_eq!(
        apply_masks(text, &report(Secret, &[(0, 2, Otp), (2, 3, Otp)])),
        "[••••][••••]"
    );
}

#[test]
fn apply_masks_never_panics_for_any_byte_range_on_multibyte_text() {
    let text = "aé🔐b验证码12";
    let kinds = [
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
    ];
    for start in 0..=text.len() {
        for end in 0..=text.len() {
            for kind in kinds {
                let report = report(Secret, &[(start, end, kind)]);
                let masked = apply_masks(text, &report);
                let _ = masked;
            }
        }
    }
}

#[test]
fn apply_masks_never_panics_for_pairs_of_arbitrary_ranges() {
    let text = "é🔐ab验证12";
    for first_start in 0..=text.len() {
        for first_end in 0..=text.len() {
            for second_start in 0..=text.len() {
                let spans = [
                    (first_start, first_end, SecretAssignment),
                    (second_start, text.len(), Otp),
                ];
                let masked = apply_masks(text, &report(Secret, &spans));
                let _ = masked;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Per-span mask overrides
// ---------------------------------------------------------------------------

fn keep_ends_mask(value: &str, head: u8, tail: u8) -> String {
    apply_masks(
        value,
        &report_with_mask(&[(
            0,
            value.len(),
            Custom,
            Some(MaskStyle::KeepEnds { head, tail }),
        )]),
    )
}

#[test]
fn hidden_override_hides_kinds_that_normally_reveal_characters() {
    for (value, kind) in [
        ("4111 1111 1111 1111", BankCard),
        ("DE89 3704 0044 0532 0130 00", Iban),
        ("123456", Otp),
        ("sk-abcdefghij", ApiKey),
    ] {
        let hidden = report_with_mask(&[(0, value.len(), kind, Some(MaskStyle::Hidden))]);
        assert_eq!(apply_masks(value, &hidden), HIDDEN, "{kind:?}");
        // Without an override the kind keeps its normal mask.
        let normal = report_with_mask(&[(0, value.len(), kind, None)]);
        assert_eq!(
            apply_masks(value, &normal),
            mask_kind(value, kind),
            "{kind:?}"
        );
    }
}

#[test]
fn keep_ends_mask_reveals_only_the_requested_ends() {
    assert_eq!(keep_ends_mask("hunter2", 2, 2), "hu••••••r2");
    assert_eq!(keep_ends_mask("hunter2", 0, 4), "••••••ter2");
    assert_eq!(keep_ends_mask("hunter2", 4, 0), "hunt••••••");
    assert_eq!(keep_ends_mask("hunter2", 0, 0), HIDDEN);
    assert_eq!(keep_ends_mask("hunter2", 1, 1), "h••••••2");
    // The ends count Unicode characters, not bytes.
    assert_eq!(keep_ends_mask("密码abc", 1, 1), "密••••••c");
    assert_eq!(keep_ends_mask("a验证码b", 1, 1), "a••••••b");
    assert_eq!(keep_ends_mask("🔐🔑abc🔒", 2, 1), "🔐🔑••••••🔒");
    // The maximum keep on each end still hides the middle of a longer value.
    assert_eq!(
        keep_ends_mask("abcdefghijklmnopq", 8, 8),
        "abcdefgh••••••jklmnopq"
    );
    assert_eq!(keep_ends_mask("abcdefghijklmnop", 8, 8), HIDDEN);
}

#[test]
fn keep_ends_mask_never_reveals_the_whole_value() {
    for (value, head, tail) in [
        ("abc", 2, 2),
        ("abcd", 2, 2),
        ("abcd", 4, 0),
        ("abcd", 0, 4),
        ("a", 1, 0),
        ("a", 0, 1),
        ("a", 1, 1),
        ("密", 1, 0),
        ("密码", 2, 0),
        ("密码", 0, 2),
        ("🔐", 1, 0),
        ("abcdefgh", 8, 0),
        ("abcdefgh", 0, 8),
    ] {
        assert_eq!(
            keep_ends_mask(value, head, tail),
            HIDDEN,
            "{value:?} {head}/{tail}"
        );
    }
    // One character beyond the kept ends starts revealing again.
    assert_eq!(keep_ends_mask("abcde", 2, 2), "ab••••••de");
    assert_eq!(keep_ends_mask("ab", 1, 0), "a••••••");
    assert_eq!(keep_ends_mask("密码", 1, 0), "密••••••");
    assert_eq!(keep_ends_mask("密码", 0, 1), "••••••码");
    assert_eq!(keep_ends_mask("abcdefghi", 8, 0), "abcdefgh••••••");
}

#[test]
fn mask_overrides_survive_span_ordering_and_duplicate_resolution() {
    let text = "0123456789";
    let masked = apply_masks(
        text,
        &report_with_mask(&[
            (
                7,
                9,
                BankCard,
                Some(MaskStyle::KeepEnds { head: 1, tail: 0 }),
            ),
            (1, 3, SecretAssignment, Some(MaskStyle::Hidden)),
            (2, 5, Otp, Some(MaskStyle::Hidden)),
        ]),
    );
    assert_eq!(masked, "0[••••••••]34567••••••9");

    // The wider span at the same start wins and keeps its override.
    let masked = apply_masks(
        text,
        &report_with_mask(&[
            (2, 5, Otp, Some(MaskStyle::Hidden)),
            (
                2,
                8,
                SecretAssignment,
                Some(MaskStyle::KeepEnds { head: 2, tail: 2 }),
            ),
        ]),
    );
    assert_eq!(masked, "0123••••••6789");
}

// ---------------------------------------------------------------------------
// Properties over a corpus of positive samples
// ---------------------------------------------------------------------------

#[test]
fn every_positive_sample_hides_every_span_and_keeps_report_invariants() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let token = git_token();
    let block =
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA7bq98Qq1\n-----END RSA PRIVATE KEY-----";
    let samples: Vec<(String, String)> = vec![
        (block.to_string(), block.to_string()),
        (format!("token {jwt} end"), jwt.to_string()),
        (format!("key {token} end"), token.clone()),
        (
            "postgres://app:s3cretPass@db:5432/x".to_string(),
            "s3cretPass".to_string(),
        ),
        (
            "card 4111 1111 1111 1111 end".to_string(),
            "4111 1111 1111 1111".to_string(),
        ),
        (
            "id 11010519491231002X end".to_string(),
            "11010519491231002X".to_string(),
        ),
        (
            "Your verification code is 482913.".to_string(),
            "482913".to_string(),
        ),
        ("password=hunter2".to_string(), "hunter2".to_string()),
        (
            "client_secret = \"s3cr3t!\"".to_string(),
            "s3cr3t!".to_string(),
        ),
        (
            "Authorization: Bearer opaque-token-123".to_string(),
            "opaque-token-123".to_string(),
        ),
    ];
    for (text, raw) in &samples {
        let report = classify(text);
        check(text, &report);
        assert!(report.is_sensitive(), "{text:?}");
        assert!(!report.spans.is_empty(), "{text:?}");
        let masked = apply_masks(text, &report);
        assert_ne!(&masked, text, "{text:?}");
        assert!(
            !masked.contains(raw.as_str()),
            "masked {masked:?} leaks {raw:?}"
        );
        assert!(masked.contains('•'), "{masked:?}");
        for span in &report.spans {
            let value = &text[span.start..span.end];
            assert!(
                !masked.contains(value),
                "masked {masked:?} still contains span value {value:?} ({:?})",
                span.kind
            );
            let mask = mask_kind(value, span.kind);
            assert_ne!(mask, value, "{:?}", span.kind);
            assert!(masked.contains(&mask), "{masked:?} lacks {mask:?}");
        }
    }
}

#[test]
fn a_multi_kind_sample_hides_every_span_value() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let token = git_token();
    let text = format!(
        "jwt {jwt} id 11010519491231002X card 4111 1111 1111 1111 api {token} password=hunter2 otp 654321"
    );
    let report = classify(&text);
    check(&text, &report);
    assert_eq!(report.level, Secret);
    assert_eq!(report.spans.len(), 6);
    let masked = apply_masks(&text, &report);
    for span in &report.spans {
        let value = &text[span.start..span.end];
        assert!(
            !masked.contains(value),
            "masked {masked:?} still contains {value:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// One MiB input
// ---------------------------------------------------------------------------

#[test]
fn one_mebibyte_of_text_with_secrets_is_classified_and_masked() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let filler = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ";
    let mut text = String::with_capacity(1024 * 1024 + 256);
    text.push_str("token=startsecret123 ");
    while text.len() < 1024 * 1024 {
        text.push_str(filler);
    }
    text.push_str(&format!(" card 4111 1111 1111 1111 验证码 123456 {jwt} "));
    assert!(text.len() >= 1024 * 1024);

    let report = classify(&text);
    check(&text, &report);
    assert_eq!(report.spans.len(), 4, "{report:?}");
    assert_eq!(report.kinds, vec![SecretAssignment, BankCard, Otp, Jwt]);
    let masked = apply_masks(&text, &report);
    assert!(!masked.contains("startsecret123"));
    assert!(!masked.contains("4111 1111 1111 1111"));
    assert!(!masked.contains("123456"));
    assert!(!masked.contains(jwt));
    assert!(masked.starts_with("token=[••••••••] Lorem ipsum"));
}
#[test]
fn unterminated_templates_on_one_long_line_do_not_go_quadratic() {
    // Each pattern has an opening template delimiter and no closing one. A
    // naive scan to the end of the line for every occurrence would be
    // quadratic and hang this test; the bounded scan keeps it linear.
    for pattern in ["a={{ ", "a=${ ", "a=< "] {
        let text = pattern.repeat(20_000);
        assert!(text.len() > 50_000);
        let report = classify(&text);
        assert!(report.spans.is_empty(), "{pattern:?} -> {report:?}");
        assert_eq!(apply_masks(&text, &report), text);
    }
}

#[test]
fn dense_secret_assignments_do_not_make_selection_quadratic() {
    let text = "pwd=abcd ".repeat(20_000);
    let report = classify(&text);
    assert_eq!(report.spans.len(), 20_000, "{:?}", report.spans.len());
    let masked = apply_masks(&text, &report);
    assert!(!masked.contains("abcd"));
    assert!(masked.starts_with("pwd=[••••••••] "));
}

#[test]
fn repeated_api_key_assignments_do_not_rescan_earlier_candidates() {
    let unit = format!("token=ghp_{}=", "A".repeat(20));
    let units = 4_000;
    let text = unit.repeat(units);
    let report = classify(&text);
    check(&text, &report);
    let masked = apply_masks(&text, &report);
    assert!(
        !masked.contains(&format!("ghp_{}", "A".repeat(20))),
        "the key body must be masked"
    );
    // Every unit must yield both the ApiKey span and the trailing '=' covered
    // by the secret-assignment candidate; the unit test counterpart also
    // bounds the overlap work so the old quadratic selection cannot pass.
    assert_eq!(report.spans.len(), units * 2);
    assert_eq!(
        report
            .spans
            .iter()
            .filter(|span| span.kind == SecretAssignment)
            .count(),
        units
    );
}

#[test]
fn repeated_placeholder_values_do_not_rescan_the_suffix() {
    // A cached outer token ends only at a delimiter. These repeats all sit in
    // one long token, so nested matches must be resolved inside the cached
    // range instead of walking the suffix again. The unit test
    // repeated_placeholder_prefixes_do_not_reparse_the_suffix bounds that work
    // directly; this checks the public outcome at the same scale.
    for unit in ["a=%a=", "a=$a=", "a=<a=", "a=${a=", "a={{a="] {
        let text = unit.repeat(20_000);
        let report = classify(&text);
        assert_eq!(report.spans.len(), 0, "{unit}");
        assert!(!report.is_sensitive(), "{unit}");
    }
}
