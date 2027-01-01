//! Overlap and priority: when two rules see the same bytes, the more specific
//! mask must win and the more generic candidate must be dropped.

mod common;

use common::{HIDDEN, assert_one_raw, assert_spans, find_once};
use fluxy_sensitive::SensitivityKind::{
    ApiKey, BankCard, CredentialUrl, Jwt, NationalId, Otp, PrivateKey, SecretAssignment,
};
use fluxy_sensitive::SensitivityLevel::Secret;

const JWT: &str =
    "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";

fn github_token() -> String {
    format!("ghp_{}", "A".repeat(36))
}

#[test]
fn api_key_assigned_to_a_key_name_is_masked_as_an_api_key() {
    let token = github_token();
    let text = format!("API_KEY={token}");
    assert_one_raw(&text, &token, ApiKey, "API_KEY=ghp_••••••AAAA");
}

#[test]
fn quoted_api_key_in_an_assignment_keeps_the_quotes() {
    let token = github_token();
    let text = format!("token=\"{token}\"");
    assert_one_raw(&text, &token, ApiKey, "token=\"ghp_••••••AAAA\"");
}

#[test]
fn assignment_whose_value_is_a_card_uses_the_card_mask() {
    let text = "password=4111 1111 1111 1111";
    let (start, end) = find_once(text, "4111 1111 1111 1111");
    assert_one_raw(
        text,
        "4111 1111 1111 1111",
        BankCard,
        "password=[•••• 1111]",
    );
    let report = fluxy_sensitive::classify(text);
    assert_eq!(report.spans[0].start, start);
    assert_eq!(report.spans[0].end, end);
}

#[test]
fn otp_assignment_uses_the_otp_mask_and_its_digit_count() {
    let text = "otp=123456";
    assert_one_raw(text, "123456", Otp, "otp=[••••••]");
}

#[test]
fn jwt_assignment_uses_the_jwt_mask() {
    let text = format!("token={JWT}");
    assert_one_raw(&text, JWT, Jwt, "token=[••••••••]");
    let quoted = format!("token=\"{JWT}\"");
    assert_one_raw(&quoted, JWT, Jwt, "token=\"[••••••••]\"");
}

#[test]
fn assignment_whose_value_is_a_credential_url_uses_the_url_mask() {
    let text = "payload=postgres://user:secret@host/db";
    assert_one_raw(
        text,
        "secret",
        CredentialUrl,
        "payload=postgres://user:••••@host/db",
    );
}

#[test]
fn jwt_in_a_credential_url_password_wins_over_the_url_mask() {
    let text = format!("https://user:{JWT}@host");
    assert_one_raw(&text, JWT, Jwt, "https://user:[••••••••]@host");
}

#[test]
fn api_key_in_a_credential_url_password_wins_over_the_url_mask() {
    let token = github_token();
    let text = format!("https://user:{token}@host");
    assert_one_raw(&text, &token, ApiKey, "https://user:ghp_••••••AAAA@host");
}

#[test]
fn credential_url_password_wins_over_a_card_inside_it() {
    let text = "https://user:4111111111111111@host";
    assert_one_raw(
        text,
        "4111111111111111",
        CredentialUrl,
        "https://user:••••@host",
    );
}

#[test]
fn credential_url_password_wins_over_an_otp_inside_it() {
    let text = "https://user:123456@host";
    // No OTP keyword is near the digits, so only the URL rule matches.
    assert_one_raw(text, "123456", CredentialUrl, "https://user:••••@host");
}

#[test]
fn nested_assignments_collapse_to_one_value_mask() {
    let text = "password=token=abc123";
    assert_one_raw(
        text,
        "token=abc123",
        SecretAssignment,
        "password=[••••••••]",
    );
}

#[test]
fn bearer_with_a_jwt_masks_the_jwt_and_keeps_the_scheme() {
    let text = format!("Authorization: Bearer {JWT}");
    assert_one_raw(&text, JWT, Jwt, "Authorization: Bearer [••••••••]");
}

