//! Custom rule model, validation, sanitization, priority matching, masks, and
//! the rule-aware classification entry point.

mod common;

use common::{HIDDEN, check, find_once};
use fluxy_sensitive::{
    CustomRule, MAX_CUSTOM_RULES, MAX_MASK_KEEP, MAX_RULE_ID_CHARS, MAX_RULE_MATCHES,
    MAX_RULE_NAME_CHARS, MAX_RULE_PATTERN_CHARS, MAX_RULE_PRIORITY, MIN_RULE_PRIORITY, MaskStyle,
    RuleMatchMode, SensitiveSpan,
    SensitivityKind::{self, BankCard, Custom, Jwt, Other, Otp, Password, SecretAssignment},
    SensitivityLevel, SensitivityReport, apply_masks, classify, classify_with_rules,
    classify_with_source_mark, sanitize_custom_rules, validate_custom_rules,
};

fn make_rule(id: &str, name: &str, pattern: &str, mode: RuleMatchMode) -> CustomRule {
    CustomRule {
        id: id.to_string(),
        name: name.to_string(),
        pattern: pattern.to_string(),
        mode,
        case_sensitive: false,
        kind: Custom,
        mask: MaskStyle::Hidden,
        enabled: true,
        priority: 0,
    }
}

fn classify_one(text: &str, rule: &CustomRule) -> SensitivityReport {
    let report = classify_with_rules(text, std::slice::from_ref(rule), false);
    check(text, &report);
    report
}

// ---------------------------------------------------------------------------
// Matching modes and case handling
// ---------------------------------------------------------------------------

#[test]
fn regex_and_keyword_rules_match_and_carry_kind_and_mask() {
    let text = "project PROJ-123456 and marker ALPHA-9";
    let mut regex = make_rule("r1", "Regex", r"PROJ-[0-9]{6}", RuleMatchMode::Regex);
    regex.mask = MaskStyle::KeepEnds { head: 2, tail: 2 };
    let mut keyword = make_rule("r2", "Keyword", "ALPHA-9", RuleMatchMode::Keyword);
    keyword.kind = Other;
    let report = classify_with_rules(text, &[regex, keyword], false);
    check(text, &report);
    let (proj_start, proj_end) = find_once(text, "PROJ-123456");
    let (alpha_start, alpha_end) = find_once(text, "ALPHA-9");
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: proj_start,
                end: proj_end,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 2, tail: 2 }),
            },
            SensitiveSpan {
                start: alpha_start,
                end: alpha_end,
                kind: Other,
                mask: Some(MaskStyle::Hidden),
            },
        ]
    );
    assert_eq!(report.kinds, vec![Custom, Other]);
    assert_eq!(report.level, SensitivityLevel::Secret);
    let masked = apply_masks(text, &report);
    assert!(masked.contains("PR••••••56"), "{masked}");
    assert!(masked.contains(HIDDEN), "{masked}");
    assert!(!masked.contains("PROJ-123456"));
    assert!(!masked.contains("ALPHA-9"));
}

#[test]
fn keyword_patterns_match_literally_not_as_regex() {
    // In keyword mode `a.b+` is five literal characters, so neither `axbb`
    // nor any other regex-looking text matches; only the literal run does.
    let keyword = make_rule("kw", "Keyword", "a.b+", RuleMatchMode::Keyword);
    let text = "a.b+ literal and axbb untouched";
    let report = classify_one(text, &keyword);
    let (start, end) = find_once(text, "a.b+");
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start,
            end,
            kind: Custom,
            mask: Some(MaskStyle::Hidden),
        }]
    );
    assert_eq!(
        apply_masks(text, &report),
        format!("{HIDDEN} literal and axbb untouched")
    );

    // `\d+` in keyword mode is the literal backslash-d-plus, not a digit run.
    let escaped = make_rule("esc", "Escaped", r"\d+", RuleMatchMode::Keyword);
    let text = r"\d+ and 123";
    let report = classify_one(text, &escaped);
    let (start, end) = find_once(text, r"\d+");
    assert_eq!(report.spans.len(), 1);
    assert_eq!((report.spans[0].start, report.spans[0].end), (start, end));
    assert_eq!(apply_masks(text, &report), format!("{HIDDEN} and 123"));

    // The same pattern in regex mode is a regex: it matches `axbb`, not the
    // literal `a.b+` text.
    let regex = make_rule("re", "Regex", "a.b+", RuleMatchMode::Regex);
    let report = classify_one("axbb", &regex);
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start: 0,
            end: 4,
            kind: Custom,
            mask: Some(MaskStyle::Hidden),
        }]
    );
}

#[test]
fn keyword_case_sensitivity_is_configurable() {
    let text = "Token token TOKEN";
    let insensitive = make_rule("ins", "Insensitive", "token", RuleMatchMode::Keyword);
    let report = classify_one(text, &insensitive);
    assert_eq!(report.spans.len(), 3, "{report:?}");
    assert_eq!(report.spans[0].start, 0);
    assert_eq!(report.spans[1].start, 6);
    assert_eq!(report.spans[2].start, 12);

    let mut sensitive = insensitive.clone();
    sensitive.id = "sen".into();
    sensitive.case_sensitive = true;
    let report = classify_one(text, &sensitive);
    let (start, end) = find_once(text, "token");
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start,
            end,
            kind: Custom,
            mask: Some(MaskStyle::Hidden),
        }]
    );
}

