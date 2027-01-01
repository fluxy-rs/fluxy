//! Positive coverage: every kind, exact spans, levels, and exact masked output.

mod common;

use common::{HIDDEN, assert_no_spans, assert_one, assert_one_raw, assert_spans, find_once};
use fluxy_sensitive::SensitivityKind::{
    ApiKey, BankCard, CredentialUrl, Jwt, NationalId, Otp, PrivateKey, SecretAssignment,
};
use fluxy_sensitive::SensitivityLevel::{Personal, Secret};

// ---------------------------------------------------------------------------
// Private keys
// ---------------------------------------------------------------------------

fn pem(label: &str, body: &str) -> String {
    format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----")
}

#[test]
fn every_private_key_block_flavour_is_one_span() {
    for label in [
        "PRIVATE KEY",
        "RSA PRIVATE KEY",
        "EC PRIVATE KEY",
        "OPENSSH PRIVATE KEY",
        "ENCRYPTED PRIVATE KEY",
        "DSA PRIVATE KEY",
        "PGP PRIVATE KEY BLOCK",
    ] {
        let block = pem(label, "MIIEowIBAAKCAQEA7bq98Qq1\nnot-a-real-key");
        let text = format!("before\n{block}\nafter");
        assert_one_raw(
            &text,
            &block,
            PrivateKey,
            &format!("before\n{HIDDEN}\nafter"),
        );
    }
}

#[test]
fn private_key_with_crlf_line_endings_is_one_span() {
    let block =
        "-----BEGIN RSA PRIVATE KEY-----\r\nMIIEowIBAAKCAQEA\r\n-----END RSA PRIVATE KEY-----";
    let text = format!("win:\r\n{block}\r\n");
    assert_one_raw(&text, block, PrivateKey, &format!("win:\r\n{HIDDEN}\r\n"));
}

#[test]
fn two_private_key_blocks_are_masked_separately() {
    let first = pem("RSA PRIVATE KEY", "AAAA");
    let second = pem("OPENSSH PRIVATE KEY", "BBBB");
    let text = format!("{first}\nand\n{second}");
    let (first_start, first_end) = find_once(&text, &first);
    let (second_start, second_end) = find_once(&text, &second);
    assert_spans(
        &text,
        &[
            (first_start, first_end, PrivateKey),
            (second_start, second_end, PrivateKey),
        ],
        &format!("{HIDDEN}\nand\n{HIDDEN}"),
    );
}

#[test]
fn a_private_key_block_is_one_span_even_with_a_jwt_like_body() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let block = pem("RSA PRIVATE KEY", &format!("MIIEowIBAAKCAQEA\n{jwt}"));
    let text = format!("key:\n{block}");
    assert_one_raw(&text, &block, PrivateKey, &format!("key:\n{HIDDEN}"));
}

// ---------------------------------------------------------------------------
// JWTs
// ---------------------------------------------------------------------------

const JWT: &str =
    "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";

#[test]
fn jwt_whole_match_is_masked() {
    let text = format!("session token {JWT} expires soon");
    assert_one_raw(&text, JWT, Jwt, "session token [••••••••] expires soon");
}

#[test]
fn jwts_with_sentence_punctuation_keep_the_punctuation() {
    let text = format!("Presented: {JWT}.");
    assert_one_raw(&text, JWT, Jwt, "Presented: [••••••••].");
    let quoted = format!("\"{JWT}\"");
    assert_one_raw(&quoted, JWT, Jwt, "\"[••••••••]\"");
}

#[test]
fn short_but_well_formed_jwt_segments_are_detected() {
    let jwt = "eyJx.abcd.efgh";
    let text = format!("short token {jwt}.");
    assert_one_raw(&text, jwt, Jwt, "short token [••••••••].");
}

#[test]
fn jwt_with_all_base64url_characters_is_detected() {
    let jwt = "eyJhbGciOiJub25lIn0.eyJhIjoxfQ.abc-def_GHI012";
    let text = format!("x {jwt} y");
    assert_one_raw(&text, jwt, Jwt, "x [••••••••] y");
}

