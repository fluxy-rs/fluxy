//! Negative coverage: prose, lookalikes, placeholders, and invalid checksums
//! must produce no spans at all.

mod common;

use common::{assert_no_spans, find_once};
use fluxy_sensitive::SensitivityKind::{Otp, SecretAssignment};
use fluxy_sensitive::{apply_masks, classify};

// ---------------------------------------------------------------------------
// Prose and ordinary data
// ---------------------------------------------------------------------------

#[test]
fn prose_mentioning_secret_words_without_an_assignment_is_not_sensitive() {
    let samples = [
        "Please reset your password before the token expires.",
        "The secret to good code is consistency.",
        "A token of appreciation for the whole team.",
        "Password managers help people keep accounts safe.",
        "Never share your password or token with anyone.",
        "Your account is protected by a password and a security question.",
        "Use a strong password; never reuse it.",
        "This document describes password hashing and token rotation.",
        "The key insight: consistency matters.",
        "A good API design keeps the key out of the URL.",
        "Verification is important; so is verification code handling.",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn hashes_uuids_and_timestamps_are_not_flagged() {
    let samples = [
        "sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "md5: 5d41402abc4b2a76b9719d911017c592",
        "sha1: 2aae6c35c94fcfb415dbe95f408b9ce91ee846ed",
        "550e8400-e29b-41d4-a716-446655440000",
        "123e4567-e89b-12d3-a456-426614174000",
        "2027-01-01T15:21:46+08:00",
        "2024-01-01 00:00:00",
        "1735689600",
        "1735689600000",
        "Order 12345678 shipped",
        "order #2024010100001",
        "ticket 20240101000000001",
        "log at 1700000000000 ms",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn email_phone_and_postal_addresses_are_not_detected() {
    let samples = [
        "alice@example.com",
        "+1 (555) 010-9999",
        "123 Main Street, Springfield",
        "邮编 100000",
        "Call 010-12345678 for support",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

// ---------------------------------------------------------------------------
// Bank cards
// ---------------------------------------------------------------------------

#[test]
fn long_numbers_failing_luhn_are_not_cards() {
    let samples = [
        "payment reference 4111 1111 1111 1112",
        "reference 1234567890123456",
        "reference 123456789012345678",
        "reference 1234 5678 9012 3456",
        "reference 4222 2222 2222 2223",
        "reference 4111 1111 1111 11115",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn cards_inside_longer_digit_runs_are_not_matched() {
    let samples = [
        // 20 digits: the card at the front is part of a longer run.
        "ref 41111111111111111111 end",
        // 17-digit runs that fail Luhn.
        "ref 41111111111111115 end",
        "ref 94111111111111111 end",
        "ref 4111 1111 1111 1111 5 end",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn cards_adjacent_to_letters_or_split_by_bad_delimiters_are_not_matched() {
    let samples = [
        "A4111 1111 1111 1111",
        "4111111111111111A",
        "x4111 1111 1111 1111y",
        "4111  1111  1111  1111",
        "4111 -1111 1111 1111",
        "4111--1111-1111-1111",
        "4111_1111_1111_1111",
        "4111.1111.1111.1111",
        "4111/1111/1111/1111",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

// ---------------------------------------------------------------------------
// Chinese resident IDs
// ---------------------------------------------------------------------------

#[test]
fn ids_with_bad_checksums_are_not_detected() {
    let samples = [
        "id 110105194912310021 ok",  // checksum should be X
        "id 11010519491231002A ok",  // not a digit or X
        "id 11010519491231002X1 ok", // trailing alphanumeric
        "A11010519491231002X ok",
        "id 11010519491231002 ok", // only 17 digits
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn ids_with_impossible_birth_dates_are_not_detected() {
    let samples = [
        "id 110105199013010026 ok", // month 13
        "id 110105199001320027 ok", // day 32
        "id 110105199004310027 ok", // April 31
        "id 110105200102290037 ok", // 2001 is not a leap year
        "id 440301190002290035 ok", // 1900 is not a leap year
        "id 440301189912310092 ok", // year below 1900
        "id 440301210001010105 ok", // year above 2099
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn ids_with_unknown_province_codes_are_not_detected() {
    let samples = [
        "id 160105194912310029 ok",
        "id 720105194912310023 ok",
        "id 830105194912310029 ok",
        "id 910105194912310029 ok",
        "id 990105199001010014 ok",
        "id 000105194912310024 ok",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

// ---------------------------------------------------------------------------
// OTPs
// ---------------------------------------------------------------------------

#[test]
fn standalone_digits_without_context_are_not_otp() {
    let samples = [
        "123456",
        "Order 123456 shipped",
        "订单号 12345678 已发货",
        "Meeting room 654321",
        "invoice 123456",
        "邮编 100000",
        "数量 1234",
        "room 12345678",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn digits_next_to_unrelated_words_are_not_otp() {
    let samples = [
        "The barcode 123456",
        "decode 123456",
        "zipcode 123456",
        "The passcode hint is not here",
        "code 123",
        "OTP 123456789",
        "OTP 1735689600000",
        "code abc123456",
        "code 123456abc",
        "code123456",
        "验证码 １２３４５６",
        "OTP 12ab34",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn otp_context_is_measured_in_unicode_chars_and_bounded_at_32() {
    // "otp " + 27 filler + " " = 32 chars before the digits: the keyword is at
    // the very edge of the window and is followed by a space so it is a word.
    for filler in ["x", "验"] {
        let near = format!("otp {} 123456", filler.repeat(27));
        let report = classify(&near);
        assert_eq!(report.spans.len(), 1, "{near:?}");
        let (start, end) = find_once(&near, "123456");
        assert_eq!((report.spans[0].start, report.spans[0].end), (start, end));
        assert_eq!(report.spans[0].kind, Otp);

        // One more char pushes "otp" out of the window.
        let far = format!("otp {} 123456", filler.repeat(28));
        assert_no_spans(&far);

        // The same window after the digits: " " + 27 filler + " otp" = 32.
        let near_after = format!("123456 {} otp", filler.repeat(27));
        assert_eq!(classify(&near_after).spans.len(), 1, "{near_after:?}");
        let far_after = format!("123456 {} otp", filler.repeat(28));
        assert_no_spans(&far_after);
    }
    // A CJK ideograph counts as one character, not as its three UTF-8 bytes.
    let near_cjk = format!("otp {} 123456", "验".repeat(27));
    assert!(near_cjk.len() > 80);
    assert_eq!(classify(&near_cjk).spans.len(), 1);
    assert_no_spans(&format!("otp {} 123456", "验".repeat(28)));
}

// ---------------------------------------------------------------------------
// API key lookalikes
// ---------------------------------------------------------------------------

#[test]
fn api_key_lookalikes_below_minimum_length_are_not_matched() {
    let samples = [
        "ghp_short".to_string(),
        "sk-short".to_string(),
        "AKIA123".to_string(),
        "AIzaShort".to_string(),
        "xoxb-short".to_string(),
        "npm_short".to_string(),
        "hf_short".to_string(),
        "github_pat_short".to_string(),
        "glpat-short".to_string(),
        "ya29.short".to_string(),
        "pypi-short".to_string(),
        format!("ghp_{}", "A".repeat(19)),
        format!("github_pat_{}", "A".repeat(19)),
        format!("glpat-{}", "A".repeat(15)),
        format!("sk-ant-{}", "A".repeat(15)),
        format!("sk-proj-{}", "A".repeat(15)),
        format!("sk_live_{}", "A".repeat(15)),
        format!("sk_test_{}", "A".repeat(15)),
        format!("rk_live_{}", "A".repeat(15)),
        format!("sk-{}", "A".repeat(15)),
        format!("xoxb-{}", "A".repeat(9)),
        format!("xoxp-{}", "A".repeat(9)),
        format!("xoxa-{}", "A".repeat(9)),
        format!("xoxr-{}", "A".repeat(9)),
        format!("xoxs-{}", "A".repeat(9)),
        format!("ya29.{}", "A".repeat(19)),
        format!("AIza{}", "A".repeat(29)),
        format!("npm_{}", "A".repeat(19)),
        format!("pypi-{}", "A".repeat(19)),
        format!("hf_{}", "A".repeat(19)),
        format!("gho_{}", "A".repeat(19)),
        format!("ghu_{}", "A".repeat(19)),
        format!("ghs_{}", "A".repeat(19)),
        format!("ghr_{}", "A".repeat(19)),
    ];
    for sample in samples {
        assert_no_spans(&format!("key {sample} end"));
    }
}

#[test]
fn api_keys_embedded_in_longer_tokens_are_not_matched() {
    let token = format!("ghp_{}", "A".repeat(36));
    let samples = [
        format!("x{token}"),
        format!("_{token}"),
        format!("-{token}"),
        format!("9{token}"),
        format!("prefix-{token}-suffix"),
    ];
    for sample in samples {
        assert_no_spans(&sample);
    }
}

#[test]
fn aws_keys_must_be_exactly_sixteen_alphanumeric_characters() {
    let samples = [
        format!("AKIA{}", "A".repeat(15)),
        format!("AKIA{}", "A".repeat(17)),
        format!("ASIA{}", "A".repeat(15)),
        format!("ASIA{}", "A".repeat(17)),
        format!("AKIA{}_", "A".repeat(15)),
        format!("AKIA{}-", "A".repeat(16)),
        format!("akia{}", "A".repeat(16)),
        format!("Asia{}", "A".repeat(16)),
    ];
    for sample in samples {
        assert_no_spans(&format!("aws {sample} end"));
    }
}

// ---------------------------------------------------------------------------
// Private keys and other incomplete structures
// ---------------------------------------------------------------------------

#[test]
fn public_keys_certificates_and_incomplete_private_keys_are_not_flagged() {
    let samples = [
        "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A\n-----END PUBLIC KEY-----",
        "-----BEGIN CERTIFICATE-----\nMIIBszCCAVmgAwIBAgIU\n-----END CERTIFICATE-----",
        "-----BEGIN PGP PUBLIC KEY BLOCK-----\nVersion: GnuPG\n-----END PGP PUBLIC KEY BLOCK-----",
        "-----END RSA PRIVATE KEY-----",
        "-----begin rsa private key-----\nMIIB\n-----end rsa private key-----",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

// ---------------------------------------------------------------------------
// Credential URL lookalikes
// ---------------------------------------------------------------------------

#[test]
fn urls_without_a_complete_userinfo_are_not_credentials() {
    let samples = [
        "https://example.com/path",
        "https://user@example.com",
        "https://user:@host",
        "https://user:pass@",
        "https://user:pass@ ",
        "postgres://user@host/db",
        "mailto:user@example.com",
        "git@github.com:org/repo.git",
        "ssh://git@github.com/org/repo",
        "https://user:pa ss@host",
        "https://user:pa/ss@host",
        "not a url: user:pass@host",
        "time 12:30:45",
        "foo://user:pass@/path",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

// ---------------------------------------------------------------------------
// Secret assignment negatives
// ---------------------------------------------------------------------------

#[test]
fn placeholders_and_empty_values_are_not_masked() {
    let samples = [
        "password = \"<your-password>\"".to_string(),
        "password = \"<your password>\"".to_string(),
        "password = <your password>".to_string(),
        "token=<token>".to_string(),
        "api_key=<YOUR_API_KEY>".to_string(),
        "password = \"${DB_PASSWORD}\"".to_string(),
        "password = ${DB_PASSWORD}".to_string(),
        "password = \"${PASSWORD:-default}\"".to_string(),
        "password = \"{{ secrets.PASSWORD }}\"".to_string(),
        "token = {{ vault.token }}".to_string(),
        "password = \"%PASSWORD%\"".to_string(),
        "secret = %SECRET%".to_string(),
        "password = null".to_string(),
        "password = true".to_string(),
        "PASSWORD = FALSE".to_string(),
        "token = NULL".to_string(),
        "password = \"null\"".to_string(),
        "password = \"true\"".to_string(),
        "client_secret = false".to_string(),
        "password = $DB_PASSWORD".to_string(),
        "secret = $SECRET".to_string(),
        "password = \"\"".to_string(),
        "password = ''".to_string(),
        "password = \"   \"".to_string(),
        "password =".to_string(),
        "password:".to_string(),
        "token =".to_string(),
        "password=\nactualvalue".to_string(),
        "password = null # comment".to_string(),
        "Authorization: Bearer <token>".to_string(),
        "Authorization: Bearer ${ACCESS_TOKEN}".to_string(),
        "Authorization: \"Bearer <token>\"".to_string(),
        "Authorization: Bearer".to_string(),
        "token = \"Bearer\"".to_string(),
        "password = \"<your password>\" # example".to_string(),
        "password = \"{{ password: hunter2 }}\"".to_string(),
        "password = \"{{ token: abc123 }}\"".to_string(),
        "password = \"${PASSWORD:-hunter2}\"".to_string(),
        "password = ${PASSWORD:-hunter2}".to_string(),
        "password={{ token: abc123 }}".to_string(),
        "password={{token:abc123}}".to_string(),
        "config = \"${PASSWORD:-hunter2}\"".to_string(),
        "template = \"{{ secret: abc123 }}\"".to_string(),
        "note = '{{{ password: hunter2 }}}'".to_string(),
    ];
    for sample in samples {
        assert_no_spans(&sample);
    }
}

#[test]
fn comparisons_and_non_assignments_are_not_masked() {
    let samples = [
        "password == \"hunter2\"",
        "token === expected",
        "password => hunter2",
        "if (password != secret) { retry(); }",
        "if password == token { ok(); }",
        "The password is hunter2",
        "password managers are useful",
        "Use a password that is long and unique.",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn ordinary_key_names_are_not_treated_as_secrets() {
    let samples = [
        "monkey: banana",
        "monkey=banana",
        "keyboard: mechanical",
        "keyboard=mechanical",
        "tokenizer: whitespace",
        "tokenizer=whitespace",
        "secretary: Jane",
        "author=Jane",
        "the key: value pair explains the map",
        "key: value",
        "api: /v1/users",
        "x-api-version: 2",
        "api-version: v2",
        "key_name: value",
        "key_id: 42",
        "public_key: MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A",
        "client_id: abc123",
        "auth_mode: oauth",
        "xpassword=abc123",
        "passwordless=true",
        "service.version: 1.2.3",
        "api_endpoint: https://example.com",
        // A placeholder inside a cached outer assignment stays a placeholder.
        "config: token=<token>",
        "config: token=${DB_PASSWORD}",
        "config: token=%PASSWORD%",
        "config: token=null",
        "config: token=true",
        "config: token=false",
        "config: token=NULL",
        // A cached line ending in an unclosed template is not a whole token:
        // nested placeholders must still be resolved by a fresh parse.
        "a=${unclosed token=$VAR next=value",
        "a=${unclosed token=%PASSWORD% next=value",
    ];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn malformed_or_unclosed_quotes_leave_the_line_alone() {
    let samples = ["token=\"", "password=\"\"\""];
    for sample in samples {
        assert_no_spans(sample);
    }
}

#[test]
fn placeholder_assignment_does_not_hide_a_nearby_real_assignment() {
    // The placeholder is skipped, but a real assignment later in the text is
    // still masked.
    let text = "password = \"<your-password>\" then token=realvalue123";
    let report = classify(text);
    assert_eq!(report.spans.len(), 1, "{report:?}");
    assert_eq!(report.spans[0].kind, SecretAssignment);
    let (start, end) = find_once(text, "realvalue123");
    assert_eq!((report.spans[0].start, report.spans[0].end), (start, end));
    assert_eq!(
        apply_masks(text, &report),
        "password = \"<your-password>\" then token=[••••••••]"
    );
    common::check(text, &report);
}