#[test]
fn regex_case_is_controlled_by_inline_flags_not_case_sensitive() {
    let text = "Token token TOKEN";
    let mut inline = make_rule("inline", "Inline", "(?i)token", RuleMatchMode::Regex);
    // case_sensitive is documented as keyword-only and must be ignored here.
    inline.case_sensitive = true;
    let report = classify_one(text, &inline);
    assert_eq!(report.spans.len(), 3, "{report:?}");

    let mut plain = make_rule("plain", "Plain", "token", RuleMatchMode::Regex);
    plain.case_sensitive = false;
    let report = classify_one(text, &plain);
    let (start, end) = find_once(text, "token");
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start,
            end,
            kind: Custom,
            mask: Some(MaskStyle::Hidden),
        }]
    );
}

// ---------------------------------------------------------------------------
// Masks carried by custom spans
// ---------------------------------------------------------------------------

#[test]
fn custom_spans_default_to_the_hidden_mask() {
    // A keyword with no explicit mask keeps the default Hidden style, even
    // though Otp would normally render a length-bearing mask.
    let mut otp_rule = make_rule("otp", "OTP digits", "123456", RuleMatchMode::Keyword);
    otp_rule.kind = Otp;
    let report = classify_one("123456", &otp_rule);
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start: 0,
            end: 6,
            kind: Otp,
            mask: Some(MaskStyle::Hidden),
        }]
    );
    assert_eq!(report.level, SensitivityLevel::Ephemeral);
    assert_eq!(apply_masks("123456", &report), HIDDEN);

    // An explicit hidden override also hides a card-like value that would
    // normally keep its last four digits.
    let mut card = make_rule(
        "card",
        "Card-like",
        "4111 1111 1111 1112",
        RuleMatchMode::Keyword,
    );
    card.kind = BankCard;
    let text = "4111 1111 1111 1112";
    let report = classify_one(text, &card);
    assert_eq!(report.spans[0].kind, BankCard);
    assert_eq!(apply_masks(text, &report), HIDDEN);
}

#[test]
fn keep_ends_rules_mask_unicode_and_both_edges() {
    let cases: [(&str, &str, u8, u8, &str); 5] = [
        ("秘密密码", "秘密密码", 1, 1, "秘••••••码"),
        ("AB1234", "AB1234", 1, 1, "A••••••4"),
        ("abc", "abc", 2, 2, HIDDEN),
        ("hunter2", "hunter2", 0, 4, "••••••ter2"),
        ("hunter2", "hunter2", 4, 0, "hunt••••••"),
    ];
    for (text, pattern, head, tail, masked) in cases {
        let mut keyword = make_rule("keep", "Keep ends", pattern, RuleMatchMode::Keyword);
        keyword.mask = MaskStyle::KeepEnds { head, tail };
        let report = classify_one(text, &keyword);
        assert_eq!(report.spans.len(), 1, "{text:?}");
        let expected = if text.chars().count() <= usize::from(head) + usize::from(tail) {
            MaskStyle::Hidden
        } else {
            MaskStyle::KeepEnds { head, tail }
        };
        assert_eq!(report.spans[0].mask, Some(expected), "{text:?}");
        assert_eq!(apply_masks(text, &report), masked, "{text:?} {head}/{tail}");
    }
}

// ---------------------------------------------------------------------------
// Precedence between built-ins and custom rules
// ---------------------------------------------------------------------------

#[test]
fn built_in_spans_win_over_custom_rule_candidates() {
    let text = "password=hunter2";
    // The rule matches the whole assignment; the built-in SecretAssignment
    // span (9..16) keeps its bytes and only the uncovered prefix keeps the
    // custom kind and mask override. The prefix no longer owns the original
    // match's end, so its keep-ends tail is dropped instead of revealing '='.
    let mut broad = make_rule(
        "broad",
        "Whole assignment",
        r"password=\w+",
        RuleMatchMode::Regex,
    );
    broad.kind = Other;
    broad.mask = MaskStyle::KeepEnds { head: 1, tail: 1 };
    let report = classify_one(text, &broad);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 9,
                kind: Other,
                mask: Some(MaskStyle::KeepEnds { head: 1, tail: 0 }),
            },
            SensitiveSpan {
                start: 9,
                end: 16,
                kind: SecretAssignment,
                mask: None,
            },
        ]
    );
    assert_eq!(report.kinds, vec![Other, SecretAssignment]);
    // "password=" keeps only the original match's first character; its
    // interior '=' and the built-in value stay hidden.
    assert_eq!(apply_masks(text, &report), "p••••••[••••••••]");

    // A custom candidate fully inside a built-in span adds nothing.
    let inner = make_rule("inner", "Value only", "hunter2", RuleMatchMode::Keyword);
    let report = classify_one(text, &inner);
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start: 9,
            end: 16,
            kind: SecretAssignment,
            mask: None,
        }]
    );
    assert_eq!(apply_masks(text, &report), "password=[••••••••]");
}

