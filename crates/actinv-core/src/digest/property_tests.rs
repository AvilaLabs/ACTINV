use super::number;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn number_text_parses_back_within_formatting_precision(exponent in -30.0f64..30.0) {
        let value = 10f64.powf(exponent);
        let text = number(value);
        let back: f64 = text.parse().expect("number() output is a plain or scientific float");
        if (1e-3..1e5).contains(&value) {
            // Four decimals: the absolute error is at most 5e-5, so the relative error is
            // within 1% only from about 5e-3 up.
            prop_assert!((back - value).abs() <= 5.0001e-5, "{value} -> {text}");
            if value >= 1e-2 {
                prop_assert!((back - value).abs() <= 0.01 * value, "{value} -> {text}");
            }
        } else {
            prop_assert!((back - value).abs() <= 0.01 * value, "{value} -> {text}");
        }
    }
}