#[test]
fn malformed_jwts_are_left_alone() {
    assert_no_spans("eyJx.abcd"); // only two segments
    assert_no_spans("eyJx.abc.efgh"); // second segment shorter than four
    assert_no_spans("eyJx.abcd.efg"); // third segment shorter than four
    assert_no_spans("notAJWT.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefgh");
    assert_no_spans("xeyJx.abcd.efgh"); // embedded in a longer token
    assert_no_spans("eyJx.abcd.efgh.ijkl"); // four segments, not a JWT
}

// ---------------------------------------------------------------------------
// API keys
// ---------------------------------------------------------------------------

const TOKEN_TAIL: &str = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8S9t0U1v2W3x4Y5z6";

fn api_mask(prefix: &str, value: &str) -> String {
    format!("{prefix}••••••{}", &value[value.len() - 4..])
}

#[test]
fn every_known_api_key_prefix_is_detected_and_masked() {
    // Tail lengths at the documented minimum for each prefix.
    let cases: &[(&str, usize)] = &[
        ("github_pat_", 20),
        ("sk_live_", 16),
        ("sk_test_", 16),
        ("rk_live_", 16),
        ("sk-proj-", 16),
        ("sk-ant-", 16),
        ("glpat-", 16),
        ("xoxb-", 10),
        ("xoxp-", 10),
        ("xoxa-", 10),
        ("xoxr-", 10),
        ("xoxs-", 10),
        ("ya29.", 20),
        ("pypi-", 20),
        ("AIza", 30),
        ("npm_", 20),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghu_", 20),
        ("ghs_", 20),
        ("ghr_", 20),
        ("hf_", 20),
        ("sk-", 16),
    ];
    for (prefix, tail_len) in cases {
        let tail = &TOKEN_TAIL[..*tail_len];
        let value = format!("{prefix}{tail}");
        let text = format!("key {value} end");
        let masked = format!("key {} end", api_mask(prefix, &value));
        assert_one_raw(&text, &value, ApiKey, &masked);
    }
}

#[test]
fn aws_access_keys_are_exactly_sixteen_alphanumeric() {
    for prefix in ["AKIA", "ASIA"] {
        let tail = "A1B2C3D4E5F6G7H8";
        let value = format!("{prefix}{tail}");
        let text = format!("aws {value} .");
        let masked = format!("aws {prefix}••••••G7H8 .");
        assert_one_raw(&text, &value, ApiKey, &masked);
    }
}

#[test]
fn github_token_with_full_length_is_masked_whole() {
    let tail = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8";
    let value = format!("ghp_{tail}");
    let text = format!("token {value} here");
    assert_one_raw(&text, &value, ApiKey, "token ghp_••••••q7R8 here");
}

#[test]
fn longer_keys_still_use_their_full_prefix_in_the_mask() {
    for (prefix, tail) in [
        ("sk-proj-", "abcdefghijklmnopqrst"),
        ("sk-ant-", "abcdefghijklmnopqrst"),
        ("sk_live_", "abcdefghijklmnopqrst"),
        ("sk_test_", "abcdefghijklmnopqrst"),
        ("rk_live_", "abcdefghijklmnopqrst"),
        ("glpat-", "abcdefghijklmnopqrst"),
        ("github_pat_", "abcdefghijklmnopqrstuvwxyz0123456789"),
        ("ya29.", "abcdefghijklmnopqrstuvwxyz"),
        ("AIza", "abcdefghijklmnopqrstuvwxyz0123456789"),
        ("pypi-", "abcdefghijklmnopqrstuvwxyz"),
        ("npm_", "abcdefghijklmnopqrstuvwxyz"),
        ("hf_", "abcdefghijklmnopqrstuvwxyz"),
        ("xoxb-", "abcdefghijklmnopqrstuvwxyz"),
    ] {
        let value = format!("{prefix}{tail}");
        let text = format!("[{value}]");
        let masked = format!("[{}]", api_mask(prefix, &value));
        assert_one_raw(&text, &value, ApiKey, &masked);
    }
}

