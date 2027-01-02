//! Opt-in high-entropy heuristic: default-off behavior, thresholds, false
//! positives, priority against built-ins/custom rules/source markers, and
//! masking.

mod common;

use common::{HIDDEN, check, find_once};
use fluxy_sensitive::SensitivityKind::{ApiKey, Custom, HighEntropy, Password, SecretAssignment};
use fluxy_sensitive::SensitivityLevel::Secret;
use fluxy_sensitive::{
    CustomRule, MaskStyle, RuleMatchMode, SensitiveSpan, SensitivityReport, apply_masks, classify,
    classify_with_options, classify_with_rules, classify_with_source_mark, mask_kind,
};

/// 24 characters, mixed case and digits, Shannon entropy 4.585 bits/char.
const TOKEN: &str = "Xk9mP2vQ7rT4wZ8nB3cF6hJ1";
/// 32 characters, Shannon entropy 5.0 bits/char.
const LONG_TOKEN: &str = "aB3dE5fG7hI9jK1lM2nO4pQ6rS8tU0vW";
/// 44-character base64url-ish token.
const BASE64_TOKEN: &str = "dGhpcyBpc19hX3NlY3JldF90b2tlbl8xMjM0NTY3ODkw";
/// Base64 token with padding, which must stay part of the masked span.
const PADDED_TOKEN: &str = "Xk9mP2vQ7rT4wZ8nB3cF6hJ1==";

fn classify_high(text: &str) -> SensitivityReport {
    let report = classify_with_options(text, &[], false, true);
    check(text, &report);
    report
}

fn assert_high_no_spans(text: &str) {
    let report = classify_high(text);
    assert_eq!(
        report,
        SensitivityReport::default(),
        "expected no high-entropy spans for {text:?}"
    );
    assert_eq!(apply_masks(text, &report), text, "{text:?}");
}

fn one_span(start: usize, end: usize, kind: fluxy_sensitive::SensitivityKind) -> SensitiveSpan {
    SensitiveSpan {
        start,
        end,
        kind,
        mask: None,
    }
}

#[test]
fn high_entropy_is_off_by_default_in_every_existing_entry_point() {
    let text = format!("value {TOKEN} end");
    for report in [
        classify(&text),
        classify_with_rules(&text, &[], false),
        classify_with_source_mark(&text, false),
        classify_with_options(&text, &[], false, false),
    ] {
        assert_eq!(report, SensitivityReport::default(), "{text:?}");
    }
    // With high entropy off, a source marker still masks the token as a
    // password gap rather than as a high-entropy span.
    let marked = classify_with_source_mark(TOKEN, true);
    check(TOKEN, &marked);
    assert_eq!(marked.kinds, vec![Password]);
    assert_eq!(marked.spans.len(), 1);
    assert_eq!(marked.level, Secret);
}

#[test]
fn high_entropy_detects_mixed_tokens_and_hides_them_completely() {
    for token in [TOKEN, LONG_TOKEN, BASE64_TOKEN, PADDED_TOKEN] {
        let report = classify_high(token);
        assert_eq!(report.spans, vec![one_span(0, token.len(), HighEntropy)]);
        assert_eq!(report.kinds, vec![HighEntropy]);
        assert_eq!(report.level, Secret);
        assert_eq!(report.spans[0].mask, None);
        assert_eq!(apply_masks(token, &report), HIDDEN);
        assert_eq!(mask_kind(token, HighEntropy), HIDDEN);
    }
    let text = format!("token {TOKEN} end");
    let (start, end) = find_once(&text, TOKEN);
    let report = classify_high(&text);
    assert_eq!(report.spans, vec![one_span(start, end, HighEntropy)]);
    assert_eq!(apply_masks(&text, &report), "token [••••••••] end");
    // Punctuation and CJK text around the token keep their bytes.
    for (text, raw) in [
        (format!("({TOKEN})"), TOKEN),
        (format!("\"{TOKEN}\""), TOKEN),
        (format!("[{TOKEN}]"), TOKEN),
        (format!("令牌 {TOKEN} 结束"), TOKEN),
        (format!("value: {BASE64_TOKEN}; next"), BASE64_TOKEN),
    ] {
        let report = classify_high(&text);
        let (start, end) = find_once(&text, raw);
        assert_eq!(
            report.spans,
            vec![one_span(start, end, HighEntropy)],
            "{text:?}"
        );
        let masked = apply_masks(&text, &report);
        assert!(masked.contains(HIDDEN), "{masked:?}");
        assert!(!masked.contains(raw), "{masked:?}");
        assert!(text.is_char_boundary(report.spans[0].start));
        assert!(text.is_char_boundary(report.spans[0].end));
    }
}