#[test]
fn built_in_rules_beat_a_custom_rule_with_the_highest_priority() {
    let text = "OTP 123456";
    let mut custom = make_rule("digits", "Digits", "123456", RuleMatchMode::Keyword);
    custom.mask = MaskStyle::KeepEnds { head: 2, tail: 2 };
    custom.priority = MAX_RULE_PRIORITY;
    let report = classify_one(text, &custom);
    // The built-in OTP span wins and keeps the normal OTP mask, not the
    // custom KeepEnds override.
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start: 4,
            end: 10,
            kind: Otp,
            mask: None,
        }]
    );
    assert_eq!(apply_masks(text, &report), "OTP [••••••]");
}

#[test]
fn split_keep_ends_preserves_only_original_reveal_boundaries() {
    let text = "ABCDEFGHIJ OTP 123456 KLMNOPQRST";
    let mut broad = make_rule("broad", "Broad", ".+", RuleMatchMode::Regex);
    broad.mask = MaskStyle::KeepEnds { head: 2, tail: 2 };
    let report = classify_one(text, &broad);
    let otp = report
        .spans
        .iter()
        .find(|span| span.kind == Otp)
        .expect("the built-in OTP span should split the custom match");
    assert_eq!(&text[otp.start..otp.end], "123456");
    assert_eq!(apply_masks(text, &report), "AB••••••[••••••]••••••ST");

    // A short original match stays hidden as a whole even when a higher-priority
    // span splits it; its fragments must not start revealing newly exposed ends.
    let short = "abcdefghijkl";
    let mut low = make_rule("low", "Low", short, RuleMatchMode::Keyword);
    low.mask = MaskStyle::KeepEnds { head: 8, tail: 8 };
    low.priority = 0;
    let mut high = make_rule("high", "High", "jkl", RuleMatchMode::Keyword);
    high.kind = Jwt;
    high.mask = MaskStyle::Hidden;
    high.priority = 10;
    let report = classify_with_rules(short, &[low, high], false);
    check(short, &report);
    assert_eq!(
        report
            .spans
            .iter()
            .map(|span| span.mask)
            .collect::<Vec<_>>(),
        vec![Some(MaskStyle::Hidden), Some(MaskStyle::Hidden)]
    );
    assert_eq!(apply_masks(short, &report), format!("{HIDDEN}{HIDDEN}"));

    // A fragment that is shorter than the original head or tail reveal is
    // hidden completely, and interior fragments never reveal anything.
    let text = "otp 123456 tail";
    let mut wide = make_rule("wide", "Wide", ".+", RuleMatchMode::Regex);
    wide.mask = MaskStyle::KeepEnds { head: 8, tail: 8 };
    let report = classify_one(text, &wide);
    assert_eq!(
        apply_masks(text, &report),
        format!("{HIDDEN}[••••••]{HIDDEN}")
    );
}

// ---------------------------------------------------------------------------
// Priority and stable tie order
// ---------------------------------------------------------------------------

#[test]
fn higher_priority_rules_win_overlaps_and_lower_rules_fill_gaps() {
    let text = "XXabcdefYYYY";
    let mut high = make_rule("high", "High", "bcd", RuleMatchMode::Regex);
    high.kind = Jwt;
    high.priority = 10;
    high.mask = MaskStyle::KeepEnds { head: 1, tail: 1 };
    let mut low = make_rule("low", "Low", "XXabcdefYYYY", RuleMatchMode::Regex);
    low.priority = -5;
    low.mask = MaskStyle::KeepEnds { head: 2, tail: 2 };
    // The lower-priority rule is listed first; priority still decides the
    // overlap ("bcd" stays Jwt) and the lower rule fills both uncovered ends.
    // Only the original start and end fragments keep the lower rule's head and
    // tail reveals; interior characters introduced by the split stay hidden.
    let report = classify_with_rules(text, &[low, high], false);
    check(text, &report);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 3,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 2, tail: 0 }),
            },
            SensitiveSpan {
                start: 3,
                end: 6,
                kind: Jwt,
                mask: Some(MaskStyle::KeepEnds { head: 1, tail: 1 }),
            },
            SensitiveSpan {
                start: 6,
                end: 12,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 0, tail: 2 }),
            },
        ]
    );
    // The high rule keeps "bcd" (3..6); the low rule only fills the
    // uncovered 0..3 and 6..12 byte ranges. Its original head "XX" and tail
    // "YY" survive, while the interior 'a' and "def" stay masked.
    assert_eq!(apply_masks(text, &report), "XX••••••b••••••d••••••YY");
}

#[test]
fn equal_priority_rules_keep_their_input_order() {
    let text = "abcdef";
    let mut first = make_rule("first", "First", "abc", RuleMatchMode::Regex);
    first.kind = Jwt;
    let mut second = make_rule("second", "Second", "cde", RuleMatchMode::Regex);
    second.kind = Otp;
    let report = classify_with_rules(text, &[first.clone(), second.clone()], false);
    check(text, &report);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 3,
                kind: Jwt,
                mask: Some(MaskStyle::Hidden),
            },
            SensitiveSpan {
                start: 3,
                end: 5,
                kind: Otp,
                mask: Some(MaskStyle::Hidden),
            },
        ]
    );
    // Reversing the list makes the other rule own the overlapping "cd" bytes.
    let report = classify_with_rules(text, &[second, first], false);
    check(text, &report);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 2,
                kind: Jwt,
                mask: Some(MaskStyle::Hidden),
            },
            SensitiveSpan {
                start: 2,
                end: 5,
                kind: Otp,
                mask: Some(MaskStyle::Hidden),
            },
        ]
    );
}