#[test]
fn a_generic_sk_key_is_not_confused_with_a_longer_prefix() {
    let value = format!("sk-{}", &TOKEN_TAIL[..20]);
    let text = format!("value {value} end");
    assert_one_raw(&text, &value, ApiKey, "value sk-••••••i9J0 end");
}

#[test]
fn api_key_alone_and_quoted_api_keys_are_detected() {
    let value = format!("ghp_{}", "A".repeat(36));
    assert_one_raw(&value, &value, ApiKey, "ghp_••••••AAAA");
    let quoted = format!("secret=\"{value}\"");
    assert_one_raw(&quoted, &value, ApiKey, "secret=\"ghp_••••••AAAA\"");
}

// ---------------------------------------------------------------------------
// Credential URLs
// ---------------------------------------------------------------------------

#[test]
fn credential_url_masks_only_the_password() {
    let text = "postgres://app:s3cretPass@db.example.com:5432/prod?sslmode=require";
    assert_one_raw(
        text,
        "s3cretPass",
        CredentialUrl,
        "postgres://app:••••@db.example.com:5432/prod?sslmode=require",
    );
}

#[test]
fn https_ftp_and_redis_credential_urls_are_supported() {
    let cases = [
        (
            "https://alice:hunter2@example.com/path?x=1",
            "hunter2",
            "https://alice:••••@example.com/path?x=1",
        ),
        (
            "ftp://deploy:topsecret@files.example.org/pub",
            "topsecret",
            "ftp://deploy:••••@files.example.org/pub",
        ),
        (
            "redis://default:p:a:s:s@localhost:6379/0",
            "p:a:s:s",
            "redis://default:••••@localhost:6379/0",
        ),
        (
            "mongodb+srv://user:p%40ss@cluster0.example.net/db",
            "p%40ss",
            "mongodb+srv://user:••••@cluster0.example.net/db",
        ),
        (
            "https://user:password@[2001:db8::1]:8443/x",
            "password",
            "https://user:••••@[2001:db8::1]:8443/x",
        ),
    ];
    for (text, raw, masked) in cases {
        assert_one_raw(text, raw, CredentialUrl, masked);
    }
}

#[test]
fn two_credential_urls_in_one_line_are_both_found() {
    let text = "a https://u1:p1@h1.example, b https://u2:p2@h2.example";
    let (first_start, first_end) = find_once(text, "p1");
    let (second_start, second_end) = find_once(text, "p2");
    assert_spans(
        text,
        &[
            (first_start, first_end, CredentialUrl),
            (second_start, second_end, CredentialUrl),
        ],
        "a https://u1:••••@h1.example, b https://u2:••••@h2.example",
    );
}

#[test]
fn unicode_password_and_host_are_byte_safe() {
    let text = "连接 postgres://admin:pässwörd@例え.jp/db 成功";
    assert_one_raw(
        text,
        "pässwörd",
        CredentialUrl,
        "连接 postgres://admin:••••@例え.jp/db 成功",
    );
}

// ---------------------------------------------------------------------------
// Bank cards
// ---------------------------------------------------------------------------

#[test]
fn spaced_card_number_is_masked_to_its_last_four_digits() {
    let text = "card: 4111 1111 1111 1111 (visa)";
    assert_one_raw(
        text,
        "4111 1111 1111 1111",
        BankCard,
        "card: [•••• 1111] (visa)",
    );
}

#[test]
fn compact_hyphenated_and_mixed_cards_are_masked() {
    let cases = [
        ("4111111111111111", "[•••• 1111]"),
        ("4111-1111-1111-1111", "[•••• 1111]"),
        ("4111-1111 1111-1111", "[•••• 1111]"),
    ];
    for (card, mask) in cases {
        let text = format!("卡号 {card}。");
        assert_one_raw(&text, card, BankCard, &format!("卡号 {mask}。"));
    }
}

#[test]
fn cards_of_every_allowed_length_pass_luhn_and_keep_the_last_four() {
    let cards = [
        ("4222222222222", "2222"),
        ("378282246310005", "0005"),
        ("5500000000000004", "0004"),
        ("6011111111111117", "1117"),
        ("3530111333300000", "0000"),
        ("1234567890123456785", "6785"),
        ("123456789012345671", "5671"),
        ("4000000000000000006", "0006"),
    ];
    for (card, last_four) in cards {
        let text = format!("card {card} end");
        assert_one_raw(
            &text,
            card,
            BankCard,
            &format!("card [•••• {last_four}] end"),
        );
    }
}