#[test]
fn high_entropy_length_bounds_are_24_to_128_and_never_carve_inside_a_run() {
    let token_24 = TOKEN;
    let token_23 = &TOKEN[..23];
    let token_128 = LONG_TOKEN.repeat(4);
    let token_129 = format!("{token_128}Z");
    assert_eq!(token_24.len(), 24);
    assert_eq!(token_23.len(), 23);
    assert_eq!(token_128.len(), 128);
    assert_eq!(token_129.len(), 129);

    let report = classify_high(token_24);
    assert_eq!(report.spans, vec![one_span(0, 24, HighEntropy)]);
    let report = classify_high(&token_128);
    assert_eq!(report.spans, vec![one_span(0, 128, HighEntropy)]);

    // Too short, too long, and low-diversity strings are rejected.
    for text in [
        token_23.to_string(),
        format!("{token_23}!"),
        token_129.clone(),
        format!("x{token_129}y"),
        "a".repeat(64),
        "ab".repeat(32),
        "aB3".repeat(16),
        "aaaaBBBBccccDDDDeeee1111".to_string(),
    ] {
        assert_high_no_spans(&text);
    }
    // A 129-byte run that starts with a valid 24-byte token is one over-long
    // token and must not yield an inner match.
    assert_high_no_spans(&format!("{TOKEN}{}", "a".repeat(105)));
}

#[test]
fn high_entropy_ignores_hashes_uuids_prose_and_short_strings() {
    let samples = [
        "The quick brown fox jumps over the lazy dog and keeps running.".to_string(),
        "Please reset your password before the token expires.".to_string(),
        "electroencephalographically".to_string(),
        "internationalization".to_string(),
        "antidisestablishmentarianism".to_string(),
        "supercalifragilisticexpialidocious".to_string(),
        "pneumonoultramicroscopicsilicovolcanoconiosis".to_string(),
        "sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
        "md5: 5d41402abc4b2a76b9719d911017c592".to_string(),
        "sha1: 2aae6c35c94fcfb415dbe95f408b9ce91ee846ed".to_string(),
        "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855".to_string(),
        "550e8400-e29b-41d4-a716-446655440000".to_string(),
        "550E8400-E29B-41D4-A716-446655440000".to_string(),
        "123e4567-e89b-12d3-a456-426614174000".to_string(),
        "6ba7b8109dad11d180b400c04fd430c8".to_string(),
        "2024-01-01T00:00:00+08:00".to_string(),
        "Order 12345678 shipped".to_string(),
        "short abc123".to_string(),
        "Xk9mP2vQ7rT4wZ8nB3cF6hJ".to_string(),
        "correct horse battery staple".to_string(),
    ];
    for sample in samples {
        assert_high_no_spans(&sample);
    }
    // A UUID and a hex hash beside ordinary words are still ignored.
    assert_high_no_spans("id 550e8400-e29b-41d4-a716-446655440000 end");
    assert_high_no_spans(
        "digest e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 end",
    );
}

#[test]
fn high_entropy_does_not_flag_urls_and_filesystem_paths() {
    let samples = [
        "https://example.com/path/to/resource".to_string(),
        "https://example.com/abcdefghijklmnopqrstuvwxyz123456".to_string(),
        format!("https://cdn.example.com/assets/{LONG_TOKEN}"),
        format!("https://example.com?q={TOKEN}"),
        format!("https://example.com/search?query=token&value={BASE64_TOKEN}"),
        format!("www.example.com?q={TOKEN}"),
        "/api/v1/users/1234567890abcdef1234567890abcdef".to_string(),
        format!("src/components/{LONG_TOKEN}.ts"),
        format!("C:\\Users\\alice\\AppData\\Local\\{LONG_TOKEN}"),
        format!("https://example.com/{}/{}?x=1", "path".repeat(20), TOKEN),
        format!("{TOKEN}.name@example.com"),
        format!("{TOKEN}@example.com"),
        format!("{LONG_TOKEN}@mail.example.co.uk"),
        format!("https://example.com?q={}&v={TOKEN}", "a".repeat(70)),
        format!("https://example.com/search?q=prefix,{TOKEN}"),
        format!("https://example.com/?ids=1,2,{TOKEN}"),
        format!("https://example.com/路径，{TOKEN}"),
        format!("https://example.com/search?q=prefix;{TOKEN}"),
        format!("www.example.com/search?q=prefix,{TOKEN}"),
        format!("see https://example.com/a,{TOKEN} now"),
    ];
    for sample in samples {
        assert_high_no_spans(&sample);
    }
}

#[test]
fn high_entropy_detects_tokens_separated_from_url_or_email_fields_by_comma_or_semicolon() {
    for text in [
        format!("value={TOKEN},email=alice@example.com"),
        format!("value={TOKEN};path=/etc/passwd"),
        format!("path=/etc/passwd,value={TOKEN}"),
        format!("{TOKEN},https://example.com"),
        format!("value={TOKEN},https://example.com"),
    ] {
        let report = classify_high(&text);
        let (start, end) = find_once(&text, TOKEN);
        assert_eq!(
            report.spans,
            vec![one_span(start, end, HighEntropy)],
            "{text}"
        );
    }
}

