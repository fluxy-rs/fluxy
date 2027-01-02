use super::*;
use crate::work;

fn digits(text: &str) -> Vec<u8> {
    text.bytes().map(|byte| byte - b'0').collect()
}

#[test]
fn luhn_accepts_known_valid_numbers() {
    for number in [
        "4111111111111111",
        "5500000000000004",
        "378282246310005",
        "4222222222222",
        "1234567890123456785",
    ] {
        assert!(luhn_valid(&digits(number)), "{number}");
    }
}

#[test]
fn luhn_rejects_known_invalid_numbers() {
    for number in [
        "4111111111111112",
        "1234567890123456",
        "123456789012345678",
        "41111111111111115",
    ] {
        assert!(!luhn_valid(&digits(number)), "{number}");
    }
}

#[test]
fn province_codes_cover_the_published_ranges() {
    for code in [
        "11", "15", "21", "23", "31", "37", "41", "46", "50", "54", "61", "65", "71", "81", "82",
    ] {
        assert!(valid_province(code), "{code}");
    }
    for code in [
        "00", "10", "16", "20", "24", "30", "38", "40", "47", "55", "60", "66", "70", "72", "80",
        "83", "91", "99", "1", "111", "ab",
    ] {
        assert!(!valid_province(code), "{code}");
    }
}

#[test]
fn birth_dates_must_be_real_dates_in_range() {
    for date in [
        "19000101", "19000228", "19010101", "19991231", "20000229", "20040229", "20991231",
    ] {
        assert!(valid_birth_date(date), "{date}");
    }
    for date in [
        "18991231", "21000101", "19000229", "19010229", "20010229", "19990229", "19990431",
        "19991301", "19990001", "19990100", "19990132", "1999", "abcdefgh",
    ] {
        assert!(!valid_birth_date(date), "{date}");
    }
}

#[test]
fn valid_and_invalid_national_ids_are_told_apart() {
    for id in [
        "11010519491231002X",
        "11010519491231002x",
        "440301199001010012",
        "310101200002290023",
    ] {
        assert!(is_valid_national_id(id), "{id}");
    }
    for id in [
        "110105194912310021",
        "11010519491231002A",
        "110105200102290037",
        "440301190002290035",
        "160105194912310029",
        "11010519491231002",
        "11010519491231002X1",
        "A11010519491231002X",
    ] {
        assert!(!is_valid_national_id(id), "{id}");
    }
}

#[test]
fn api_key_table_is_ordered_longest_first_and_prefers_long_prefixes() {
    for pair in api_key::PREFIXES.windows(2) {
        assert!(
            pair[0].prefix.len() >= pair[1].prefix.len(),
            "{} must come before {}",
            pair[0].prefix,
            pair[1].prefix
        );
    }
    for (value, expected) in [
        ("sk-proj-abcdef", "sk-proj-"),
        ("sk-ant-abcdef", "sk-ant-"),
        ("sk_live_abcdef", "sk_live_"),
        ("sk_test_abcdef", "sk_test_"),
        ("rk_live_abcdef", "rk_live_"),
        ("sk-abcdef", "sk-"),
        ("github_pat_abcdef", "github_pat_"),
        ("glpat-abcdef", "glpat-"),
        ("xoxb-abcdef", "xoxb-"),
        ("ghp_abcdef", "ghp_"),
        ("AKIAabcdef", "AKIA"),
    ] {
        assert_eq!(
            api_key::find(value).map(|(prefix, _)| prefix),
            Some(expected),
            "{value}"
        );
    }
    assert_eq!(api_key::find("xghp_abcdef"), None);
    assert_eq!(api_key::find("akiaabcdef"), None);
}

#[test]
fn every_known_api_key_prefix_is_detected_at_its_minimum_length() {
    for entry in api_key::PREFIXES {
        let length = match entry.rule {
            ApiKeyRule::AtLeast(minimum) | ApiKeyRule::ExactAlnum(minimum) => minimum,
        };
        let value = format!("{}{}", entry.prefix, "A".repeat(length));
        let text = format!("key {value} end");
        let report = classify(&text);
        assert_eq!(report.spans.len(), 1, "{text}");
        assert_eq!(report.spans[0].kind, SensitivityKind::ApiKey, "{text}");
        assert_eq!(
            &text[report.spans[0].start..report.spans[0].end],
            value.as_str(),
            "{text}"
        );
        assert_eq!(report.level, SensitivityLevel::Secret);

        let short = format!("{}{}", entry.prefix, "A".repeat(length - 1));
        let short_text = format!("key {short} end");
        assert!(classify(&short_text).spans.is_empty(), "{short_text}");

        if let ApiKeyRule::ExactAlnum(exact) = entry.rule {
            let long = format!("{}{}", entry.prefix, "A".repeat(exact + 1));
            let long_text = format!("key {long} end");
            assert!(classify(&long_text).spans.is_empty(), "{long_text}");
        }
    }
}

#[test]
fn secret_key_names_are_recognised() {
    for key in [
        "password",
        "PASSWORD",
        "passwd",
        "pwd",
        "secret",
        "client_secret",
        "access_token",
        "token",
        "OPENAI_API_KEY",
        "api_key",
        "apikey",
        "X-API-Key",
        "Authorization",
        "authorization",
        "bearer",
        "Bearer",
        "access_key",
        "private_key",
        "PRIVATE_KEY",
        "db_password",
        "my-token",
        "_secret_",
    ] {
        assert!(sensitive_key(key), "{key}");
    }
}