#[test]
fn grouped_nineteen_digit_card_is_masked() {
    let card = "1234 5678 9012 3456 785";
    let text = format!("card {card} end");
    assert_one_raw(&text, card, BankCard, "card [•••• 6785] end");
}

#[test]
fn a_card_beside_punctuation_and_unicode_is_found() {
    let text = "🔒 请核对卡号：4111 1111 1111 1111，谢谢";
    assert_one_raw(
        text,
        "4111 1111 1111 1111",
        BankCard,
        "🔒 请核对卡号：[•••• 1111]，谢谢",
    );
}

// ---------------------------------------------------------------------------
// Chinese resident IDs
// ---------------------------------------------------------------------------

#[test]
fn chinese_resident_id_is_masked_entirely() {
    let text = "身份证号：11010519491231002X，请核对";
    assert_one_raw(
        text,
        "11010519491231002X",
        NationalId,
        "身份证号：[••••••••]，请核对",
    );
}

#[test]
fn resident_ids_with_valid_checksums_and_dates_are_detected() {
    let ids = [
        "11010519491231002X",
        "440301199001010012",
        "310101200002290023", // 2000-02-29, a real leap day
        "440301198808080041",
        "510101199912310056",
        "820001199001010068", // province 82
        "710000199001010074", // province 71
        "650101199001010088", // province 65
    ];
    for id in ids {
        let text = format!("id {id} ok");
        assert_one_raw(&text, id, NationalId, "id [••••••••] ok");
    }
}

#[test]
fn lowercase_checksum_x_is_accepted() {
    let text = "id 11010519491231002x ok";
    assert_one_raw(text, "11010519491231002x", NationalId, "id [••••••••] ok");
}

#[test]
fn id_adjacent_to_cjk_characters_is_detected() {
    let text = "身份证11010519491231002X号";
    assert_one_raw(text, "11010519491231002X", NationalId, "身份证[••••••••]号");
}

// ---------------------------------------------------------------------------
// OTPs
// ---------------------------------------------------------------------------

#[test]
fn chinese_otp_sentence_masks_only_the_digits() {
    let text = "【某银行】验证码 123456，5 分钟内有效";
    assert_one_raw(
        text,
        "123456",
        Otp,
        "【某银行】验证码 [••••••]，5 分钟内有效",
    );
}

#[test]
fn english_otp_sentence_masks_only_the_digits() {
    let text = "Your verification code is 482913.";
    assert_one_raw(text, "482913", Otp, "Your verification code is [••••••].");
}

#[test]
fn every_listed_otp_keyword_provides_context() {
    let keywords = [
        "验证码",
        "校验码",
        "动态码",
        "安全码",
        "OTP",
        "TOTP",
        "2FA",
        "code",
        "verification",
        "security code",
        "login code",
        "one-time",
    ];
    for keyword in keywords {
        let text = format!("{keyword}: 123456");
        assert_one_raw(&text, "123456", Otp, &format!("{keyword}: [••••••]"));
    }
}

#[test]
fn otp_keywords_are_case_insensitive() {
    for keyword in ["OtP", "TOTP", "2fa", "CODE", "Verification", "One-Time"] {
        let text = format!("{keyword} 123456");
        assert_one_raw(&text, "123456", Otp, &format!("{keyword} [••••••]"));
    }
}

#[test]
fn otp_keyword_may_follow_the_digits() {
    let text = "482913 is your verification code";
    assert_one_raw(text, "482913", Otp, "[••••••] is your verification code");
}

#[test]
fn otp_keyword_may_be_directly_adjacent_to_cjk_digits() {
    let text = "验证码123456";
    assert_one_raw(text, "123456", Otp, "验证码[••••••]");
}