#[test]
fn high_entropy_detects_tokens_separated_by_cjk_prose_punctuation() {
    for text in [
        format!("令牌：{TOKEN}，支持读/写"),
        format!("令牌：{TOKEN}。路径：/etc/passwd"),
        format!("值：{TOKEN}；URL：https://example.com/path"),
    ] {
        let report = classify_high(&text);
        let (start, end) = find_once(&text, TOKEN);
        assert_eq!(
            report.spans,
            vec![one_span(start, end, HighEntropy)],
            "{text}"
        );
    }
}

#[test]
fn built_in_and_custom_rules_win_over_high_entropy() {
    // A known API-key prefix wins even though the whole key is high entropy.
    let key = format!("ghp_{TOKEN}{LONG_TOKEN}");
    let text = format!("key {key} end");
    let report = classify_with_options(&text, &[], false, true);
    check(&text, &report);
    let (key_start, key_end) = find_once(&text, &key);
    assert_eq!(report.spans, vec![one_span(key_start, key_end, ApiKey)]);
    assert_eq!(report.kinds, vec![ApiKey]);

    // A built-in secret assignment wins over the heuristic on its value.
    let text = format!("password={TOKEN}");
    let report = classify_with_options(&text, &[], false, true);
    check(&text, &report);
    let (value_start, value_end) = find_once(&text, TOKEN);
    assert_eq!(
        report.spans,
        vec![one_span(value_start, value_end, SecretAssignment)]
    );
    assert_eq!(apply_masks(&text, &report), "password=[••••••••]");

    // A custom rule over the whole token is the only span.
    let whole = CustomRule {
        id: "whole".to_string(),
        name: "Whole token".to_string(),
        pattern: TOKEN.to_string(),
        mode: RuleMatchMode::Keyword,
        case_sensitive: true,
        kind: Custom,
        mask: MaskStyle::KeepEnds { head: 2, tail: 2 },
        enabled: true,
        priority: 0,
    };
    let report = classify_with_options(TOKEN, &[whole], false, true);
    check(TOKEN, &report);
    assert_eq!(report.kinds, vec![Custom]);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(report.spans[0].kind, Custom);
    assert_eq!(
        report.spans[0].mask,
        Some(MaskStyle::KeepEnds { head: 2, tail: 2 })
    );
    assert_eq!(apply_masks(TOKEN, &report), "Xk••••••J1");

    // A custom rule covering only a prefix leaves the rest to high entropy.
    let prefix = CustomRule {
        id: "prefix".to_string(),
        name: "Prefix".to_string(),
        pattern: "Xk9mP2vQ".to_string(),
        mode: RuleMatchMode::Keyword,
        case_sensitive: true,
        kind: Custom,
        mask: MaskStyle::KeepEnds { head: 2, tail: 2 },
        enabled: true,
        priority: 0,
    };
    let report = classify_with_options(TOKEN, &[prefix], false, true);
    check(TOKEN, &report);
    assert_eq!(report.kinds, vec![Custom, HighEntropy]);
    assert_eq!(
        report.spans,
        vec![
            SensitiveSpan {
                start: 0,
                end: 8,
                kind: Custom,
                mask: Some(MaskStyle::KeepEnds { head: 2, tail: 2 }),
            },
            one_span(8, TOKEN.len(), HighEntropy),
        ]
    );
    assert_eq!(apply_masks(TOKEN, &report), "Xk••••••vQ[••••••••]");
}

#[test]
fn high_entropy_fills_only_gaps_before_source_marker_gaps() {
    let text = format!("hello {TOKEN} world");
    let report = classify_with_options(&text, &[], true, true);
    check(&text, &report);
    let (token_start, token_end) = find_once(&text, TOKEN);
    assert_eq!(report.kinds, vec![Password, HighEntropy]);
    assert_eq!(report.level, Secret);
    assert_eq!(
        report.spans,
        vec![
            one_span(0, token_start, Password),
            one_span(token_start, token_end, HighEntropy),
            one_span(token_end, text.len(), Password),
        ]
    );
    assert_eq!(
        apply_masks(&text, &report),
        format!("{HIDDEN}{HIDDEN}{HIDDEN}")
    );

    // With high entropy off the same marker produces one whole password span.
    let marked = classify_with_source_mark(&text, true);
    assert_eq!(marked.kinds, vec![Password]);
    assert_eq!(marked.spans.len(), 1);
    assert_eq!(apply_masks(&text, &marked), HIDDEN);
}

#[test]
fn high_entropy_report_serializes_the_new_kind_and_keeps_invariants() {
    let report = classify_with_options(TOKEN, &[], false, true);
    check(TOKEN, &report);
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("\"kind\":\"high_entropy\""), "{json}");
    assert_eq!(report.level, Secret);
    assert_eq!(report.kinds, vec![HighEntropy]);
    assert_eq!(report.spans.len(), 1);
    assert!(report.is_sensitive());
}
