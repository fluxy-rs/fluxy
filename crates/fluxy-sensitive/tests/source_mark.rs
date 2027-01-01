//! Platform source-marker fallback: the whole clipboard value is confidential.

mod common;

use common::check;
use fluxy_sensitive::SensitivityKind::{ApiKey, Password, SecretAssignment};
use fluxy_sensitive::SensitivityLevel::{Personal, Secret};
use fluxy_sensitive::{apply_masks, classify, classify_with_source_mark};

#[test]
fn marked_plain_text_is_one_password_span_covering_the_whole_value() {
    let text = "correct horse battery staple";
    let report = classify_with_source_mark(text, true);
    assert!(report.is_sensitive());
    assert_eq!(report.level, Secret);
    assert_eq!(report.kinds, vec![Password]);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(
        (report.spans[0].start, report.spans[0].end),
        (0, text.len())
    );
    assert_eq!(report.spans[0].kind, Password);
    assert_eq!(apply_masks(text, &report), "[••••••••]");
}

#[test]
fn unmarked_text_is_unchanged_by_the_source_entry_point() {
    for text in [
        "correct horse battery staple",
        "OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz",
        "card 4111 1111 1111 1111",
        "token=ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "",
    ] {
        let plain = classify(text);
        let marked = classify_with_source_mark(text, false);
        assert_eq!(marked.level, plain.level, "{text}");
        assert_eq!(marked.kinds, plain.kinds, "{text}");
        assert_eq!(marked.spans.len(), plain.spans.len(), "{text}");
        for (left, right) in marked.spans.iter().zip(&plain.spans) {
            assert_eq!(
                (left.start, left.end, left.kind),
                (right.start, right.end, right.kind)
            );
        }
    }
}

#[test]
fn marked_text_keeps_content_kinds_and_masks_the_gaps_as_password() {
    let text = "prefix secret=abc123 suffix";
    let report = classify_with_source_mark(text, true);
    check(text, &report);
    assert!(report.kinds.contains(&SecretAssignment));
    assert!(report.kinds.contains(&Password));
    assert_eq!(report.level, Secret);
    assert_eq!(report.spans.first().unwrap().start, 0);
    assert_eq!(report.spans.last().unwrap().end, text.len());
    let masked = apply_masks(text, &report);
    assert!(masked.starts_with("[••••••••]"));
    assert!(masked.ends_with("[••••••••]"));
    assert!(!masked.contains("prefix") && !masked.contains("abc123") && !masked.contains("suffix"));
}

#[test]
fn marked_personal_data_keeps_its_higher_priority_bank_card_span() {
    // The source marker is rule 9, after the content rules. A card number the
    // bank-card rule already covers keeps its type-specific mask and level;
    // the marker only fills bytes no content rule identified.
    let text = "4111 1111 1111 1111";
    let plain = classify(text);
    assert!(!plain.spans.is_empty());
    assert_eq!(plain.level, Personal);
    let marked = classify_with_source_mark(text, true);
    assert_eq!(marked.level, Personal);
    assert_eq!(marked.kinds, plain.kinds);
    assert_eq!(marked.spans.len(), plain.spans.len());
    assert!(marked.spans.iter().all(|span| span.kind != Password));
    assert!(!apply_masks(text, &marked).contains("4111"));
    assert!(apply_masks(text, &marked).contains("1111"));
}

#[test]
fn marked_api_key_keeps_its_prefix_mask_and_hides_the_rest() {
    let text = "my key is sk-abcdefghijklmnopqrstuvwxyz";
    let report = classify_with_source_mark(text, true);
    check(text, &report);
    assert!(report.kinds.contains(&ApiKey));
    assert!(report.kinds.contains(&Password));
    let masked = apply_masks(text, &report);
    assert!(!masked.contains("my key"));
    assert!(!masked.contains("abcdefghijklmnopqrstuvwxyz"));
}

#[test]
fn marked_multibyte_text_masks_to_char_boundaries() {
    let text = "密码 hunter2 🔐 尾";
    let report = classify_with_source_mark(text, true);
    check(text, &report);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(
        (report.spans[0].start, report.spans[0].end),
        (0, text.len())
    );
    assert_eq!(apply_masks(text, &report), "[••••••••]");
}

#[test]
fn marked_value_already_covered_by_a_rule_gains_no_extra_password_span() {
    let text = "sk-abcdefghijklmnopqrstuvwxyz";
    let report = classify_with_source_mark(text, true);
    assert!(report.spans.iter().all(|span| span.kind != Password));
    assert!(report.kinds.contains(&ApiKey));
}