#[test]
fn otp_lengths_between_four_and_eight_bullets() {
    for (digits, bullets) in [
        ("1234", 4),
        ("12345", 5),
        ("123456", 6),
        ("1234567", 7),
        ("12345678", 8),
    ] {
        let text = format!("OTP {digits}");
        let mask = format!("[{}]", "•".repeat(bullets));
        assert_one_raw(&text, digits, Otp, &format!("OTP {mask}"));
    }
}

#[test]
fn otp_across_a_newline_is_detected() {
    let text = "验证码：\n123456\n有效期五分钟";
    assert_one_raw(text, "123456", Otp, "验证码：\n[••••••]\n有效期五分钟");
}

#[test]
fn otp_with_emoji_around_it_keeps_offsets_on_char_boundaries() {
    let text = "🔐 验证码 123456 ✅";
    assert_one_raw(text, "123456", Otp, "🔐 验证码 [••••••] ✅");
}

// ---------------------------------------------------------------------------
// Secret assignments
// ---------------------------------------------------------------------------

#[test]
fn env_style_assignments_mask_only_the_value() {
    let cases = [
        ("password=hunter2", "hunter2", "password=[••••••••]"),
        ("PASSWORD=hunter2", "hunter2", "PASSWORD=[••••••••]"),
        ("passwd: hunter2", "hunter2", "passwd: [••••••••]"),
        ("pwd = hunter2", "hunter2", "pwd = [••••••••]"),
        ("token=abc123", "abc123", "token=[••••••••]"),
        ("secret: abc123", "abc123", "secret: [••••••••]"),
        ("API_KEY=abc123", "abc123", "API_KEY=[••••••••]"),
        ("apikey: abc123", "abc123", "apikey: [••••••••]"),
        (
            "client_secret = abc123",
            "abc123",
            "client_secret = [••••••••]",
        ),
        ("access_token: abc123", "abc123", "access_token: [••••••••]"),
        (
            "OPENAI_API_KEY=abc123",
            "abc123",
            "OPENAI_API_KEY=[••••••••]",
        ),
        ("access_key=abc123", "abc123", "access_key=[••••••••]"),
        ("private_key=abc123", "abc123", "private_key=[••••••••]"),
        (
            "Authorization: abc123",
            "abc123",
            "Authorization: [••••••••]",
        ),
        ("X-API-Key: abc123", "abc123", "X-API-Key: [••••••••]"),
        ("X-Auth-Token: abc123", "abc123", "X-Auth-Token: [••••••••]"),
        ("bearer=abc123", "abc123", "bearer=[••••••••]"),
        (
            "DB_PASSWORD\t=\tabc123",
            "abc123",
            "DB_PASSWORD\t=\t[••••••••]",
        ),
        (
            "config.api_key=abc123",
            "abc123",
            "config.api_key=[••••••••]",
        ),
        (
            "service.auth_token=abc123",
            "abc123",
            "service.auth_token=[••••••••]",
        ),
    ];
    for (text, raw, masked) in cases {
        assert_one_raw(text, raw, SecretAssignment, masked);
    }
}

#[test]
fn quoted_values_mask_only_the_inner_content() {
    let cases = [
        (
            "password=\"hunter 2\"",
            "hunter 2",
            "password=\"[••••••••]\"",
        ),
        (
            "password = 'hunter 2'",
            "hunter 2",
            "password = '[••••••••]'",
        ),
        (
            "client_secret = \"s3cr3t!\"",
            "s3cr3t!",
            "client_secret = \"[••••••••]\"",
        ),
        (
            "token = \"abc, def; ghi\"",
            "abc, def; ghi",
            "token = \"[••••••••]\"",
        ),
        (
            "password=\"pa\\\"ss\"",
            "pa\\\"ss",
            "password=\"[••••••••]\"",
        ),
        (
            "password=\"hunter2\" and more",
            "hunter2",
            "password=\"[••••••••]\" and more",
        ),
        ("token='say \"hi\"'", "say \"hi\"", "token='[••••••••]'"),
    ];
    for (text, raw, masked) in cases {
        assert_one_raw(text, raw, SecretAssignment, masked);
    }
}

