//! Aadhaar and CPF detection: checksums, context, boundaries, masking, and
//! overlap priority against the card rule.

mod common;

use common::{HIDDEN, assert_no_spans, assert_one_raw, check, find_once};
use fluxy_sensitive::SensitivityKind::{BankCard, NationalId};
use fluxy_sensitive::SensitivityLevel::Personal;
use fluxy_sensitive::{apply_masks, classify, mask_kind};

#[test]
fn aadhaar_contiguous_and_grouped_forms_are_detected_and_hidden() {
    let cases = [
        ("234123412346", "aadhaar [••••••••] ok"),
        ("2341 2341 2346", "aadhaar [••••••••] ok"),
        ("2341-2341-2346", "aadhaar [••••••••] ok"),
        ("8765 4321 0988", "aadhaar [••••••••] ok"),
        ("765432109878", "aadhaar [••••••••] ok"),
    ];
    for (raw, masked) in cases {
        let text = format!("aadhaar {raw} ok");
        assert_one_raw(&text, raw, NationalId, masked);
    }
    // The printed 4-4-4 grouping is unambiguous and needs no context.
    for raw in ["2341 2341 2346", "2341-2341-2346", "8765 4321 0988"] {
        assert_one_raw(raw, raw, NationalId, HIDDEN);
    }
    for (text, masked) in [
        ("UID: 234123412346", "UID: [••••••••]"),
        ("uidai 234123412346", "uidai [••••••••]"),
        ("आधार 234123412346", "आधार [••••••••]"),
        ("aadhaar 234123412346 2024", "aadhaar [••••••••] 2024"),
        ("2024 234123412346 aadhaar", "2024 [••••••••] aadhaar"),
        ("UIDs: 234123412346", "UIDs: [••••••••]"),
        ("aadhaars 234123412346", "aadhaars [••••••••]"),
    ] {
        assert_one_raw(text, "234123412346", NationalId, masked);
    }
    // A digit attached to a preceding word does not make the following
    // 4-4-4 group part of a longer space-separated number.
    for (text, masked) in [
        ("Ref1 2341 2341 2346", "Ref1 [••••••••]"),
        ("aadhaar Ref1 2341 2341 2346", "aadhaar Ref1 [••••••••]"),
        ("2341 2341 2346 Ref1", "[••••••••] Ref1"),
    ] {
        assert_one_raw(text, "2341 2341 2346", NationalId, masked);
    }
    assert_eq!(mask_kind("234123412346", NationalId), HIDDEN);
    assert_eq!(mask_kind("2341 2341 2346", NationalId), HIDDEN);
    let text = "身份证号 2341 2341 2346。";
    assert_one_raw(text, "2341 2341 2346", NationalId, "身份证号 [••••••••]。");
}

#[test]
fn aadhaar_invalid_checksum_leading_digit_and_embedded_forms_are_rejected() {
    let samples = [
        "234123412341",    // wrong Verhoeff check digit
        "234123412340",    // wrong Verhoeff check digit
        "123456789010",    // Verhoeff-valid but starts with 1
        "1234 5678 9010",  // starts with 1
        "234 1234 12346",  // not 4-4-4 grouping
        "2341  2341 2346", // double separator
        "23412341234",     // 11 digits
        "2341234123460",   // 13 digits
        "2341234123469",   // 13 digits, Verhoeff-valid if truncated
        "x234123412346",   // embedded in a longer token
        "234123412346x",
        "A2341 2341 2346B",
        "123e4567-e89b-12d3-a456-426614174000", // UUID ending in 12 digits
        "1234567a-2341-2341-2346-a12345678901", // 4-4-4 group inside a canonical UUID
        "1234 2341 2341 2346",                  // follows a standalone space-separated number
        "1.234123412346",                       // tail of a decimal number
        "234123412346.5",                       // head of a decimal number
    ];
    for sample in samples {
        assert_no_spans(&format!("id {sample} ok"));
    }
    // Contiguous values need Aadhaar/UID wording; without it these checksum-valid
    // phone numbers and a timestamp must not be treated as national IDs.
    for text in [
        "234123412346",
        "id 234123412346 ok",
        "phone 919876543216",
        "tel 447700900128",
        "tel 393123456781",
        "tel 819012345671",
        "date 202701021231",
    ] {
        assert_no_spans(text);
    }
}

