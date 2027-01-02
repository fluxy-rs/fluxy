//! IBAN detection and masking, plus the 12-digit Maestro prefix extension.

mod common;

use common::{HIDDEN, assert_no_spans, assert_one_raw, assert_spans, check, find_once};
use fluxy_sensitive::SensitivityKind::{BankCard, Iban};
use fluxy_sensitive::SensitivityLevel::Personal;
use fluxy_sensitive::{apply_masks, classify, classify_with_options, mask_kind};

#[test]
fn iban_positive_forms_are_detected_and_masked_to_the_last_four() {
    let cases = [
        ("DE89 3704 0044 0532 0130 00", "[•••• 3000]"),
        ("GB29 NWBK 6016 1331 9268 19", "[•••• 6819]"),
        ("FR76 3000 6000 0112 3456 7890 189", "[•••• 0189]"),
        ("NL91ABNA0417164300", "[•••• 4300]"),
        ("ES91 2100 0418 4502 0005 1332", "[•••• 1332]"),
        ("IT60 X054 2811 1010 0000 0123 456", "[•••• 3456]"),
        ("BE68 5390 0754 7034", "[•••• 7034]"),
        ("CH93 0076 2011 6238 5295 7", "[•••• 2957]"),
        ("HN88 CABF 0000 0000 0002 5000 5469", "[•••• 5469]"),
        ("HN54 PISA 0000 0000 0000 0012 3124", "[•••• 3124]"),
        ("de89 3704 0044 0532 0130 00", "[•••• 3000]"),
        ("gb29 nwbk 6016 1331 9268 19", "[•••• 6819]"),
    ];
    for (raw, mask) in cases {
        let text = format!("IBAN: {raw} (ok)");
        assert_one_raw(&text, raw, Iban, &format!("IBAN: {mask} (ok)"));
        let report = classify(&format!("账号 {raw} 结束"));
        check(&format!("账号 {raw} 结束"), &report);
        assert_eq!(report.spans.len(), 1, "{raw}");
        assert_eq!(report.spans[0].kind, Iban, "{raw}");
        assert_eq!(report.level, Personal, "{raw}");
    }
}

#[test]
fn grouped_iban_followed_by_an_amount_matches_only_the_iban() {
    let text = "IBAN: DE89 3704 0044 0532 0130 00 500 EUR";
    assert_one_raw(
        text,
        "DE89 3704 0044 0532 0130 00",
        Iban,
        "IBAN: [•••• 3000] 500 EUR",
    );
}

#[test]
fn iban_mask_shows_only_the_last_four_alphanumeric_characters() {
    assert_eq!(
        mask_kind("DE89 3704 0044 0532 0130 00", Iban),
        "[•••• 3000]"
    );
    assert_eq!(
        mask_kind("de89 3704 0044 0532 0130 00", Iban),
        "[•••• 3000]"
    );
    assert_eq!(mask_kind("GB29NWBK60161331926819", Iban), "[•••• 6819]");
    // Fewer than five alphanumeric characters reveal nothing at all.
    assert_eq!(mask_kind("DE89", Iban), HIDDEN);
    assert_eq!(mask_kind("abcd", Iban), HIDDEN);
    assert_eq!(mask_kind("", Iban), HIDDEN);
    assert_eq!(mask_kind("----", Iban), HIDDEN);
    let raw = "DE89 3704 0044 0532 0130 00";
    let masked = mask_kind(raw, Iban);
    assert!(!masked.contains("DE89"), "{masked}");
    assert!(!masked.contains("3704"), "{masked}");
}

#[test]
fn iban_negatives_bad_checksum_length_country_and_format_are_rejected() {
    let samples = [
        "DE89 3704 0044 0532 0130 01",      // check digits changed
        "GB28 NWBK 6016 1331 9268 19",      // check digits changed
        "FR76 3000 6000 0112 3456 7890 18", // one digit short for FR (27)
        "DE89 3704 0044 0532 0130 000",     // one digit too long for DE (22)
        "DE89 3704 0044 0532 0130 0",       // one digit short for DE
        "ZZ89 3704 0044 0532 0130 00",      // unknown country code
        "XX89 3704 0044 0532 0130 00",      // unknown country code
        "DE89  3704 0044 0532 0130 00",     // double space
        "DE89-3704-0044-0532-0130-00",      // hyphens are not IBAN grouping
        "DE89\t3704 0044 0532 0130 00",     // tab is not a space
    ];
    for sample in samples {
        assert_no_spans(&format!("ref {sample} end"));
    }
}

#[test]
fn iban_embedded_in_longer_tokens_is_rejected() {
    let valid = "DE89 3704 0044 0532 0130 00";
    let compact = "DE89370400440532013000";
    for sample in [
        format!("X{valid}"),
        format!("{valid}X"),
        format!("prefix{valid}suffix"),
        format!("x{compact}"),
        format!("{compact}y"),
        format!("x{compact}y"),
        format!("_{compact}"),
    ] {
        assert_no_spans(&sample);
    }
    // Punctuation around a valid IBAN is fine.
    let text = format!("({valid});");
    assert_one_raw(&text, valid, Iban, "([•••• 3000]);");
}

