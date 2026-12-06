use super::{material_key, symbol_of, z_of, MaterialKey};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn material_key_never_panics_on_short_strings(text in ".{0,12}") {
        let _ = material_key(&text);
    }

    #[test]
    fn material_key_never_panics_on_key_alphabet(text in "[A-Za-z0-9 +-]{0,10}") {
        let _ = material_key(&text);
    }

    #[test]
    fn nuclide_names_parse_to_their_za_and_isomer_state(
        z in 1i32..=100,
        mass in 1i32..=999,
        state in 0i32..=3,
        upper in any::<bool>(),
    ) {
        let symbol = symbol_of(z);
        prop_assert_eq!(z_of(symbol), Some(z));
        let suffix = match state {
            0 => String::new(),
            1 => "m".to_owned(),
            n => format!("m{n}"),
        };
        let name = format!("{symbol}{mass}{suffix}");
        let name = if upper { name.to_uppercase() } else { name };
        match material_key(&name) {
            Ok(MaterialKey::Nuclide { za, liso, symbol: parsed, .. }) => {
                prop_assert_eq!(za, z * 1000 + mass);
                prop_assert_eq!(liso, state);
                prop_assert_eq!(parsed, symbol);
            }
            other => prop_assert!(false, "'{}' did not parse as a nuclide: {:?}", name, other),
        }
    }

    #[test]
    fn element_symbols_parse_as_elements(z in 1i32..=100, upper in any::<bool>()) {
        let symbol = symbol_of(z);
        let name = if upper { symbol.to_uppercase() } else { symbol.to_owned() };
        prop_assert_eq!(material_key(&name), Ok(MaterialKey::Element(symbol.to_owned())));
    }
}