#[test]
fn bearer_and_basic_keep_the_scheme_and_mask_the_credentials() {
    let cases = [
        (
            "Authorization: Bearer abc123",
            "abc123",
            "Authorization: Bearer [••••••••]",
        ),
        (
            "authorization: bearer abc123",
            "abc123",
            "authorization: bearer [••••••••]",
        ),
        (
            "Authorization: Bearer   abc123",
            "abc123",
            "Authorization: Bearer   [••••••••]",
        ),
        (
            "Authorization: \"Bearer abc123\"",
            "abc123",
            "Authorization: \"Bearer [••••••••]\"",
        ),
        (
            "Authorization: 'Bearer abc123'",
            "abc123",
            "Authorization: 'Bearer [••••••••]'",
        ),
        (
            "Authorization: Basic dXNlcjpwYXNz",
            "dXNlcjpwYXNz",
            "Authorization: Basic [••••••••]",
        ),
        ("token=Bearer abc123", "abc123", "token=Bearer [••••••••]"),
        (
            "Authorization:\tBearer\tabc123",
            "abc123",
            "Authorization:\tBearer\t[••••••••]",
        ),
    ];
    for (text, raw, masked) in cases {
        assert_one_raw(text, raw, SecretAssignment, masked);
    }
}

#[test]
fn unquoted_values_stop_at_comma_semicolon_and_newline() {
    let text = "password=abc123, user=bob; token=def456";
    let (first_start, first_end) = find_once(text, "abc123");
    let (second_start, second_end) = find_once(text, "def456");
    assert_spans(
        text,
        &[
            (first_start, first_end, SecretAssignment),
            (second_start, second_end, SecretAssignment),
        ],
        "password=[••••••••], user=bob; token=[••••••••]",
    );

    let text = "password=abc123\nuser=bob";
    assert_one_raw(
        text,
        "abc123",
        SecretAssignment,
        "password=[••••••••]\nuser=bob",
    );

    let text = "token=abc123\npassword=def456\n";
    assert_spans(
        text,
        &[(6, 12, SecretAssignment), (22, 28, SecretAssignment)],
        "token=[••••••••]\npassword=[••••••••]\n",
    );
}

#[test]
fn unquoted_values_stop_at_whitespace_and_quotes() {
    let text = "password=abc123 rest";
    assert_one_raw(text, "abc123", SecretAssignment, "password=[••••••••] rest");

    let text = "password=abc123\"suffix\"";
    assert_one_raw(
        text,
        "abc123",
        SecretAssignment,
        "password=[••••••••]\"suffix\"",
    );
}

#[test]
fn colon_equals_is_an_assignment_operator() {
    let text = "password := \"hunter2\"";
    assert_one_raw(
        text,
        "hunter2",
        SecretAssignment,
        "password := \"[••••••••]\"",
    );
}

#[test]
fn assignment_inside_a_larger_line_removes_only_its_value() {
    let text = "config: password=abc123 and token: def456";
    let (first_start, first_end) = find_once(text, "abc123");
    let (second_start, second_end) = find_once(text, "def456");
    assert_spans(
        text,
        &[
            (first_start, first_end, SecretAssignment),
            (second_start, second_end, SecretAssignment),
        ],
        "config: password=[••••••••] and token: [••••••••]",
    );
}

// ---------------------------------------------------------------------------
// Combined levels and kinds
// ---------------------------------------------------------------------------

#[test]
fn personal_kinds_combine_to_personal_level_in_span_order() {
    let text = "card 4111 1111 1111 1111 and id 11010519491231002X";
    let (card_start, card_end) = find_once(text, "4111 1111 1111 1111");
    let (id_start, id_end) = find_once(text, "11010519491231002X");
    let report = assert_spans(
        text,
        &[
            (card_start, card_end, BankCard),
            (id_start, id_end, NationalId),
        ],
        "card [•••• 1111] and id [••••••••]",
    );
    assert_eq!(report.level, Personal);
}

#[test]
fn personal_outranks_ephemeral_and_kinds_follow_span_order() {
    let text = "OTP 123456 and card 4111 1111 1111 1111";
    let (otp_start, otp_end) = find_once(text, "123456");
    let (card_start, card_end) = find_once(text, "4111 1111 1111 1111");
    let report = assert_spans(
        text,
        &[(otp_start, otp_end, Otp), (card_start, card_end, BankCard)],
        "OTP [••••••] and card [•••• 1111]",
    );
    assert_eq!(report.level, Personal);
}