#[test]
fn ordinary_key_names_are_not_secret() {
    for key in [
        "monkey",
        "keyboard",
        "tokenizer",
        "secretary",
        "key",
        "api",
        "public_key",
        "author",
        "tokens",
        "passwordless",
        "xkey",
        "key_id",
        "client_id",
        "x_api_version",
    ] {
        assert!(!sensitive_key(key), "{key}");
    }
}

#[test]
fn placeholders_are_recognised() {
    for value in [
        "",
        "  ",
        "null",
        "NULL",
        "true",
        "False",
        "<token>",
        "<your password>",
        "${DB_PASS}",
        "$DB_PASS",
        "{{ secret }}",
        "%PASSWORD%",
        "{{",
        "${",
    ] {
        assert!(is_placeholder(value), "{value:?}");
    }
    for value in [
        "hunter2", "a%b", "%", "$1", "nulls", "trueish", "p@ss", "x<y",
    ] {
        assert!(!is_placeholder(value), "{value:?}");
    }
}

#[test]
fn otp_keywords_need_ascii_word_edges_but_cjk_is_a_substring() {
    assert!(window_has_keyword("your verification code is "));
    assert!(window_has_keyword("验证码 "));
    assert!(window_has_keyword("请用otp验证 "));
    assert!(window_has_keyword("one-time "));
    assert!(window_has_keyword("2fa: "));
    assert!(!window_has_keyword("barcode "));
    assert!(!window_has_keyword("decode "));
    assert!(!window_has_keyword("zipcode "));
    assert!(!window_has_keyword("totally unrelated "));
}

#[test]
fn level_for_and_severity_cover_every_kind() {
    use SensitivityKind::{
        ApiKey, BankCard, CredentialUrl, Custom, HighEntropy, Iban, Jwt, NationalId, Other, Otp,
        Password, PrivateKey, SecretAssignment, Unspecified,
    };

    for kind in [
        Password,
        ApiKey,
        PrivateKey,
        Jwt,
        CredentialUrl,
        SecretAssignment,
        Custom,
        Other,
        HighEntropy,
    ] {
        assert_eq!(level_for(kind), SensitivityLevel::Secret, "{kind:?}");
    }
    for kind in [BankCard, NationalId, Iban] {
        assert_eq!(level_for(kind), SensitivityLevel::Personal, "{kind:?}");
    }
    assert_eq!(level_for(Otp), SensitivityLevel::Ephemeral);
    assert_eq!(level_for(Unspecified), SensitivityLevel::Normal);
    assert_eq!(severity(SensitivityLevel::Unspecified), 0);
    assert_eq!(severity(SensitivityLevel::Normal), 0);
    assert_eq!(severity(SensitivityLevel::Ephemeral), 1);
    assert_eq!(severity(SensitivityLevel::Personal), 2);
    assert_eq!(severity(SensitivityLevel::Secret), 3);
}

#[test]
fn repeated_unquoted_assignments_are_scanned_once_and_keep_inner_keys() {
    use crate::apply_masks;

    let text = "a=".repeat(20_000);
    let report = classify(&text);
    assert!(!report.is_sensitive());

    let nested = format!("a=password={} tail", "x".repeat(20));
    let report = classify(&nested);
    assert_eq!(report.spans.len(), 1);
    assert_eq!(apply_masks(&nested, &report), "a=password=[••••••••] tail");
}

#[test]
fn an_unclosed_placeholder_scan_does_not_slice_inside_a_multibyte_character() {
    // The bounded window starts at the quote after the token and ends 512
    // bytes later, two bytes into a 3-byte character.
    let text = format!("password=${{aaaa\"{}", "中".repeat(200));
    let report = classify(&text);
    // An unclosed template after a secret key fails closed: the value is
    // masked to the end of the line rather than skipped.
    assert!(report.is_sensitive());
    let masked = crate::apply_masks(&text, &report);
    assert_eq!(masked, "password=[••••••••]");
    assert!(!masked.contains("aaaa"));
}

#[test]
fn repeated_placeholder_prefixes_do_not_reparse_the_suffix() {
    // The public masking test checks the same inputs at 20,000 repeats; this
    // asserts the work count so a reintroduced suffix rescan fails here even
    // on a slow machine. Each input is one cached token whose nested matches
    // must be handled inside the cached range: $/%/literal placeholders decide
    // in place, and delimited templates look up the line end without walking
    // the suffix again.
    for unit in ["a=%a=", "a=$a=", "a=<a=", "a=${a=", "a={{a="] {
        let text = unit.repeat(4_000);
        work::reset();
        let report = classify(&text);
        assert!(report.spans.is_empty(), "{unit}");
        assert!(
            work::assignment_value_calls() <= 2,
            "{unit}: assignment_value ran {} times",
            work::assignment_value_calls()
        );
    }
}

#[test]
fn repeated_api_key_candidates_do_not_rescan_earlier_overlaps() {
    let unit = format!("token=ghp_{}=", "A".repeat(20));
    let units = 4_000;
    let text = unit.repeat(units);
    work::reset();
    let report = classify(&text);
    // Each unit is an ApiKey span plus the trailing '=' that only the secret
    // assignment rule can cover.
    assert_eq!(report.spans.len(), units * 2, "{:?}", report.spans.len());
    assert_eq!(
        report
            .spans
            .iter()
            .filter(|span| span.kind == SensitivityKind::SecretAssignment)
            .count(),
        units
    );
    assert!(
        work::overlap_yields() <= units * 2,
        "overlap yields: {}",
        work::overlap_yields()
    );
}

#[test]
fn cached_literal_placeholders_are_not_masked() {
    for sample in [
        "config: token=null",
        "config: token=true",
        "config: token=false",
        "config: token=NULL",
    ] {
        assert!(!classify(sample).is_sensitive(), "{sample}");
    }
}