#[test]
fn iban_wins_over_assignment_and_sits_beside_a_card() {
    // The unquoted assignment scanner stops at the first space and sees only
    // "DE89"; the IBAN span covers the whole value, so only the IBAN kind remains.
    let spaced = "password=DE89 3704 0044 0532 0130 00";
    assert_one_raw(
        spaced,
        "DE89 3704 0044 0532 0130 00",
        Iban,
        "password=[•••• 3000]",
    );
    let compact = "password=DE89370400440532013000";
    assert_one_raw(
        compact,
        "DE89370400440532013000",
        Iban,
        "password=[•••• 3000]",
    );
    let quoted = "iban=\"GB29 NWBK 6016 1331 9268 19\"";
    assert_one_raw(
        quoted,
        "GB29 NWBK 6016 1331 9268 19",
        Iban,
        "iban=\"[•••• 6819]\"",
    );
    let text = "iban DE89 3704 0044 0532 0130 00; card 4111 1111 1111 1111";
    let (iban_start, iban_end) = find_once(text, "DE89 3704 0044 0532 0130 00");
    let (card_start, card_end) = find_once(text, "4111 1111 1111 1111");
    let report = assert_spans(
        text,
        &[
            (iban_start, iban_end, Iban),
            (card_start, card_end, BankCard),
        ],
        "iban [•••• 3000]; card [•••• 1111]",
    );
    assert_eq!(report.level, Personal);
    assert_eq!(report.kinds, vec![Iban, BankCard]);
}

#[test]
fn iban_is_detected_through_the_options_entry_point_without_high_entropy() {
    let text = "IBAN: DE89 3704 0044 0532 0130 00";
    let report = classify_with_options(text, &[], false, false);
    check(text, &report);
    assert_eq!(report.kinds, vec![Iban]);
    assert_eq!(apply_masks(text, &report), "IBAN: [•••• 3000]");
}

#[test]
fn twelve_digit_maestro_cards_need_a_known_prefix_and_luhn() {
    for raw in ["505260181597", "560830166131", "609935181907"] {
        let text = format!("card {raw} end");
        let last_four = &raw[raw.len() - 4..];
        assert_one_raw(
            &text,
            raw,
            BankCard,
            &format!("card [•••• {last_four}] end"),
        );
    }
    // Grouped 4-4-4 form of the prefix-50 Maestro number, with or without a
    // nearby card word.
    let grouped = "5052 6018 1597";
    assert_one_raw(
        &format!("card {grouped} end"),
        grouped,
        BankCard,
        "card [•••• 1597] end",
    );
    for text in ["5052 6018 1597", "5052-6018-1597"] {
        assert_one_raw(text, text, BankCard, "[•••• 1597]");
    }
}

#[test]
fn contiguous_twelve_digit_maestro_cards_need_card_context() {
    // These Luhn-valid numbers are international phone numbers, not cards.
    for text in [
        "tel 573101234561",
        "tel 584121234564",
        "tel 573001234562",
        "tel 505260181597",
    ] {
        assert_no_spans(text);
    }
    for (text, mask) in [
        ("maestro 505260181597", "maestro [•••• 1597]"),
        ("Mastercard 505260181597", "Mastercard [•••• 1597]"),
        ("信用卡 505260181597", "信用卡 [•••• 1597]"),
        ("debit 560830166131", "debit [•••• 6131]"),
        ("cards: 560830166131", "cards: [•••• 6131]"),
    ] {
        let raw = if text.contains("5052") {
            "505260181597"
        } else {
            "560830166131"
        };
        assert_one_raw(text, raw, BankCard, mask);
    }
}

#[test]
fn twelve_digit_non_prefix_and_bad_luhn_numbers_are_not_cards() {
    let samples = [
        "405632122330", // Luhn-valid, prefix 40
        "410792440266", // Luhn-valid, prefix 41
        "505260181598", // known prefix, bad Luhn
        "560830166132", // known prefix, bad Luhn
        "422222222222", // Luhn-valid, prefix 42
    ];
    for sample in samples {
        assert_no_spans(&format!("card {sample} end"));
    }
}

#[test]
fn thirteen_to_nineteen_digit_cards_keep_their_old_behavior() {
    for (card, last_four) in [
        ("4222222222222", "2222"),
        ("4111111111111111", "1111"),
        ("5500000000000004", "0004"),
        ("1234567890123456785", "6785"),
    ] {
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
fn clipped_iban_fragments_are_hidden_instead_of_revealing_new_ends() {
    use fluxy_sensitive::{MaskStyle, SensitivityKind};

    // LC68 1234 5678 AKIA IOSF ODN N7EXAM PLE is a valid 32-character IBAN whose
    // final 20 characters form a bounded AWS-style API key (valid mod-97).
    let text = "LC68 1234 5678 AKIAIOSFODNN7EXAMPLE";
    let report = classify(text);
    check(text, &report);
    let iban = report
        .spans
        .iter()
        .find(|span| span.kind == SensitivityKind::Iban)
        .expect("the IBAN prefix should still be masked");
    assert_eq!((iban.start, iban.end), (0, 15));
    assert_eq!(iban.mask, Some(MaskStyle::Hidden));
    let masked = apply_masks(text, &report);
    assert!(masked.starts_with(HIDDEN), "{masked}");
    assert!(!masked.contains("5678"), "{masked}");
}
