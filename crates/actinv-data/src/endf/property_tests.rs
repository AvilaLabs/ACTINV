use super::parse_endf_float;
use proptest::prelude::*;

/// ENDF-6 field text of `value`: a mantissa and a signed exponent without the `e`, at most 11
/// characters (six mantissa decimals for one-digit exponents, five for two-digit ones), with the
/// relative precision that format carries.
fn endf_text(value: f64) -> (String, f64) {
    let provisional = format!("{value:.6e}");
    let exponent: i32 = provisional.split_once('e').unwrap().1.parse().unwrap();
    let decimals = if exponent.abs() >= 10 { 5 } else { 6 };
    let text = format!("{value:.decimals$e}");
    let (mantissa, exponent) = text.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let sign = if exponent < 0 { '-' } else { '+' };
    let tolerance = if decimals == 6 { 1.1e-6 } else { 1.1e-5 };
    (format!("{mantissa}{sign}{}", exponent.abs()), tolerance)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn endf_style_float_round_trips_within_format_precision(
        exponent in -30i32..30,
        negative in any::<bool>(),
        mantissa in 1.0f64..10.0,
    ) {
        let magnitude = mantissa * 10f64.powi(exponent);
        let value = if negative { -magnitude } else { magnitude };
        let (text, tolerance) = endf_text(value);
        prop_assert!(text.len() <= 11, "field '{text}' is wider than 11 characters");
        let parsed = parse_endf_float(&text).expect("a well-formed ENDF field parses");
        prop_assert!((parsed - value).abs() <= tolerance * value.abs(), "{value} -> '{text}' -> {parsed}");
        // Padding to the full 11-column field changes nothing.
        let padded = format!("{text:>11}");
        prop_assert_eq!(parse_endf_float(&padded).unwrap(), parsed);
    }

    #[test]
    fn endf_float_parser_never_panics_on_eleven_characters(text in "[ -~]{11}") {
        let _ = parse_endf_float(&text);
    }

    #[test]
    fn endf_float_parser_never_panics_on_any_text(text in ".{0,16}") {
        let _ = parse_endf_float(&text);
    }

    #[test]
    fn endf_float_parser_never_panics_on_numeric_alphabet(text in "[0-9eE+. -]{0,13}") {
        let _ = parse_endf_float(&text);
    }
}