#[test]
fn cpf_formatted_is_detected_and_hidden_without_context() {
    for text in [
        "529.982.247-25",
        "CPF: 529.982.247-25",
        "cpf=529.982.247-25",
        "documento 529.982.247-25 ok",
    ] {
        let report = classify(text);
        check(text, &report);
        assert_eq!(report.spans.len(), 1, "{text}");
        assert_eq!(report.spans[0].kind, NationalId, "{text}");
        assert_eq!(report.level, Personal, "{text}");
        let (start, end) = find_once(text, "529.982.247-25");
        assert_eq!((report.spans[0].start, report.spans[0].end), (start, end));
        assert_eq!(
            apply_masks(text, &report),
            text.replace("529.982.247-25", HIDDEN)
        );
    }
    assert_eq!(mask_kind("529.982.247-25", NationalId), HIDDEN);
}

#[test]
fn cpf_invalid_checksums_repeated_digits_and_malformed_forms_are_rejected() {
    let samples = [
        "529.982.247-26", // second check digit wrong
        "529.982.247-15", // first check digit wrong
        "111.111.111-11", // repeated digits
        "000.000.000-00", // repeated digits
        "529982247-25",   // not the formatted shape
        "529.982.247/25",
        "529.982.247-2",
        "529.982.247-250",  // extra digit makes it part of a longer token
        "1.529.982.247-25", // tail of a longer dotted number
        "529.982.247-25.0", // head of a longer decimal number
        "x529.982.247-25",
        "529.982.247-25x",
    ];
    for sample in samples {
        assert_no_spans(&format!("ref {sample} end"));
    }
}

#[test]
fn bare_cpf_is_detected_only_with_nearby_ascii_word_cpf() {
    for text in [
        "CPF: 52998224725",
        "cpf 52998224725",
        "52998224725 is my CPF",
        "Cadastro CPF 52998224725 ok",
        "CPF: 52998224725\n",
    ] {
        let report = classify(text);
        check(text, &report);
        assert_eq!(report.spans.len(), 1, "{text}");
        assert_eq!(report.spans[0].kind, NationalId, "{text}");
        assert_eq!(report.level, Personal, "{text}");
        let (start, end) = find_once(text, "52998224725");
        assert_eq!((report.spans[0].start, report.spans[0].end), (start, end));
    }
    for text in [
        "52998224725",
        "order 52998224725",
        "mycpf 52998224725",
        "CPFS 52998224725",
        "CPF: 52998224726", // bad check digit
        "CPF: 11111111111", // repeated digits
        "CPF: x52998224725",
        "CPF: 52998224725x",
        "CPF: 1.52998224725",
        "CPF: 52998224725.0",
    ] {
        assert_no_spans(text);
    }
    // Truncating the 32-character context window must not turn "mycpf" or
    // "cpfs" into a standalone "cpf" word.
    for text in [
        format!("mycpf{}52998224725", " ".repeat(29)),
        format!("cpfs{}52998224725", " ".repeat(29)),
    ] {
        assert_no_spans(&text);
    }
}

#[test]
fn cpf_context_window_is_32_unicode_characters_like_otp_context() {
    let near = format!("cpf {} 52998224725", "x".repeat(27));
    let report = classify(&near);
    check(&near, &report);
    assert_eq!(report.spans.len(), 1, "{near}");
    assert_eq!(report.spans[0].kind, NationalId);
    let far = format!("cpf {} 52998224725", "x".repeat(28));
    assert_no_spans(&far);
}

#[test]
fn aadhaar_wins_over_a_maestro_shaped_luhn_card_on_the_same_digits() {
    // 6592 1742 1802 is a 12-digit Luhn-valid number with Maestro prefix 65 and
    // also a Verhoeff-valid Aadhaar starting with 6. Grouped 4-4-4 is accepted
    // without context, and regional IDs run first.
    let text = "card 6592 1742 1802 end";
    assert_one_raw(text, "6592 1742 1802", NationalId, "card [••••••••] end");
    assert_eq!(classify(text).level, Personal);
}

#[test]
fn aadhaar_cpf_and_cards_resolve_together_in_one_report() {
    let text = "aadhaar 2341 2341 2346 cpf 529.982.247-25 card 4111 1111 1111 1111";
    let report = classify(text);
    check(text, &report);
    assert_eq!(report.kinds, vec![NationalId, BankCard]);
    assert_eq!(report.level, Personal);
    assert_eq!(report.spans.len(), 3);
    assert_eq!(
        apply_masks(text, &report),
        "aadhaar [••••••••] cpf [••••••••] card [•••• 1111]"
    );
}