// ---------------------------------------------------------------------------
// Disabled rules, source markers, and the no-rules equivalence
// ---------------------------------------------------------------------------

#[test]
fn disabled_rules_are_valid_but_not_matched() {
    let mut disabled = make_rule("off", "Off", "secretword", RuleMatchMode::Keyword);
    disabled.enabled = false;
    let text = "a secretword here";
    assert!(validate_custom_rules(&[disabled.clone()]).is_ok());
    let report = classify_with_rules(text, &[disabled], false);
    check(text, &report);
    assert!(report.spans.is_empty());
    assert_eq!(apply_masks(text, &report), text);

    // A disabled rule still has to be well formed; sanitize would drop it.
    let mut bad_disabled = make_rule("bad", "Bad", "(", RuleMatchMode::Regex);
    bad_disabled.enabled = false;
    assert!(validate_custom_rules(&[bad_disabled.clone()]).is_err());
    assert!(sanitize_custom_rules(vec![bad_disabled]).is_empty());

    // Enabled, the same valid rule matches.
    let mut enabled = make_rule("off", "Off", "secretword", RuleMatchMode::Keyword);
    enabled.enabled = true;
    let report = classify_with_rules(text, &[enabled], false);
    check(text, &report);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(apply_masks(text, &report), "a [••••••••] here");
}

#[test]
fn source_marker_gaps_are_filled_after_custom_rules() {
    let text = "hello world";
    let mut custom = make_rule("world", "World", "world", RuleMatchMode::Keyword);
    custom.mask = MaskStyle::KeepEnds { head: 2, tail: 2 };
    let report = classify_with_rules(text, &[custom.clone()], true);
    check(text, &report);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 6,
                kind: Password,
                mask: None,
            },
            SensitiveSpan {
                start: 6,
                end: 11,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 2, tail: 2 }),
            },
        ]
    );
    assert_eq!(report.kinds, vec![Password, Custom]);
    assert_eq!(apply_masks(text, &report), "[••••••••]wo••••••ld");

    // Without the marker only the custom rule matches.
    let report = classify_with_rules(text, &[custom], false);
    check(text, &report);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(apply_masks(text, &report), "hello wo••••••ld");
}

#[test]
fn source_marker_gaps_surround_built_in_and_custom_spans() {
    let text = "password=hunter2 and world";
    let mut custom = make_rule("world", "World", "world", RuleMatchMode::Keyword);
    custom.mask = MaskStyle::KeepEnds { head: 1, tail: 1 };
    let report = classify_with_rules(text, &[custom], true);
    check(text, &report);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 9,
                kind: Password,
                mask: None,
            },
            SensitiveSpan {
                start: 9,
                end: 16,
                kind: SecretAssignment,
                mask: None,
            },
            SensitiveSpan {
                start: 16,
                end: 21,
                kind: Password,
                mask: None,
            },
            SensitiveSpan {
                start: 21,
                end: 26,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 1, tail: 1 }),
            },
        ]
    );
    assert_eq!(
        apply_masks(text, &report),
        format!("{HIDDEN}{HIDDEN}{HIDDEN}w••••••d")
    );
}