#[test]
fn bearer_with_an_api_key_masks_the_key_and_keeps_the_scheme() {
    let token = github_token();
    let text = format!("Authorization: Bearer {token}");
    assert_one_raw(
        &text,
        &token,
        ApiKey,
        "Authorization: Bearer ghp_••••••AAAA",
    );
}

#[test]
fn bearer_with_a_spaced_card_number_masks_the_whole_card() {
    let text = "Authorization: Bearer 4111 1111 1111 1111";
    assert_one_raw(
        text,
        "4111 1111 1111 1111",
        BankCard,
        "Authorization: Bearer [•••• 1111]",
    );
}

#[test]
fn id_inside_an_assignment_uses_the_id_mask() {
    let text = "id=11010519491231002X";
    assert_one_raw(text, "11010519491231002X", NationalId, "id=[••••••••]");
}

#[test]
fn private_key_swallows_assignments_and_jwts_inside_its_body() {
    let block = format!(
        "-----BEGIN RSA PRIVATE KEY-----\npassword=hunter2\n{JWT}\nghp_{}\n-----END RSA PRIVATE KEY-----",
        "B".repeat(36)
    );
    let text = format!("start\n{block}\nend");
    assert_one_raw(&text, &block, PrivateKey, &format!("start\n{HIDDEN}\nend"));
}

#[test]
fn several_overlapping_rules_in_one_text_all_resolve_by_priority() {
    let text = format!(
        "password=4111111111111111 otp=123456 token={JWT} api=ghp_{} url=postgres://u:p@h/db",
        "C".repeat(36)
    );
    let token = format!("ghp_{}", "C".repeat(36));
    let (card_start, card_end) = find_once(&text, "4111111111111111");
    let (otp_start, otp_end) = find_once(&text, "123456");
    let (jwt_start, jwt_end) = find_once(&text, JWT);
    let (api_start, api_end) = find_once(&text, &token);
    let (url_start, _) = find_once(&text, "postgres://u:p@h/db");
    let url_start = url_start + "postgres://u:".len();
    let url_end = url_start + 1;
    let report = assert_spans(
        &text,
        &[
            (card_start, card_end, BankCard),
            (otp_start, otp_end, Otp),
            (jwt_start, jwt_end, Jwt),
            (api_start, api_end, ApiKey),
            (url_start, url_end, CredentialUrl),
        ],
        "password=[•••• 1111] otp=[••••••] token=[••••••••] api=ghp_••••••CCCC url=postgres://u:••••@h/db",
    );
    assert_eq!(report.level, Secret);
}

#[test]
fn adjacent_spans_do_not_drop_each_other() {
    let text = "password=abc123 token=def456";
    let (first_start, first_end) = find_once(text, "abc123");
    let (second_start, second_end) = find_once(text, "def456");
    assert_spans(
        text,
        &[
            (first_start, first_end, SecretAssignment),
            (second_start, second_end, SecretAssignment),
        ],
        "password=[••••••••] token=[••••••••]",
    );
}

#[test]
fn a_key_prefixed_with_an_ordinary_word_still_matches_its_secret_segment() {
    let text = "foo_password=abc123";
    assert_one_raw(text, "abc123", SecretAssignment, "foo_password=[••••••••]");
}

#[test]
fn an_assignment_extending_beyond_an_inner_mask_masks_the_uncovered_parts() {
    let text = "password=\"see 4111 1111 1111 1111 here\"";
    let report = fluxy_sensitive::classify(text);
    let masked = fluxy_sensitive::apply_masks(text, &report);
    assert!(
        masked.contains("[•••• 1111]"),
        "the inner card keeps its specific mask: {masked}"
    );
    assert!(!masked.contains("see"), "{masked}");
    assert!(!masked.contains("here"), "{masked}");
    assert!(!masked.contains("4111"), "{masked}");
    let kinds: Vec<_> = report.spans.iter().map(|span| span.kind).collect();
    assert!(kinds.contains(&BankCard), "{kinds:?}");
    assert!(kinds.contains(&SecretAssignment), "{kinds:?}");
}
