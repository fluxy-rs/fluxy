//! Boundary, Unicode, and long-offset behaviour: matches adjacent to CJK and
//! emoji, spans across the 160-character preview boundary, and byte-safe
//! masking throughout.

mod common;

use common::{check, find_once};
use fluxy_sensitive::SensitivityKind::{
    ApiKey, BankCard, CredentialUrl, NationalId, Otp, SecretAssignment,
};
use fluxy_sensitive::SensitivityLevel::Secret;
use fluxy_sensitive::{apply_masks, classify};

fn github_token() -> String {
    format!("ghp_{}", "A".repeat(36))
}

#[test]
fn api_key_adjacent_to_cjk_is_detected() {
    let token = github_token();
    let text = format!("密钥{token}结尾");
    common::assert_one_raw(&text, &token, ApiKey, "密钥ghp_••••••AAAA结尾");
}

#[test]
fn card_adjacent_to_cjk_and_full_width_punctuation_is_detected() {
    let card = "4111 1111 1111 1111";
    let text = format!("卡号{card}。");
    common::assert_one_raw(&text, card, BankCard, "卡号[•••• 1111]。");
}

#[test]
fn assignment_key_boundaries_accept_leading_underscore_and_hyphen_names() {
    let cases = [
        ("_password=abc123", "_password=[••••••••]"),
        ("foo-password=abc123", "foo-password=[••••••••]"),
        ("api-key=abc123", "api-key=[••••••••]"),
        ("x_api_key=abc123", "x_api_key=[••••••••]"),
        ("__token__=abc123", "__token__=[••••••••]"),
    ];
    for (text, masked) in cases {
        common::assert_one_raw(text, "abc123", SecretAssignment, masked);
    }
}

#[test]
fn spans_crossing_the_160_character_boundary_are_masked_whole() {
    let card = "4111 1111 1111 1111";

    // ASCII: 155 chars + a space means the card starts at char 156 and ends
    // after char 160.
    let prefix = "x".repeat(155);
    let text = format!("{prefix} {card} suffix");
    let (start, end) = find_once(&text, card);
    assert!(start < 160 && end > 160, "{start}..{end}");
    assert!(text[..start].chars().count() < 160);
    assert!(text[..end].chars().count() > 160);
    common::assert_one_raw(
        &text,
        card,
        BankCard,
        &format!("{prefix} [•••• 1111] suffix"),
    );

    // CJK: 155 three-byte characters put the byte offset well past 160, and
    // the card still starts before char 160 and ends after it.
    let prefix = "密".repeat(155);
    let text = format!("{prefix} {card} 尾");
    let (start, end) = find_once(&text, card);
    assert!(start > 160 && end > start, "{start}..{end}");
    assert!(text[..start].chars().count() < 160);
    assert!(text[..end].chars().count() > 160);
    common::assert_one_raw(&text, card, BankCard, &format!("{prefix} [•••• 1111] 尾"));

    // An API key that starts just before char 160 and ends after it.
    let token = github_token();
    let prefix = "y".repeat(150);
    let text = format!("{prefix} {token} end");
    let (start, end) = find_once(&text, &token);
    assert!(start < 160 && end > 160, "{start}..{end}");
    common::assert_one_raw(
        &text,
        &token,
        ApiKey,
        &format!("{prefix} ghp_••••••AAAA end"),
    );
}

#[test]
fn combining_marks_and_zwj_emoji_keep_offsets_on_character_boundaries() {
    let text = "cafe\u{301} 验证码 123456";
    common::assert_one_raw(text, "123456", Otp, "cafe\u{301} 验证码 [••••••]");

    let text = "👨‍👩‍👧‍👦 password=abc123";
    common::assert_one_raw(text, "abc123", SecretAssignment, "👨‍👩‍👧‍👦 password=[••••••••]");
}

#[test]
fn a_text_mixing_every_kind_with_emoji_and_cjk_masks_exactly() {
    let token = github_token();
    let text = format!(
        "🔑 API_KEY={token} 🔒 password=hunter2 🧾 4111 1111 1111 1111 🪪 11010519491231002X 📱 验证码 123456 🔗 https://u:s3cret@h/p"
    );
    let report = classify(&text);
    check(&text, &report);
    assert_eq!(report.spans.len(), 6, "{report:?}");
    assert_eq!(
        report.kinds,
        vec![
            ApiKey,
            SecretAssignment,
            BankCard,
            NationalId,
            Otp,
            CredentialUrl
        ]
    );
    assert_eq!(report.level, Secret);
    for span in &report.spans {
        assert!(text.is_char_boundary(span.start));
        assert!(text.is_char_boundary(span.end));
    }
    assert_eq!(
        apply_masks(&text, &report),
        "🔑 API_KEY=ghp_••••••AAAA 🔒 password=[••••••••] 🧾 [•••• 1111] 🪪 [••••••••] 📱 验证码 [••••••] 🔗 https://u:••••@h/p"
    );
}

#[test]
fn masking_stays_byte_safe_with_multibyte_text_on_both_sides() {
    let text = "左侧🔐 验证码 123456 ✅右侧";
    let report = classify(text);
    check(text, &report);
    assert_eq!(apply_masks(text, &report), "左侧🔐 验证码 [••••••] ✅右侧");
}