#[test]
fn secret_outranks_everything_else() {
    let text = "OTP 123456 then token=def456";
    let (otp_start, otp_end) = find_once(text, "123456");
    let (token_start, token_end) = find_once(text, "def456");
    let report = assert_spans(
        text,
        &[
            (otp_start, otp_end, Otp),
            (token_start, token_end, SecretAssignment),
        ],
        "OTP [••••••] then token=[••••••••]",
    );
    assert_eq!(report.level, Secret);
}

#[test]
fn a_single_report_can_hold_many_kinds() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let api = format!("ghp_{}", "A".repeat(36));
    let text = format!(
        "jwt {jwt} id 11010519491231002X card 4111 1111 1111 1111 api {api} password=hunter2 otp 654321"
    );
    let report = fluxy_sensitive::classify(&text);
    common::check(&text, &report);
    assert_eq!(
        report.kinds,
        vec![Jwt, NationalId, BankCard, ApiKey, SecretAssignment, Otp]
    );
    assert_eq!(report.level, Secret);
    let masked = fluxy_sensitive::apply_masks(&text, &report);
    assert_eq!(
        masked,
        "jwt [••••••••] id [••••••••] card [•••• 1111] api ghp_••••••AAAA password=[••••••••] otp [••••••]"
    );
}

#[test]
fn empty_and_plain_text_have_no_spans() {
    assert_no_spans("");
    assert_no_spans("just a normal note with nothing secret in it");
}
#[test]
fn placeholder_values_do_not_hide_a_later_real_assignment() {
    let text = "password = \"${DB_PASSWORD}\" token=real123";
    let (start, end) = find_once(text, "real123");
    assert_one(
        text,
        start,
        end,
        SecretAssignment,
        "password = \"${DB_PASSWORD}\" token=[••••••••]",
    );

    let text = "password={{ token: abc123 }} token=real123";
    let (start, end) = find_once(text, "real123");
    assert_one(
        text,
        start,
        end,
        SecretAssignment,
        "password={{ token: abc123 }} token=[••••••••]",
    );
}

#[test]
fn a_luhn_valid_resident_id_keeps_the_id_mask_not_the_card_mask() {
    // 110105199001010256 passes both the resident-ID checksum and Luhn.
    let text = "id 110105199001010256 ok";
    assert_one_raw(text, "110105199001010256", NationalId, "id [••••••••] ok");
}

#[test]
fn incomplete_private_key_blocks_are_masked_to_the_end() {
    for sample in [
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END EC PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
    ] {
        assert_one(sample, 0, sample.len(), PrivateKey, HIDDEN);
    }
}

#[test]
fn an_earlier_unclosed_private_key_is_masked_when_another_begins() {
    let text = "-----BEGIN RSA PRIVATE KEY-----\nFIRST-KEY-BODY\n-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----";
    let first_start = 0;
    let second_start = find_once(text, "-----BEGIN RSA PRIVATE KEY-----\nMIIB").0;
    let report = fluxy_sensitive::classify(text);
    assert_eq!(report.spans.len(), 2, "{report:?}");
    assert_eq!(report.spans[0].start, first_start);
    assert_eq!(report.spans[0].end, second_start);
    assert_eq!(report.spans[1].start, second_start);
    assert_eq!(report.spans[1].end, text.len());
    assert!(report.spans.iter().all(|span| span.kind == PrivateKey));
    let masked = fluxy_sensitive::apply_masks(text, &report);
    assert!(!masked.contains("FIRST-KEY-BODY"), "{masked}");
    assert!(!masked.contains("MIIB"), "{masked}");
    assert!(!masked.contains("PRIVATE KEY"), "{masked}");
}