#[test]
fn classify_equals_rules_entry_point_with_no_rules() {
    let samples = [
        "",
        "nothing sensitive here",
        "password=hunter2",
        "card 4111 1111 1111 1111",
        "id 11010519491231002X",
        "Your verification code is 482913.",
        "postgres://app:s3cretPass@db/x",
        "密码 和 é 🔐",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----",
    ];
    for text in samples {
        let plain = classify(text);
        assert_eq!(plain, classify_with_rules(text, &[], false), "{text:?}");
        assert_eq!(
            classify_with_source_mark(text, true),
            classify_with_rules(text, &[], true),
            "{text:?}"
        );
        assert_eq!(
            classify_with_source_mark(text, false),
            classify_with_rules(text, &[], false),
            "{text:?}"
        );
        check(text, &plain);
        check(text, &classify_with_source_mark(text, true));
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

#[test]
fn invalid_regex_is_rejected_with_the_compiler_message() {
    let bad = make_rule("bad", "Bad", "(", RuleMatchMode::Regex);
    let error = validate_custom_rules(std::slice::from_ref(&bad)).unwrap_err();
    assert_eq!(error.index, 0);
    assert!(error.message.contains("invalid regex"), "{error}");
    assert!(error.message.contains("unclosed group"), "{error}");
    assert_eq!(error.to_string(), format!("rule 0: {}", error.message));
    let as_error: &dyn std::error::Error = &error;
    assert!(as_error.to_string().starts_with("rule 0: "));

    // The index names the 0-based position of the bad rule.
    let good = make_rule("good", "Good", "ok", RuleMatchMode::Keyword);
    let error = validate_custom_rules(&[good, bad]).unwrap_err();
    assert_eq!(error.index, 1);
    assert!(error.to_string().starts_with("rule 1: invalid regex"));
}

#[test]
fn pattern_lengths_and_empty_matches_are_rejected() {
    for mode in [RuleMatchMode::Regex, RuleMatchMode::Keyword] {
        let empty = make_rule("empty", "Empty", "", mode);
        let error = validate_custom_rules(&[empty]).unwrap_err();
        assert_eq!(error.index, 0, "{mode:?}");
        assert!(error.message.contains("empty"), "{mode:?}: {error}");
    }
    // A pattern that can match at zero width would let iteration run without
    // consuming input, so it is rejected even when it does not match the empty
    // string at the very start.
    for pattern in [
        "a*", "(?:)", "x?", "|abc", "()", r"\b", r"a.*z|\b", "^", "$",
    ] {
        let candidate = make_rule("zero", "Zero", pattern, RuleMatchMode::Regex);
        let result = validate_custom_rules(&[candidate]);
        assert!(result.is_err(), "pattern {pattern:?} should be invalid");
        let error = result.unwrap_err();
        assert_eq!(error.index, 0, "{pattern}");
        assert!(error.message.contains("empty"), "{pattern}: {error}");
    }
    // A boundary assertion inside a pattern that still consumes text is
    // allowed: every match advances the scan.
    for pattern in ["^foo", "foo$", r"\bfoo\b"] {
        assert!(
            validate_custom_rules(&[make_rule(
                "anchored",
                "Anchored",
                pattern,
                RuleMatchMode::Regex
            )])
            .is_ok(),
            "pattern {pattern:?} should be accepted"
        );
    }

    let max_pattern = "a".repeat(MAX_RULE_PATTERN_CHARS);
    assert!(
        validate_custom_rules(&[make_rule(
            "max",
            "Max",
            &max_pattern,
            RuleMatchMode::Keyword
        )])
        .is_ok()
    );
    let too_long = "a".repeat(MAX_RULE_PATTERN_CHARS + 1);
    let error =
        validate_custom_rules(&[make_rule("long", "Long", &too_long, RuleMatchMode::Keyword)])
            .unwrap_err();
    assert!(error.message.contains("pattern"), "{error}");
    assert!(error.message.contains("256"), "{error}");

    // Limits count characters, not UTF-8 bytes.
    let wide = "密".repeat(MAX_RULE_PATTERN_CHARS);
    assert!(
        validate_custom_rules(&[make_rule("wide", "Wide", &wide, RuleMatchMode::Keyword)]).is_ok()
    );
    let too_wide = "密".repeat(MAX_RULE_PATTERN_CHARS + 1);
    assert!(
        validate_custom_rules(&[make_rule("wide", "Wide", &too_wide, RuleMatchMode::Keyword)])
            .is_err()
    );
}

#[test]
fn keep_ends_mask_bounds_are_enforced() {
    for mask in [
        MaskStyle::Hidden,
        MaskStyle::KeepEnds { head: 0, tail: 1 },
        MaskStyle::KeepEnds { head: 1, tail: 0 },
        MaskStyle::KeepEnds {
            head: MAX_MASK_KEEP,
            tail: 0,
        },
        MaskStyle::KeepEnds {
            head: 0,
            tail: MAX_MASK_KEEP,
        },
        MaskStyle::KeepEnds {
            head: MAX_MASK_KEEP,
            tail: MAX_MASK_KEEP,
        },
    ] {
        let mut candidate = make_rule("mask", "Mask", "secret", RuleMatchMode::Keyword);
        candidate.mask = mask;
        assert!(validate_custom_rules(&[candidate]).is_ok(), "{mask:?}");
    }
    for mask in [
        MaskStyle::KeepEnds { head: 0, tail: 0 },
        MaskStyle::KeepEnds {
            head: MAX_MASK_KEEP + 1,
            tail: 0,
        },
        MaskStyle::KeepEnds {
            head: 0,
            tail: MAX_MASK_KEEP + 1,
        },
        MaskStyle::KeepEnds { head: 9, tail: 1 },
        MaskStyle::KeepEnds { head: 1, tail: 9 },
        MaskStyle::KeepEnds {
            head: 255,
            tail: 255,
        },
    ] {
        let mut candidate = make_rule("mask", "Mask", "secret", RuleMatchMode::Keyword);
        candidate.mask = mask;
        let error = validate_custom_rules(&[candidate]).unwrap_err();
        assert_eq!(error.index, 0, "{mask:?}");
        assert!(error.message.contains("mask"), "{mask:?}: {error}");
    }
}

#[test]
fn priority_bounds_are_inclusive() {
    for priority in [MIN_RULE_PRIORITY, -1, 0, 1, MAX_RULE_PRIORITY] {
        let mut candidate = make_rule("p", "Priority", "x", RuleMatchMode::Keyword);
        candidate.priority = priority;
        assert!(validate_custom_rules(&[candidate]).is_ok(), "{priority}");
    }
    for priority in [
        MIN_RULE_PRIORITY - 1,
        MAX_RULE_PRIORITY + 1,
        i32::MIN,
        i32::MAX,
    ] {
        let mut candidate = make_rule("p", "Priority", "x", RuleMatchMode::Keyword);
        candidate.priority = priority;
        let error = validate_custom_rules(&[candidate]).unwrap_err();
        assert_eq!(error.index, 0, "{priority}");
        assert!(error.message.contains("priority"), "{priority}: {error}");
    }
}

#[test]
fn rule_ids_names_and_kinds_are_bounded() {
    let empty_id = make_rule("", "Name", "x", RuleMatchMode::Keyword);
    let error = validate_custom_rules(&[empty_id]).unwrap_err();
    assert!(error.message.contains("id"), "{error}");
    let long_id = "i".repeat(MAX_RULE_ID_CHARS + 1);
    let error = validate_custom_rules(&[make_rule(&long_id, "Name", "x", RuleMatchMode::Keyword)])
        .unwrap_err();
    assert!(error.message.contains("id"), "{error}");
    let max_id = "i".repeat(MAX_RULE_ID_CHARS);
    assert!(
        validate_custom_rules(&[make_rule(&max_id, "Name", "x", RuleMatchMode::Keyword)]).is_ok()
    );
    // Ids count characters, not bytes.
    let wide_id = "密".repeat(MAX_RULE_ID_CHARS);
    assert!(
        validate_custom_rules(&[make_rule(&wide_id, "Name", "x", RuleMatchMode::Keyword)]).is_ok()
    );
    let too_wide_id = "密".repeat(MAX_RULE_ID_CHARS + 1);
    assert!(
        validate_custom_rules(&[make_rule(&too_wide_id, "Name", "x", RuleMatchMode::Keyword)])
            .is_err()
    );
    let control_id = make_rule("bad\tid", "Name", "x", RuleMatchMode::Keyword);
    let error = validate_custom_rules(&[control_id]).unwrap_err();
    assert!(error.message.contains("control"), "{error}");

    for name in ["", "   ", "\t\n"] {
        let candidate = make_rule("n", name, "x", RuleMatchMode::Keyword);
        let error = validate_custom_rules(&[candidate]).unwrap_err();
        assert!(error.message.contains("name"), "{name:?}: {error}");
    }
    let max_name = "n".repeat(MAX_RULE_NAME_CHARS);
    assert!(
        validate_custom_rules(&[make_rule("n", &max_name, "x", RuleMatchMode::Keyword)]).is_ok()
    );
    let too_long_name = "n".repeat(MAX_RULE_NAME_CHARS + 1);
    let error =
        validate_custom_rules(&[make_rule("n", &too_long_name, "x", RuleMatchMode::Keyword)])
            .unwrap_err();
    assert!(error.message.contains("name"), "{error}");
    let control_name = make_rule("n", "bad\nname", "x", RuleMatchMode::Keyword);
    let error = validate_custom_rules(&[control_name]).unwrap_err();
    assert!(error.message.contains("control"), "{error}");

    let mut unspecified = make_rule("k", "Kind", "x", RuleMatchMode::Keyword);
    unspecified.kind = SensitivityKind::Unspecified;
    let error = validate_custom_rules(&[unspecified]).unwrap_err();
    assert!(error.message.contains("kind"), "{error}");
}

#[test]
fn duplicate_ids_are_rejected_at_the_second_rule() {
    let first = make_rule("same", "First", "a", RuleMatchMode::Keyword);
    let second = make_rule("same", "Second", "b", RuleMatchMode::Keyword);
    let error = validate_custom_rules(&[first, second]).unwrap_err();
    assert_eq!(error.index, 1);
    assert!(error.message.contains("duplicate"), "{error}");
    assert!(error.message.contains("same"), "{error}");
}

#[test]
fn rule_lists_are_capped_at_max_custom_rules() {
    assert!(validate_custom_rules(&[]).is_ok());
    let make = |count: usize| -> Vec<CustomRule> {
        (0..count)
            .map(|index| {
                let mut candidate =
                    make_rule(&format!("id-{index}"), "Rule", "x", RuleMatchMode::Keyword);
                candidate.pattern = format!("x{index}");
                candidate
            })
            .collect()
    };
    assert!(validate_custom_rules(&make(MAX_CUSTOM_RULES)).is_ok());
    let error = validate_custom_rules(&make(MAX_CUSTOM_RULES + 1)).unwrap_err();
    assert_eq!(error.index, MAX_CUSTOM_RULES);
    assert!(error.message.contains("at most"), "{error}");
    assert!(
        error.message.contains(&MAX_CUSTOM_RULES.to_string()),
        "{error}"
    );
}

// ---------------------------------------------------------------------------
// Sanitization
// ---------------------------------------------------------------------------

#[test]
fn sanitize_trims_names_and_drops_invalid_rules() {
    let valid = make_rule("keep", "  Keep me  ", "alpha", RuleMatchMode::Keyword);
    let bad_regex = make_rule("regex", "Bad regex", "(", RuleMatchMode::Regex);
    // An invalid rule must not reserve its id against a later valid rule.
    let bad_same_id = make_rule("reused", "Bad same id", "(", RuleMatchMode::Regex);
    let reused = make_rule("reused", "Reused", "eta", RuleMatchMode::Keyword);
    let empty_id = make_rule("", "No id", "beta", RuleMatchMode::Keyword);
    let duplicate = make_rule("keep", "Duplicate", "gamma", RuleMatchMode::Keyword);
    let mut bad_mask = make_rule("mask", "Bad mask", "delta", RuleMatchMode::Keyword);
    bad_mask.mask = MaskStyle::KeepEnds { head: 0, tail: 0 };
    let mut bad_priority = make_rule("prio", "Bad priority", "epsilon", RuleMatchMode::Keyword);
    bad_priority.priority = MAX_RULE_PRIORITY + 1;
    let bad_name = make_rule("name", "bad\nname", "zeta", RuleMatchMode::Keyword);
    let long_pattern = "a".repeat(MAX_RULE_PATTERN_CHARS + 1);
    let bad_pattern = make_rule("pattern", "Long", &long_pattern, RuleMatchMode::Regex);
    let mut disabled = make_rule("off", "Disabled", "theta", RuleMatchMode::Keyword);
    disabled.enabled = false;
    let after = make_rule("after", "After", "omega", RuleMatchMode::Keyword);

    let sanitized = sanitize_custom_rules(vec![
        valid,
        bad_regex,
        bad_same_id,
        reused,
        empty_id,
        duplicate,
        bad_mask,
        bad_priority,
        bad_name,
        bad_pattern,
        disabled,
        after,
    ]);
    assert_eq!(
        sanitized.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["keep", "reused", "off", "after"]
    );
    assert_eq!(sanitized[0].name, "Keep me");
    assert!(!sanitized[2].enabled);
    assert!(sanitized.iter().all(|r| r.name != "Duplicate"));
    // Sanitized output always satisfies strict validation.
    assert!(validate_custom_rules(&sanitized).is_ok());
}

#[test]
fn direct_classification_ignores_rules_beyond_the_list_cap() {
    let mut rules: Vec<CustomRule> = (0..MAX_CUSTOM_RULES)
        .map(|index| {
            make_rule(
                &format!("rule-{index}"),
                "Filler",
                &format!("x{index}"),
                RuleMatchMode::Keyword,
            )
        })
        .collect();
    rules.push(make_rule("late", "Late", "late", RuleMatchMode::Keyword));
    let report = classify_with_rules("late", &rules, false);
    check("late", &report);
    assert!(report.spans.is_empty());
}

#[test]
fn sanitize_caps_at_max_custom_rules_and_preserves_order() {
    let mut rules: Vec<CustomRule> = (0..MAX_CUSTOM_RULES + 5)
        .map(|index| {
            let mut candidate =
                make_rule(&format!("id-{index}"), "Rule", "x", RuleMatchMode::Keyword);
            candidate.pattern = format!("x{index}");
            candidate
        })
        .collect();
    // Invalid rules before the cap are skipped; later valid rules move up.
    rules.insert(0, make_rule("bad", "Bad", "(", RuleMatchMode::Regex));
    rules.insert(1, make_rule("", "No id", "x", RuleMatchMode::Keyword));
    let sanitized = sanitize_custom_rules(rules);
    assert_eq!(sanitized.len(), MAX_CUSTOM_RULES);
    assert!(validate_custom_rules(&sanitized).is_ok());
    assert_eq!(sanitized[0].id, "id-0");
    assert_eq!(
        sanitized[MAX_CUSTOM_RULES - 1].id,
        format!("id-{}", MAX_CUSTOM_RULES - 1)
    );
}

// ---------------------------------------------------------------------------
// Defensive matching and serde contract
// ---------------------------------------------------------------------------

#[test]
fn zero_width_patterns_are_rejected_and_skipped_defensively() {
    // `\b` does not match the empty string, but it yields zero-width matches
    // at word edges. It is rejected, and passing it straight to the classifier
    // still produces no spans instead of many zero-width candidates.
    let boundary = make_rule("boundary", "Boundary", r"\b", RuleMatchMode::Regex);
    assert!(validate_custom_rules(std::slice::from_ref(&boundary)).is_err());
    let text = "alpha beta";
    let report = classify_with_rules(text, &[boundary], false);
    check(text, &report);
    assert!(report.spans.is_empty());
    assert_eq!(apply_masks(text, &report), text);

    // The same boundary assertions inside a consuming pattern still work.
    let words = make_rule("words", "Words", r"\b\w+\b", RuleMatchMode::Regex);
    let report = classify_with_rules(text, &[words], false);
    check(text, &report);
    assert_eq!(report.spans.len(), 2);
    assert_eq!(report.spans[0].start, 0);
    assert_eq!(report.spans[0].end, 5);
    assert_eq!(report.spans[1].start, 6);
    assert_eq!(report.spans[1].end, 10);
}

#[test]
fn invalid_rules_passed_directly_are_skipped_without_panicking() {
    let good = make_rule("good", "Good", "alpha", RuleMatchMode::Keyword);
    let bad_regex = make_rule("regex", "Bad", "(", RuleMatchMode::Regex);
    let empty = make_rule("empty", "Empty", "", RuleMatchMode::Keyword);
    let zero = make_rule("zero", "Zero", "a*", RuleMatchMode::Regex);
    let mut bad_mask = make_rule("mask", "Mask", "beta", RuleMatchMode::Keyword);
    bad_mask.mask = MaskStyle::KeepEnds { head: 0, tail: 0 };
    let mut bad_priority = make_rule("prio", "Prio", "gamma", RuleMatchMode::Keyword);
    bad_priority.priority = 1000;
    let mut unspecified = make_rule("kind", "Kind", "delta", RuleMatchMode::Keyword);
    unspecified.kind = SensitivityKind::Unspecified;
    let bad_id = make_rule("", "Id", "epsilon", RuleMatchMode::Keyword);
    let bad_name = make_rule("name", "", "zeta", RuleMatchMode::Keyword);
    let text = "alpha beta gamma delta epsilon zeta";
    let report = classify_with_rules(
        text,
        &[
            bad_regex,
            empty,
            zero,
            bad_mask,
            bad_priority,
            unspecified,
            bad_id,
            bad_name,
            good,
        ],
        false,
    );
    check(text, &report);
    let (start, end) = find_once(text, "alpha");
    assert_eq!(
        report.spans,
        vec![SensitiveSpan {
            start,
            end,
            kind: Custom,
            mask: Some(MaskStyle::Hidden),
        }]
    );
}

#[test]
fn custom_rule_serde_defaults_match_the_config_contract() {
    assert_eq!(RuleMatchMode::default(), RuleMatchMode::Regex);
    let minimal: CustomRule =
        serde_json::from_str(r#"{"name":"Project keys","pattern":"PROJ-[0-9]+","kind":"custom"}"#)
            .unwrap();
    assert_eq!(minimal.id, "");
    assert_eq!(minimal.mode, RuleMatchMode::Regex);
    assert!(!minimal.case_sensitive);
    assert_eq!(minimal.mask, MaskStyle::Hidden);
    assert!(minimal.enabled);
    assert_eq!(minimal.priority, 0);

    let full = CustomRule {
        id: "rule-1".into(),
        name: "Internal project keys".into(),
        pattern: "PROJ-[0-9]{6}".into(),
        mode: RuleMatchMode::Regex,
        case_sensitive: false,
        kind: Custom,
        mask: MaskStyle::KeepEnds { head: 2, tail: 2 },
        enabled: true,
        priority: 10,
    };
    let json = serde_json::to_value(&full).unwrap();
    assert_eq!(json["mode"], "regex");
    assert_eq!(json["mask"]["type"], "keep_ends");
    assert_eq!(json["mask"]["head"], 2);
    assert_eq!(json["mask"]["tail"], 2);
    let back: CustomRule = serde_json::from_value(json).unwrap();
    assert_eq!(back, full);

    let keyword: CustomRule = serde_json::from_str(
        r#"{"id":"k","name":"Keyword","pattern":"a.b+","mode":"keyword","case_sensitive":true,"kind":"custom","mask":{"type":"hidden"},"enabled":false,"priority":-5}"#,
    )
    .unwrap();
    assert_eq!(keyword.mode, RuleMatchMode::Keyword);
    assert!(keyword.case_sensitive);
    assert!(!keyword.enabled);
    assert_eq!(keyword.priority, -5);
    assert_eq!(keyword.mask, MaskStyle::Hidden);

    // A structurally valid but out-of-policy KeepEnds mask loads so that
    // sanitization can report and drop it instead of failing the whole file.
    let bad_mask: CustomRule = serde_json::from_str(
        r#"{"id":"b","name":"Bad","pattern":"x","kind":"custom","mask":{"type":"keep_ends","head":0,"tail":0}}"#,
    )
    .unwrap();
    assert_eq!(bad_mask.mask, MaskStyle::KeepEnds { head: 0, tail: 0 });
    assert!(validate_custom_rules(&[bad_mask]).is_err());
}

#[test]
fn dense_rule_fails_closed_after_the_match_cap() {
    let rule = CustomRule {
        pattern: ".".into(),
        mask: MaskStyle::KeepEnds { head: 1, tail: 1 },
        ..make_rule("dense", "Dense", ".", RuleMatchMode::Regex)
    };
    // Start with plain characters so built-in rules leave the sample alone.
    let text = "a".repeat(MAX_RULE_MATCHES + 50);
    let report = classify_one(&text, &rule);
    assert_eq!(report.spans.len(), MAX_RULE_MATCHES + 1);
    let tail = report.spans.last().unwrap();
    assert_eq!(tail.start, MAX_RULE_MATCHES);
    assert_eq!(tail.end, text.len());
    assert_eq!(tail.kind, Custom);
    // The overflow fallback is hidden entirely, even though the rule reveals
    // ends on ordinary matches; it must not expose an unmatched suffix.
    assert_eq!(tail.mask, Some(MaskStyle::Hidden));
    // A one-character match is shorter than the rule's head+tail, so its
    // effective mask is resolved to Hidden before selection.
    assert!(
        report.spans[..MAX_RULE_MATCHES]
            .iter()
            .all(|span| span.mask == Some(MaskStyle::Hidden))
    );
    let masked = apply_masks(&text, &report);
    // Every character is covered by a hidden span: none of the source leaks.
    assert!(!masked.contains('a'));
}