#[test]
fn unclosed_template_values_after_a_secret_key_fail_closed() {
    for (text, secret) in [
        ("password={{ token=abc123", "abc123"),
        ("password=${token=abc123", "abc123"),
        ("password=${hunter2", "hunter2"),
    ] {
        let report = fluxy_sensitive::classify(text);
        assert!(report.is_sensitive(), "{text}");
        let masked = fluxy_sensitive::apply_masks(text, &report);
        assert!(!masked.contains(secret), "{text} -> {masked}");
        assert_eq!(masked, "password=[••••••••]", "{text}");
    }
}

#[test]
fn unclosed_template_values_inside_quotes_fail_closed() {
    for (text, expected) in [
        ("password=\"{{ token=abc123\"", "password=\"[••••••••]\""),
        ("password=\"${hunter2\"", "password=\"[••••••••]\""),
        ("password=\"<hunter2\"", "password=\"[••••••••]\""),
    ] {
        let report = fluxy_sensitive::classify(text);
        assert!(report.is_sensitive(), "{text}");
        assert_eq!(
            fluxy_sensitive::apply_masks(text, &report),
            expected,
            "{text}"
        );
    }
}

#[test]
fn redis_style_credential_url_with_an_empty_user_is_masked() {
    let text = "redis://:s3cret@localhost:6379/0";
    assert_one_raw(
        text,
        "s3cret",
        CredentialUrl,
        "redis://:••••@localhost:6379/0",
    );
}

#[test]
fn an_unterminated_quoted_secret_is_masked_to_the_end_of_the_line() {
    assert_one_raw(
        "password=\"hunter2",
        "hunter2",
        SecretAssignment,
        "password=\"[••••••••]",
    );
    assert_one_raw(
        "password='hunter2 and more",
        "hunter2 and more",
        SecretAssignment,
        "password='[••••••••]",
    );
}

#[test]
fn cli_flag_style_assignments_are_masked() {
    for (text, value, expected) in [
        ("--password=hunter2", "hunter2", "--password=[••••••••]"),
        ("-Password=hunter2", "hunter2", "-Password=[••••••••]"),
        ("--token=abc123", "abc123", "--token=[••••••••]"),
        ("--api-key=abc123", "abc123", "--api-key=[••••••••]"),
    ] {
        assert_one_raw(text, value, SecretAssignment, expected);
    }
}

#[test]
fn camel_case_secret_keys_are_masked() {
    for key in [
        "accessToken",
        "privateKey",
        "clientSecret",
        "refreshToken",
        "APIKey",
        "apiKey",
    ] {
        let text = format!("{key}=abc123");
        assert_one_raw(
            &text,
            "abc123",
            SecretAssignment,
            &format!("{key}=[••••••••]"),
        );
    }
}

#[test]
fn url_query_and_fragment_do_not_create_fake_credentials() {
    // A real credential URL still masks only its password, even with a query
    // containing a colon and an @.
    let text = "https://user:pass@example.com/path?x=a:b@host";
    assert_one_raw(
        text,
        "pass",
        CredentialUrl,
        "https://user:••••@example.com/path?x=a:b@host",
    );
    for sample in [
        "https://example.com?next=a:b@host",
        "https://example.com#next=a:b@host",
        "https://example.com?user:pass@host",
    ] {
        assert_no_spans(sample);
    }
}

#[test]
fn cached_assignments_still_parse_a_nested_bearer_value() {
    let text = "config: token=Bearer abc123";
    assert_one_raw(
        text,
        "abc123",
        SecretAssignment,
        "config: token=Bearer [••••••••]",
    );
}

#[test]
fn cached_unclosed_template_still_parses_nested_assignments() {
    // The outer value is an unclosed ${ or < template that fails closed to
    // the end of the line, so the cached range is not a whole token. Nested
    // sensitive assignments must still mask their own values, and a %...%
    // spanning unrelated text must not be mistaken for one placeholder.
    let text = "a=${unclosed token=%secret bar%";
    assert_one_raw(
        text,
        "%secret",
        SecretAssignment,
        "a=${unclosed token=[••••••••] bar%",
    );
    let text = "a=<broken b=%open password=secret%";
    assert_one_raw(
        text,
        "secret%",
        SecretAssignment,
        "a=<broken b=%open password=[••••••••]",
    );
}
