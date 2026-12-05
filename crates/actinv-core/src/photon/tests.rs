use super::segment_moments;

#[test]
fn repeated_abscissa_is_a_zero_width_segment() {
    // ENDF writes a discontinuity as two points at one energy; that used to abort
    // the whole step's photon source.
    assert_eq!(
        segment_moments(1.0, 2.0, 1.0, 3.0, 2, 1.0, 1.0),
        Ok((0.0, 0.0))
    );
    assert!(segment_moments(2.0, 1.0, 1.0, 1.0, 2, 1.0, 2.0).is_err());
}

#[test]
fn interpolation_moments_match_dense_reference() {
    for law in 1..=5 {
        let (x0, x1, y0, y1) = (1.0_f64, 4.0_f64, 2.0_f64, 7.0_f64);
        let (n, e) = segment_moments(x0, y0, x1, y1, law, 1.3, 3.7).unwrap();
        let m = 200_000;
        let dx = (3.7 - 1.3) / m as f64;
        let y = |x: f64| match law {
            1 => y0,
            2 => y0 + (y1 - y0) * (x - x0) / (x1 - x0),
            3 => y0 + (y1 - y0) * (x / x0).ln() / (x1 / x0).ln(),
            4 => y0 * ((y1 / y0).ln() * (x - x0) / (x1 - x0)).exp(),
            _ => y0 * (x / x0).powf((y1 / y0).ln() / (x1 / x0).ln()),
        };
        let mut nr = 0.0;
        let mut er = 0.0;
        for i in 0..m {
            let x = 1.3 + (i as f64 + 0.5) * dx;
            nr += y(x) * dx;
            er += x * y(x) * dx;
        }
        assert!((n - nr).abs() / nr < 2e-11, "law {law}: {n} {nr}");
        assert!((e - er).abs() / er < 2e-11, "law {law}: {e} {er}");
    }
}

mod subthreshold {
    use super::super::{
        contact_proxy_of_groups, source_for_step, NuclideGroupSource, PhotonResponse, ResponseCurve,
    };
    use crate::run::EV;
    use actinv_data::decay::{DiscreteRadiation, Nuclide, Spectrum};
    use std::collections::BTreeMap;

    // Group 0 holds the sub-keV lines, group 3 lies above the response's top energy.
    const BOUNDS: [f64; 5] = [100.0, 1.0e3, 1.0e5, 1.0e7, 1.0e8];

    fn curve(values: [f64; 4]) -> ResponseCurve {
        ResponseCurve {
            energy_eV: vec![1.0e3, 1.0e4, 1.0e6, 1.0e7],
            values_cm2_g: values.to_vec(),
        }
    }

    /// Air and element "H" are tabulated at 1 keV, 10 keV, 1 MeV and 10 MeV, so a line
    /// at a tabulated energy has an exact response: air/H = 2 at 10 keV, 0.5 at 1 MeV.
    fn response() -> PhotonResponse {
        let mut elements = BTreeMap::new();
        elements.insert("H".to_string(), curve([4500.0, 5.0, 0.06, 0.03]));
        PhotonResponse {
            schema: "actinv-photon-response-1".into(),
            provenance: serde_json::Value::Null,
            air_mass_energy_absorption: curve([3000.0, 10.0, 0.03, 0.02]),
            air_mass_attenuation: None,
            element_mass_attenuation: elements,
        }
    }

    fn fractions(elements: &[&str]) -> BTreeMap<String, f64> {
        let w = 1.0 / elements.len() as f64;
        elements.iter().map(|e| (e.to_string(), w)).collect()
    }

    /// Discrete lines `(energy_eV, intensity)`; the mean EM energy equals the line sum,
    /// so the source scale is one.
    fn nuclide(lines: &[(f64, f64)]) -> Nuclide {
        let discrete = lines
            .iter()
            .map(|&(energy, intensity)| DiscreteRadiation {
                energy,
                d_energy: 0.0,
                rtyp: 0.0,
                transition_type: 0.0,
                intensity,
                d_intensity: 0.0,
                pair_intensity: 0.0,
                d_pair_intensity: 0.0,
                conversion_total: 0.0,
                d_conversion_total: 0.0,
                conversion_k: 0.0,
                d_conversion_k: 0.0,
                conversion_l: 0.0,
                d_conversion_l: 0.0,
            })
            .collect();
        Nuclide {
            mat: 0,
            za: 1001,
            awr: 1.0,
            liso: 0,
            nst: 0,
            half_life: 1.0,
            d_half_life: 0.0,
            energies: vec![0.0, 0.0, lines.iter().map(|&(e, i)| e * i).sum()],
            modes: Vec::new(),
            spectra: vec![Spectrum {
                styp: 0.0,
                lcon: 0,
                lcov: 0,
                fd: 1.0,
                d_fd: 0.0,
                average_energy: 0.0,
                d_average_energy: 0.0,
                fc: 0.0,
                d_fc: 0.0,
                discrete,
                continuous: None,
            }],
        }
    }

    fn run(
        active: &[(&str, &Nuclide, f64)],
        elements: &[&str],
        complete: bool,
    ) -> (
        super::super::PhotonSourceOut,
        super::super::PhotonDiagnostics,
    ) {
        source_for_step(
            active,
            &BOUNDS,
            "test",
            1.0,
            Some(&response()),
            &fractions(elements),
            complete,
            2.0,
            0.0,
        )
        .unwrap()
    }

    /// Gy/h from `eV/s/g` of photons at a given air/material ratio, with B = 2.
    fn gy_h(ev_per_s_g: f64, ratio: f64) -> f64 {
        ratio * ev_per_s_g * EV * 1000.0 * 3600.0
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * b.abs().max(1e-300)
    }

    #[test]
    fn small_subthreshold_share_keeps_the_proxy() {
        let n = nuclide(&[(500.0, 1.0e-6), (1.0e4, 1.0), (1.0e6, 1.0)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
        let expected = gy_h(1.0e4, 2.0) + gy_h(1.0e6, 0.5);
        let total = src.contact_gamma_air_dose_proxy_Gy_h.unwrap();
        assert!(close(total, expected), "{total} vs {expected}");
        let own = src.by_nuclide[0].contact_gamma_air_dose_proxy_Gy_h.unwrap();
        assert!(close(own, expected));
        assert!(close(
            src.dose_response_subthreshold_power_W_g,
            500.0e-6 * EV
        ));
        assert_eq!(
            diag.response_subthreshold_power_W_g,
            src.dose_response_subthreshold_power_W_g
        );
        assert_eq!(diag.response_excluded_power_W_g, 0.0);
        assert!(src.dose_response_power_coverage.unwrap() < 1.0);
    }

    /// The grouped sources of a run's nuclides, as a composition's summed source would carry.
    fn grouped(src: &super::super::PhotonSourceOut) -> BTreeMap<String, NuclideGroupSource> {
        src.by_nuclide
            .iter()
            .map(|n| {
                (
                    n.nuclide.clone(),
                    NuclideGroupSource {
                        photons_s_g: n.groups.iter().map(|g| g.photons_s_g).collect(),
                        power_W_g: n.groups.iter().map(|g| g.power_W_g).collect(),
                        source_power_W_g: n.source_power_W_g,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn grouped_proxy_is_the_proxy_of_a_run() {
        let cases: [&[(f64, f64)]; 5] = [
            &[(1.0e4, 1.0), (1.0e6, 1.0)],
            &[(500.0, 1.0e-6), (1.0e4, 1.0), (1.0e6, 1.0)],
            &[(500.0, 1.0), (1.0e6, 1.0)],
            &[(500.0, 1.0e-6), (1.0e6, 1.0), (5.0e7, 1.0e-3)],
            &[(500.0, 1.0e-6), (1.0e6, 1.0), (2.0e8, 1.0e-3)],
        ];
        for lines in cases {
            let n = nuclide(lines);
            let (src, _) = run(&[("A", &n, 3.0)], &["H"], true);
            let fractions = fractions(&["H"]);
            let ungrouped = src.ungrouped_power_W_g;
            let got =
                contact_proxy_of_groups(&response(), &fractions, 2.0, &grouped(&src), ungrouped);
            match src.contact_gamma_air_dose_proxy_Gy_h {
                Some(expected) => {
                    let value = got.proxy_Gy_h.unwrap();
                    assert!(close(value, expected), "{lines:?}: {value} vs {expected}");
                    assert!(got.unavailable_reason.is_none());
                }
                None => {
                    assert!(got.proxy_Gy_h.is_none(), "{lines:?}");
                    assert!(got.unavailable_reason.is_some());
                }
            }
        }
    }

    #[test]
    fn grouped_proxy_without_a_curve_is_unavailable_with_a_reason() {
        let n = nuclide(&[(1.0e6, 1.0)]);
        let (src, _) = run(&[("A", &n, 1.0)], &["H"], true);
        let fractions = fractions(&["H", "Xx"]);
        let got = contact_proxy_of_groups(&response(), &fractions, 2.0, &grouped(&src), 0.0);
        assert!(got.proxy_Gy_h.is_none());
        assert!(got.unavailable_reason.unwrap().contains("Xx"));
    }

    #[test]
    fn large_subthreshold_share_withholds_the_proxy() {
        let n = nuclide(&[(500.0, 1.0), (1.0e6, 1.0)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
        assert!(src.contact_gamma_air_dose_proxy_Gy_h.is_none());
        assert!(src.by_nuclide[0]
            .contact_gamma_air_dose_proxy_Gy_h
            .is_none());
        assert!(close(src.dose_response_subthreshold_power_W_g, 500.0 * EV));
        assert_eq!(diag.response_excluded_power_W_g, 0.0);
    }

    #[test]
    fn nuclide_share_over_tolerance_still_adds_to_a_total_within_tolerance() {
        // A: own share 5e-4 (over 1e-4). The step's share is ~5e-10 (under 1e-4).
        let a = nuclide(&[(500.0, 1.0), (1.0e6, 1.0)]);
        let b = nuclide(&[(1.0e4, 1.0)]);
        let (src, _) = run(&[("A", &a, 1.0e-3), ("B", &b, 1.0e6)], &["H"], true);
        assert!(src.by_nuclide[0]
            .contact_gamma_air_dose_proxy_Gy_h
            .is_none());
        let expected_b = gy_h(1.0e6 * 1.0e4, 2.0);
        let own_b = src.by_nuclide[1].contact_gamma_air_dose_proxy_Gy_h.unwrap();
        assert!(close(own_b, expected_b));
        let expected_total = gy_h(1.0e-3 * 1.0e6, 0.5) + expected_b;
        let total = src.contact_gamma_air_dose_proxy_Gy_h.unwrap();
        assert!(close(total, expected_total), "{total} vs {expected_total}");
    }

    #[test]
    fn subthreshold_with_centroid_above_top_energy_is_refused() {
        let n = nuclide(&[(500.0, 1.0e-6), (1.0e6, 1.0), (5.0e7, 1.0e-3)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
        assert!(src.contact_gamma_air_dose_proxy_Gy_h.is_none());
        assert!(src.by_nuclide[0]
            .contact_gamma_air_dose_proxy_Gy_h
            .is_none());
        assert!(close(diag.response_excluded_power_W_g, 5.0e4 * EV));
        assert!(diag.response_subthreshold_power_W_g > 0.0);
    }

    #[test]
    fn subthreshold_with_missing_element_is_refused() {
        let n = nuclide(&[(500.0, 1.0e-6), (1.0e6, 1.0)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H", "Xx"], false);
        assert!(src.contact_gamma_air_dose_proxy_Gy_h.is_none());
        assert_eq!(diag.response_missing_elements, vec!["Xx".to_string()]);
        assert!(diag.response_excluded_power_W_g > 0.0);
    }

    #[test]
    fn subthreshold_with_group_under_or_overflow_is_refused() {
        for stray in [50.0, 2.0e8] {
            let n = nuclide(&[(500.0, 1.0e-6), (1.0e6, 1.0), (stray, 1.0e-3)]);
            let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
            assert!(src.contact_gamma_air_dose_proxy_Gy_h.is_none(), "{stray}");
            assert!(src.by_nuclide[0]
                .contact_gamma_air_dose_proxy_Gy_h
                .is_none());
            assert!(diag.response_excluded_power_W_g > 0.0);
            assert!(diag.response_subthreshold_power_W_g > 0.0);
        }
    }

    #[test]
    fn no_subthreshold_group_leaves_results_and_json_unchanged() {
        let n = nuclide(&[(1.0e4, 1.0), (1.0e6, 1.0)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
        let expected = gy_h(1.0e4, 2.0) + gy_h(1.0e6, 0.5);
        assert!(close(
            src.contact_gamma_air_dose_proxy_Gy_h.unwrap(),
            expected
        ));
        assert!(close(src.dose_response_power_coverage.unwrap(), 1.0));
        assert_eq!(src.dose_response_subthreshold_power_W_g, 0.0);
        assert_eq!(diag.response_subthreshold_power_W_g, 0.0);
        let json = serde_json::to_string(&src).unwrap();
        assert!(!json.contains("dose_response_subthreshold_power_W_g"));
        let diag_json = serde_json::to_string(&diag).unwrap();
        assert!(!diag_json.contains("response_subthreshold_power_W_g"));
    }

    #[test]
    fn subthreshold_field_serializes_when_present_and_reads_back_when_absent() {
        let n = nuclide(&[(500.0, 1.0e-6), (1.0e6, 1.0)]);
        let (src, diag) = run(&[("A", &n, 1.0)], &["H"], true);
        let json = serde_json::to_string(&src).unwrap();
        assert!(json.contains("dose_response_subthreshold_power_W_g"));
        assert!(serde_json::to_string(&diag)
            .unwrap()
            .contains("response_subthreshold_power_W_g"));
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("dose_response_subthreshold_power_W_g");
        let back: super::super::PhotonSourceOut = serde_json::from_value(value).unwrap();
        assert_eq!(back.dose_response_subthreshold_power_W_g, 0.0);
    }
}

mod parity {
    use super::super::{
        add_bremsstrahlung, add_point_source_dose, material_z_eff, source_for_step, PhotonResponse,
        PhotonSourceOut, ResponseCurve, FISPACT_24_BOUNDARIES_EV, STEINER_22_BOUNDARIES_EV,
    };
    use crate::run::EV;
    use crate::spec::{BremsstrahlungOptions, PointSourceOptions};
    use actinv_data::decay::{DiscreteRadiation, Mode, Nuclide, Spectrum};
    use std::collections::BTreeMap;

    // Group 0 is 0.5-1.5 MeV, so a 1 MeV line sits on its midpoint and on a tabulated energy.
    const BOUNDS: [f64; 3] = [5.0e5, 1.5e6, 1.0e8];
    // Manual Eq. (65): a = 2.76e-6 per keV.
    const A: f64 = 2.76e-6;

    fn curve(values: [f64; 4]) -> ResponseCurve {
        ResponseCurve {
            energy_eV: vec![1.0e3, 1.0e4, 1.0e6, 1.0e7],
            values_cm2_g: values.to_vec(),
        }
    }

    /// Air mu_en/rho 0.03 and element "H" mu/rho 0.06 cm2/g at 1 MeV; air mu/rho 0.06 there.
    fn response(with_air_attenuation: bool) -> PhotonResponse {
        let mut elements = BTreeMap::new();
        elements.insert("H".to_string(), curve([4500.0, 5.0, 0.06, 0.03]));
        PhotonResponse {
            schema: "actinv-photon-response-1".into(),
            provenance: serde_json::Value::Null,
            air_mass_energy_absorption: curve([3000.0, 10.0, 0.03, 0.02]),
            air_mass_attenuation: with_air_attenuation.then(|| curve([3100.0, 11.0, 0.06, 0.04])),
            element_mass_attenuation: elements,
        }
    }

    fn fractions() -> BTreeMap<String, f64> {
        BTreeMap::from([("H".to_string(), 1.0)])
    }

    fn line(energy: f64, intensity: f64) -> DiscreteRadiation {
        DiscreteRadiation {
            energy,
            d_energy: 0.0,
            rtyp: 0.0,
            transition_type: 0.0,
            intensity,
            d_intensity: 0.0,
            pair_intensity: 0.0,
            d_pair_intensity: 0.0,
            conversion_total: 0.0,
            d_conversion_total: 0.0,
            conversion_k: 0.0,
            d_conversion_k: 0.0,
            conversion_l: 0.0,
            d_conversion_l: 0.0,
        }
    }

    fn spectrum(styp: f64, average_energy: f64, discrete: Vec<DiscreteRadiation>) -> Spectrum {
        Spectrum {
            styp,
            lcon: 0,
            lcov: 0,
            fd: 1.0,
            d_fd: 0.0,
            average_energy,
            d_average_energy: 0.0,
            fc: 0.0,
            d_fc: 0.0,
            discrete,
            continuous: None,
        }
    }

    /// A decaying nuclide with gamma lines `(energy_eV, intensity)` whose mean EM energy
    /// equals the line sum (source scale one), and a STYP=1 spectrum when `beta_mean_eV` is set.
    fn nuclide(gamma_lines: &[(f64, f64)], beta_mean_eV: Option<f64>) -> Nuclide {
        let mut spectra = Vec::new();
        if !gamma_lines.is_empty() {
            let discrete = gamma_lines.iter().map(|&(e, i)| line(e, i)).collect();
            spectra.push(spectrum(0.0, 0.0, discrete));
        }
        if let Some(mean) = beta_mean_eV {
            spectra.push(spectrum(1.0, mean, Vec::new()));
        }
        Nuclide {
            mat: 0,
            za: 19042,
            awr: 1.0,
            liso: 0,
            nst: 0,
            half_life: 1.0,
            d_half_life: 0.0,
            energies: vec![0.0, 0.0, gamma_lines.iter().map(|&(e, i)| e * i).sum()],
            // A beta-minus emitter decays by beta-minus alone; the bremsstrahlung model needs
            // the branching ratio.
            modes: beta_mean_eV
                .map(|_| Mode {
                    rtyp: 1.0,
                    rfs: 0.0,
                    q: 0.0,
                    dq: 0.0,
                    br: 1.0,
                    dbr: 0.0,
                })
                .into_iter()
                .collect(),
            spectra,
        }
    }

    fn build(n: &Nuclide, activity: f64, mass_g: f64, r: &PhotonResponse) -> PhotonSourceOut {
        source_for_step(
            &[("X", n, activity)],
            &BOUNDS,
            "test",
            mass_g,
            Some(r),
            &fractions(),
            true,
            2.0,
            0.0,
        )
        .unwrap()
        .0
    }

    fn point(distance_m: f64, air_attenuation: bool) -> PointSourceOptions {
        PointSourceOptions {
            distance_m,
            air_attenuation,
            air_density_g_cm3: 1.0e-3,
        }
    }

    fn brems(names: &[&str]) -> BremsstrahlungOptions {
        BremsstrahlungOptions {
            nuclides: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * b.abs().max(1e-300)
    }

    #[test]
    fn steiner_22_matches_the_manual_table() {
        let b = STEINER_22_BOUNDARIES_EV;
        assert_eq!(b.len(), 23); // 22 groups
        assert_eq!(b[0], 0.0);
        assert_eq!(b[22], 1.4e7); // table ends at 14 MeV
        assert!(b.windows(2).all(|w| w[1] > w[0]));
        // Spot checks against Table 6: group 2 is 0.01-0.10 MeV, group 5 is 0.40-1.00 MeV,
        // group 20 is 8.00-10.00 MeV.
        assert_eq!((b[1], b[2]), (1.0e4, 1.0e5));
        assert_eq!((b[4], b[5]), (4.0e5, 1.0e6));
        assert_eq!((b[19], b[20]), (8.0e6, 1.0e7));
        // Where the two tables share an edge they agree.
        for edge in [1.0e4, 1.0e5, 2.0e5, 4.0e5, 1.0e6, 2.0e6, 1.0e7, 1.4e7] {
            assert!(FISPACT_24_BOUNDARIES_EV.contains(&edge));
            assert!(b.contains(&edge));
        }
    }

    #[test]
    fn steiner_22_bins_a_line_into_its_manual_group_and_overflows_above_14_mev() {
        let n = nuclide(&[(1.1e7, 1.0), (1.5e7, 0.5)], None);
        let (src, diag) = source_for_step(
            &[("X", &n, 1.0)],
            &STEINER_22_BOUNDARIES_EV,
            "steiner-22",
            1.0,
            None,
            &BTreeMap::new(),
            false,
            2.0,
            0.0,
        )
        .unwrap();
        assert_eq!(src.groups.len(), 22);
        assert_eq!(src.groups[20].photons_s_g, 1.0); // group 21: 10-12 MeV
        let others: f64 = (0..22)
            .filter(|g| *g != 20)
            .map(|g| src.groups[g].photons_s_g)
            .sum();
        assert_eq!(others, 0.0);
        assert_eq!(diag.group_overflow_photons_s_g, 0.5);
    }

    #[test]
    fn point_source_dose_matches_a_hand_computed_single_line() {
        // 2 Bq/g of a 1 MeV, one-photon line in 3 g, seen at 2 m through air of 1e-3 g/cm3.
        let n = nuclide(&[(1.0e6, 1.0)], None);
        let r = response(true);
        let mut src = build(&n, 2.0, 3.0, &r);
        add_point_source_dose(&mut src, Some(&r), &point(2.0, true), 3.0);
        let power_W = 2.0 * 1.0e6 * EV * 3.0;
        let transmission = (-0.06_f64 * 1.0e-3 * 100.0 * 2.0).exp();
        let expected =
            0.03 * 0.1 * transmission * power_W / (4.0 * std::f64::consts::PI * 2.0 * 2.0) * 3600.0;
        let out = src.point_source_dose.as_ref().unwrap();
        let dose = out.gamma_air_dose_Sv_h.unwrap();
        assert!(close(dose, expected), "{dose} vs {expected}");
        assert!(close(
            out.gamma_air_dose_Sv_h_per_g.unwrap(),
            expected / 3.0
        ));
        assert_eq!(out.distance_m, 2.0);
        assert_eq!(out.mass_g, 3.0);
        assert_eq!(out.air_density_g_cm3, Some(1.0e-3));
        assert!(out.unavailable_reason.is_none());
        // The only nuclide carries the whole dose.
        let own = src.by_nuclide[0].point_source_gamma_air_dose_Sv_h.unwrap();
        assert!(close(own, expected));
        // The contact proxy is untouched by the new component.
        assert!(src.contact_gamma_air_dose_proxy_Gy_h.is_some());
    }

    #[test]
    fn point_source_dose_scales_as_inverse_square_distance_and_linearly_in_mass() {
        let n = nuclide(&[(1.0e6, 1.0)], None);
        let r = response(true);
        let dose = |distance: f64, mass: f64, air: bool| {
            let mut src = build(&n, 2.0, mass, &r);
            add_point_source_dose(&mut src, Some(&r), &point(distance, air), mass);
            src.point_source_dose.unwrap().gamma_air_dose_Sv_h.unwrap()
        };
        // Without air attenuation the dose is exactly 1/d^2.
        assert!(close(dose(1.0, 1.0, false) / dose(2.0, 1.0, false), 4.0));
        assert!(close(dose(0.5, 1.0, false) / dose(1.5, 1.0, false), 9.0));
        // Air attenuation only lowers it, and more so farther away.
        assert!(dose(2.0, 1.0, true) < dose(2.0, 1.0, false));
        assert!(
            dose(2.0, 1.0, true) / dose(2.0, 1.0, false)
                < dose(1.0, 1.0, true) / dose(1.0, 1.0, false)
        );
        // Linear in the source mass, with or without attenuation.
        assert!(close(dose(1.0, 3.0, true) / dose(1.0, 1.0, true), 3.0));
        assert!(close(dose(1.0, 7.0, false) / dose(1.0, 1.0, false), 7.0));
    }

    #[test]
    fn point_source_dose_reports_missing_inputs_instead_of_inferring_them() {
        let n = nuclide(&[(1.0e6, 1.0)], None);
        // Air attenuation requested but the response carries no air mu/rho curve.
        let r = response(false);
        let mut src = build(&n, 1.0, 1.0, &r);
        add_point_source_dose(&mut src, Some(&r), &point(1.0, true), 1.0);
        let out = src.point_source_dose.as_ref().unwrap();
        assert!(out.gamma_air_dose_Sv_h.is_none());
        assert!(out
            .unavailable_reason
            .as_ref()
            .unwrap()
            .contains("air_mass_attenuation"));
        // Choosing no attenuation explicitly is a different, allowed calculation.
        add_point_source_dose(&mut src, Some(&r), &point(1.0, false), 1.0);
        assert!(src
            .point_source_dose
            .as_ref()
            .unwrap()
            .gamma_air_dose_Sv_h
            .is_some());
        // No response at all.
        add_point_source_dose(&mut src, None, &point(1.0, false), 1.0);
        let out = src.point_source_dose.as_ref().unwrap();
        assert!(out.gamma_air_dose_Sv_h.is_none());
        assert!(out
            .unavailable_reason
            .as_ref()
            .unwrap()
            .contains("photon.response"));
    }

    #[test]
    fn point_source_dose_is_withheld_when_power_falls_outside_the_response() {
        // A 5e7 eV line is above the response's 1e7 eV ceiling.
        let n = nuclide(&[(1.0e6, 1.0), (5.0e7, 1.0e-3)], None);
        let r = response(true);
        let mut src = build(&n, 1.0, 1.0, &r);
        add_point_source_dose(&mut src, Some(&r), &point(1.0, true), 1.0);
        let out = src.point_source_dose.as_ref().unwrap();
        assert!(out.gamma_air_dose_Sv_h.is_none());
        assert!(close(out.excluded_power_W, 5.0e4 * EV));
        assert!(out.unavailable_reason.is_some());
    }

    #[test]
    fn bremsstrahlung_and_point_source_are_off_by_default() {
        let n = nuclide(&[(1.0e6, 1.0)], Some(1.0e6));
        let r = response(true);
        let src = build(&n, 2.0, 3.0, &r);
        assert!(src.bremsstrahlung.is_none());
        assert!(src.point_source_dose.is_none());
        let json = serde_json::to_string(&src).unwrap();
        for key in [
            "bremsstrahlung",
            "point_source_dose",
            "point_source_gamma_air_dose_Sv_h",
        ] {
            assert!(!json.contains(key), "{key} leaked into the default output");
        }
        // Older result files without the new keys still read back.
        let back: PhotonSourceOut = serde_json::from_str(&json).unwrap();
        assert!(back.bremsstrahlung.is_none() && back.point_source_dose.is_none());
    }

    #[test]
    fn bremsstrahlung_is_a_separate_additive_component_matching_eq_66() {
        // K42-like emitter: 1 MeV mean beta energy, Z_eff 26, 2 Bq/g, 3 g.
        let n = nuclide(&[(1.0e6, 1.0)], Some(1.0e6));
        let r = response(true);
        let before = build(&n, 2.0, 3.0, &r);
        let mut src = before.clone();
        add_bremsstrahlung(
            &mut src,
            &[("X", &n, 2.0)],
            &brems(&["X"]),
            &Ok(26.0),
            3.0,
            Some(&r),
            &fractions(),
            true,
            2.0,
        );
        // Nothing outside the new component moved: the decay-photon source is not merged.
        let mut after = serde_json::to_value(&src).unwrap();
        after.as_object_mut().unwrap().remove("bremsstrahlung");
        assert_eq!(after, serde_json::to_value(&before).unwrap());

        let b = src.bremsstrahlung.as_ref().unwrap();
        assert!(b.inputs_complete && b.missing_inputs.is_empty());
        assert_eq!(b.z_eff, Some(26.0));
        assert!(b.requested_nuclides_without_activity.is_empty());
        assert_eq!(b.zero_lower_edge_group_power_W_g, 0.0);
        // Group 0 is 500-1500 keV and E0 = 1000 keV lies inside it: Eq. (66) case 2.
        let per_decay = A * 26.0 * (1000.0 * 2.0_f64.ln() - 500.0);
        assert!(close(b.groups[0].photons_s_g, 2.0 * per_decay));
        assert!(close(b.groups[0].photons_s, 6.0 * per_decay));
        // Eq. (67): energy is the photon number times the 1 MeV bin midpoint.
        assert!(close(b.groups[0].centroid_eV, 1.0e6));
        assert!(close(b.power_W_g, 2.0 * per_decay * 1.0e6 * EV));
        assert!(close(b.power_W, 3.0 * b.power_W_g));
        // Group 1 starts above E0: Eq. (66) case 3.
        assert_eq!(b.groups[1].photons_s_g, 0.0);
        assert!(close(b.photons_s_g, b.by_nuclide[0].photons_s_g));
        // Contact dose by the same B/2 mu_a/mu_m formula: B = 2, mu_a/mu_m = 0.03/0.06.
        let contact = b.contact_gamma_air_dose_proxy_Gy_h.unwrap();
        assert!(close(contact, 0.5 * b.power_W_g * 1000.0 * 3600.0));
        assert!(close(
            b.by_nuclide[0].contact_gamma_air_dose_proxy_Gy_h.unwrap(),
            contact
        ));
        // The decay-photon contact dose is a different, unchanged number.
        assert_eq!(
            src.contact_gamma_air_dose_proxy_Gy_h,
            before.contact_gamma_air_dose_proxy_Gy_h
        );

        // With a point-source dose requested after it, the component gets its own point dose.
        add_point_source_dose(&mut src, Some(&r), &point(2.0, false), 3.0);
        let b = src.bremsstrahlung.as_ref().unwrap();
        let expected = 0.03 * 0.1 * b.power_W / (4.0 * std::f64::consts::PI * 4.0) * 3600.0;
        assert!(close(b.point_source_gamma_air_dose_Sv_h.unwrap(), expected));
        assert!(close(
            b.by_nuclide[0].point_source_gamma_air_dose_Sv_h.unwrap(),
            expected
        ));
    }

    #[test]
    fn bremsstrahlung_lowest_edge_group_is_left_empty_and_its_energy_reported() {
        // Boundaries 0, 10 keV, 10 MeV; E0 = 500 keV, Z = 26.
        let n = nuclide(&[], Some(5.0e5));
        let (mut src, _) = source_for_step(
            &[("X", &n, 4.0)],
            &[0.0, 1.0e4, 1.0e7],
            "test",
            1.0,
            None,
            &BTreeMap::new(),
            false,
            2.0,
            0.0,
        )
        .unwrap();
        add_bremsstrahlung(
            &mut src,
            &[("X", &n, 4.0)],
            &brems(&["X"]),
            &Ok(26.0),
            1.0,
            None,
            &BTreeMap::new(),
            false,
            2.0,
        );
        let b = src.bremsstrahlung.as_ref().unwrap();
        assert_eq!(b.groups[0].photons_s_g, 0.0);
        // Exact energy below 10 keV: aZ (E0 u - u^2/2) with u = 10 keV.
        let zero_edge = 4.0 * A * 26.0 * (500.0 * 10.0 - 50.0) * 1000.0 * EV;
        assert!(close(b.zero_lower_edge_group_power_W_g, zero_edge));
        // Group 1 is 10-10000 keV with E0 inside: case 2.
        let per_decay = A * 26.0 * (500.0 * (500.0_f64 / 10.0).ln() - (500.0 - 10.0));
        assert!(close(b.groups[1].photons_s_g, 4.0 * per_decay));
        // No response: no dose, but nothing is invented either.
        assert!(b.contact_gamma_air_dose_proxy_Gy_h.is_none());
    }

    #[test]
    fn bremsstrahlung_reports_missing_inputs_and_inactive_nuclides() {
        let r = response(true);
        let no_beta = nuclide(&[(1.0e6, 1.0)], None);
        let mut src = build(&no_beta, 1.0, 1.0, &r);
        add_bremsstrahlung(
            &mut src,
            &[("X", &no_beta, 1.0)],
            &brems(&["X", "Y"]),
            &Err("no data for Tc".to_string()),
            1.0,
            Some(&r),
            &fractions(),
            true,
            2.0,
        );
        let b = src.bremsstrahlung.as_ref().unwrap();
        assert!(!b.inputs_complete);
        assert!(b.by_nuclide.is_empty());
        assert_eq!(b.photons_s_g, 0.0);
        assert_eq!(b.z_eff, None);
        assert_eq!(
            b.z_eff_unavailable_reason.as_deref(),
            Some("no data for Tc")
        );
        assert_eq!(b.missing_inputs.len(), 1);
        assert_eq!(b.missing_inputs[0].nuclide, "X");
        assert!(b.missing_inputs[0]
            .missing
            .contains("mean beta-minus energy"));
        assert!(b.missing_inputs[0]
            .missing
            .contains("material Z_eff: no data for Tc"));
        // "Y" was requested but is not in the active inventory.
        assert_eq!(b.requested_nuclides_without_activity, vec!["Y".to_string()]);
    }

    #[test]
    fn z_eff_is_the_atom_fraction_mean_atomic_number() {
        let iron = BTreeMap::from([((26054, 0), 1.0), ((26056, 0), 3.0)]);
        assert!(close(material_z_eff(&iron, &[]).unwrap(), 26.0));
        // H2O: (2*1 + 8) / 3 atoms.
        let water = BTreeMap::from([((1001, 0), 2.0), ((8016, 0), 1.0)]);
        assert!(close(material_z_eff(&water, &[]).unwrap(), 10.0 / 3.0));
        assert!(material_z_eff(&water, &["Tc".to_string()])
            .unwrap_err()
            .contains("Tc"));
        assert!(material_z_eff(&BTreeMap::new(), &[]).is_err());
    }
}

mod mesh_export {
    use super::super::{
        export_openmc_mesh, mesh_cell_from_source, MeshPhotonCell, PhotonGroupOut, PhotonSourceOut,
    };

    fn source(groups: Vec<(f64, f64)>, total: f64) -> PhotonSourceOut {
        let groups = groups
            .into_iter()
            .map(|(centroid_eV, photons_s)| PhotonGroupOut {
                low_eV: centroid_eV * 0.9,
                high_eV: centroid_eV * 1.1,
                centroid_eV,
                photons_s_g: photons_s,
                photons_s,
                power_W_g: 0.0,
                power_W: 0.0,
            })
            .collect::<Vec<_>>();
        PhotonSourceOut {
            group_structure: "test".into(),
            boundaries_eV: vec![1.0, 2.0],
            lines: Vec::new(),
            groups,
            by_nuclide: Vec::new(),
            grouped_photons_s_g: total,
            grouped_photons_s: total,
            total_photons_s_g: total,
            total_photons_s: total,
            source_power_W_g: 0.0,
            source_power_W: 0.0,
            ungrouped_power_W_g: 0.0,
            unrepresented_gamma_power_W_g: 0.0,
            represented_gamma_power_fraction: 1.0,
            contact_gamma_air_dose_proxy_Gy_h: None,
            dose_response_power_coverage: None,
            dose_response_subthreshold_power_W_g: 0.0,
            point_source_dose: None,
            bremsstrahlung: None,
            estimated_gamma_power_W_g: None,
            excluded_xray_power_W_g: None,
            estimated_spectra: None,
        }
    }

    fn bounds() -> [[f64; 2]; 3] {
        [[0.0, 1.0], [0.0, 1.0], [0.0, 1.0]]
    }

    #[test]
    fn normalizes_weights_and_conserves_strength() {
        let s = source(vec![(1e6, 3.0), (2e6, 1.0)], 4.0);
        let cell = mesh_cell_from_source("c".into(), bounds(), 1.0, &s)
            .unwrap()
            .unwrap();
        assert!((cell.strength_photons_s - 4.0).abs() < 1e-15);
        assert_eq!(cell.energy_eV, vec![1e6, 2e6]);
        let wsum: f64 = cell.weight.iter().sum();
        assert!((wsum - 1.0).abs() < 1e-15);
        assert!((cell.weight[0] - 0.75).abs() < 1e-15);
    }

    #[test]
    fn zero_photon_cell_returns_none() {
        let s = source(vec![], 0.0);
        assert!(mesh_cell_from_source("c".into(), bounds(), 1.0, &s)
            .unwrap()
            .is_none());
    }

    #[test]
    fn rejects_non_positive_volume() {
        let s = source(vec![(1e6, 1.0)], 1.0);
        assert!(mesh_cell_from_source("c".into(), bounds(), 0.0, &s)
            .unwrap_err()
            .contains("volume"));
        assert!(mesh_cell_from_source("c".into(), bounds(), -1.0, &s)
            .unwrap_err()
            .contains("volume"));
    }

    #[test]
    fn rejects_omitted_photon_strength() {
        // total claims 10 photons/s but groups only carry 4
        let s = source(vec![(1e6, 3.0), (2e6, 1.0)], 10.0);
        assert!(mesh_cell_from_source("c".into(), bounds(), 1.0, &s)
            .unwrap_err()
            .contains("conserv"));
    }

    #[test]
    fn rejects_degenerate_bounds_and_empty_cells() {
        let cell = MeshPhotonCell {
            id: "c".into(),
            bounds_cm: [[1.0, 1.0], [0.0, 1.0], [0.0, 1.0]],
            volume_cm3: 1.0,
            strength_photons_s: 1.0,
            energy_eV: vec![1e6],
            weight: vec![1.0],
        };
        assert!(export_openmc_mesh(&[cell])
            .unwrap_err()
            .contains("degenerate bounds"));
        assert!(export_openmc_mesh(&[]).unwrap_err().contains("no photon"));
    }

    #[test]
    fn emits_box_per_cell_with_absolute_total() {
        let cell = MeshPhotonCell {
            id: "1,1,1".into(),
            bounds_cm: [[-2.0, -1.0], [-2.0, -1.0], [-2.0, -1.0]],
            volume_cm3: 1.0,
            strength_photons_s: 5.0,
            energy_eV: vec![1e6],
            weight: vec![1.0],
        };
        let out = export_openmc_mesh(&[cell]).unwrap();
        assert!(out.contains("openmc.stats.Box([-2.0"));
        assert!(out.contains("# cell 1,1,1"));
        assert!(out.contains("TOTAL_PHOTONS_S = 5.00000000000000000e0"));
        assert!(out.contains("particle=\"photon\""));
    }
}

/// P140 hardening regressions: each asserts the corrected behaviour and fails on the code
/// that predates the repair.
mod p140 {
    use super::super::{
        add_bremsstrahlung, add_point_source_dose, bremsstrahlung_energy_below_keV,
        bremsstrahlung_photons_per_electron, source_for_step, PhotonResponse, PhotonSourceOut,
        ResponseCurve,
    };
    use crate::run::EV;
    use crate::spec::{BremsstrahlungOptions, PointSourceOptions};
    use actinv_data::decay::{DiscreteRadiation, Mode, Nuclide, Spectrum};
    use std::collections::BTreeMap;

    // Manual Eq. (65): a = 2.76e-6 per keV.
    const A: f64 = 2.76e-6;
    // Group 0 is 0.5-1.5 MeV, so a 1 MeV line sits on its midpoint and on a tabulated energy.
    const GAMMA_BOUNDS: [f64; 3] = [5.0e5, 1.5e6, 1.0e8];

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1e-300)
    }

    fn curve(values: [f64; 4]) -> ResponseCurve {
        ResponseCurve {
            energy_eV: vec![1.0e3, 1.0e4, 1.0e6, 1.0e7],
            values_cm2_g: values.to_vec(),
        }
    }

    fn response() -> PhotonResponse {
        let mut elements = BTreeMap::new();
        elements.insert("H".to_string(), curve([4500.0, 5.0, 0.06, 0.03]));
        PhotonResponse {
            schema: "actinv-photon-response-1".into(),
            provenance: serde_json::Value::Null,
            air_mass_energy_absorption: curve([3000.0, 10.0, 0.03, 0.02]),
            air_mass_attenuation: Some(curve([3100.0, 11.0, 0.06, 0.04])),
            element_mass_attenuation: elements,
        }
    }

    fn fractions() -> BTreeMap<String, f64> {
        BTreeMap::from([("H".to_string(), 1.0)])
    }

    fn gamma_line(energy: f64, intensity: f64) -> DiscreteRadiation {
        DiscreteRadiation {
            energy,
            d_energy: 0.0,
            rtyp: 0.0,
            transition_type: 0.0,
            intensity,
            d_intensity: 0.0,
            pair_intensity: 0.0,
            d_pair_intensity: 0.0,
            conversion_total: 0.0,
            d_conversion_total: 0.0,
            conversion_k: 0.0,
            d_conversion_k: 0.0,
            conversion_l: 0.0,
            d_conversion_l: 0.0,
        }
    }

    fn spectrum(styp: f64, average_energy: f64, discrete: Vec<DiscreteRadiation>) -> Spectrum {
        Spectrum {
            styp,
            lcon: 0,
            lcov: 0,
            fd: 1.0,
            d_fd: 0.0,
            average_energy,
            d_average_energy: 0.0,
            fc: 0.0,
            d_fc: 0.0,
            discrete,
            continuous: None,
        }
    }

    /// A decaying nuclide with gamma lines `(energy_eV, intensity)` (mean EM energy equal to
    /// their sum), a STYP=1 spectrum with ENDF list item ER `beta_er_eV` (the average energy
    /// per decay of the parent) and decay modes `(RTYP, branching ratio)`.
    fn nuclide(
        gamma_lines: &[(f64, f64)],
        beta_er_eV: Option<f64>,
        modes: &[(f64, f64)],
    ) -> Nuclide {
        let mut spectra = Vec::new();
        if !gamma_lines.is_empty() {
            let discrete = gamma_lines.iter().map(|&(e, i)| gamma_line(e, i)).collect();
            spectra.push(spectrum(0.0, 0.0, discrete));
        }
        if let Some(er) = beta_er_eV {
            spectra.push(spectrum(1.0, er, Vec::new()));
        }
        Nuclide {
            mat: 0,
            za: 19042,
            awr: 1.0,
            liso: 0,
            nst: 0,
            half_life: 1.0,
            d_half_life: 0.0,
            energies: vec![0.0, 0.0, gamma_lines.iter().map(|&(e, i)| e * i).sum()],
            modes: modes
                .iter()
                .map(|&(rtyp, br)| Mode {
                    rtyp,
                    rfs: 0.0,
                    q: 0.0,
                    dq: 0.0,
                    br,
                    dbr: 0.0,
                })
                .collect(),
            spectra,
        }
    }

    fn brems(names: &[&str]) -> BremsstrahlungOptions {
        BremsstrahlungOptions {
            nuclides: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    fn point(distance_m: f64) -> PointSourceOptions {
        PointSourceOptions {
            distance_m,
            air_attenuation: false,
            air_density_g_cm3: 1.0e-3,
        }
    }

    /// Photon-free source of the single nuclide "X" plus its bremsstrahlung component.
    fn brems_source(n: &Nuclide, activity: f64, bounds: &[f64], z: f64) -> PhotonSourceOut {
        let (mut src, _) = source_for_step(
            &[("X", n, activity)],
            bounds,
            "test",
            1.0,
            None,
            &BTreeMap::new(),
            false,
            2.0,
            0.0,
        )
        .unwrap();
        add_bremsstrahlung(
            &mut src,
            &[("X", n, activity)],
            &brems(&["X"]),
            &Ok(z),
            1.0,
            None,
            &BTreeMap::new(),
            false,
            2.0,
        );
        src
    }

    /// Eqs. (66)-(67) for `activity * electrons_per_decay` electrons of `e0_eV` each:
    /// `(photons/s/g, power W/g in the groups, power W/g in the zero-lower-edge group)`.
    fn expected_brems(
        activity: f64,
        electrons_per_decay: f64,
        e0_eV: f64,
        z: f64,
        bounds: &[f64],
    ) -> (f64, f64, f64) {
        let e0_keV = e0_eV / 1000.0;
        let rate = activity * electrons_per_decay;
        let (mut photons, mut power, mut zero_edge) = (0.0, 0.0, 0.0);
        for w in bounds.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            if lo <= 0.0 {
                let below = bremsstrahlung_energy_below_keV(z, e0_keV, hi / 1000.0);
                zero_edge += rate * below * 1000.0 * EV;
                continue;
            }
            let per_electron =
                bremsstrahlung_photons_per_electron(z, e0_keV, lo / 1000.0, hi / 1000.0);
            let n = rate * per_electron;
            photons += n;
            power += n * 0.5 * (lo + hi) * EV;
        }
        (photons, power, zero_edge)
    }

    const BREMS_BOUNDS: [f64; 4] = [1.0e4, 1.0e5, 3.0e5, 1.0e6];

    // ---- F1: STYP=1 average_energy is per decay of the parent (already branching-weighted)

    #[test]
    fn p140_ph_f1_partial_beta_emitter_uses_electron_fraction_and_per_beta_energy() {
        // Cu-64 and K-40 (ENDF/B-VIII.0): ER is the beta-minus energy per decay of the parent,
        // so one electron per decay of mean energy ER is wrong; f electrons of ER/f are right.
        for (er, modes, f) in [
            (7.340812e4, [(2.0, 0.615), (1.0, 0.385)], 0.385),
            (4.993307e5, [(2.0, 0.1086), (1.0, 0.8914)], 0.8914),
        ] {
            let n = nuclide(&[], Some(er), &modes);
            let src = brems_source(&n, 2.0, &BREMS_BOUNDS, 26.0);
            let b = src.bremsstrahlung.as_ref().unwrap();
            assert!(b.missing_inputs.is_empty(), "{:?}", b.missing_inputs);
            let nuc = &b.by_nuclide[0];
            let e0 = er / f;
            assert!(
                close(nuc.mean_beta_energy_eV, e0),
                "ER {er}: E0 {} vs {e0}",
                nuc.mean_beta_energy_eV
            );
            let (photons, power, _) = expected_brems(2.0, f, e0, 26.0, &BREMS_BOUNDS);
            assert!(
                close(nuc.photons_s_g, photons),
                "ER {er}: photons {} vs {photons}",
                nuc.photons_s_g
            );
            assert!(
                close(b.power_W_g, power),
                "ER {er}: {} vs {power}",
                b.power_W_g
            );
        }
    }

    #[test]
    fn p140_ph_f1_endpoint_region_above_the_branch_weighted_energy_is_populated() {
        // Cu-64: the code's E0 is 73.4 keV, so the [100, 300] keV group stays empty; the
        // physical 190.7 keV mean beta energy populates it.
        let n = nuclide(&[], Some(7.340812e4), &[(2.0, 0.615), (1.0, 0.385)]);
        let src = brems_source(&n, 1.0, &BREMS_BOUNDS, 26.0);
        let b = src.bremsstrahlung.as_ref().unwrap();
        assert!(b.groups[1].photons_s_g > 0.0, "{:?}", b.groups[1]);
    }

    #[test]
    fn p140_ph_f1_multi_particle_beta_codes_count_as_beta_electrons() {
        // RTYP 1.5 (beta-minus then neutron) contains the digit 1 and carries a beta-minus
        // electron; EC (2.0) does not. f = 0.2 + 0.1.
        let er = 1.0e5;
        let n = nuclide(&[], Some(er), &[(1.0, 0.2), (1.5, 0.1), (2.0, 0.7)]);
        let src = brems_source(&n, 3.0, &BREMS_BOUNDS, 26.0);
        let b = src.bremsstrahlung.as_ref().unwrap();
        assert!(b.missing_inputs.is_empty(), "{:?}", b.missing_inputs);
        let f = 0.3;
        assert!(close(b.by_nuclide[0].mean_beta_energy_eV, er / f));
        let (photons, _, _) = expected_brems(3.0, f, er / f, 26.0, &BREMS_BOUNDS);
        assert!(close(b.by_nuclide[0].photons_s_g, photons));
    }

    #[test]
    fn p140_ph_f1_nuclide_without_beta_minus_branching_is_a_missing_input() {
        // A STYP=1 average energy but no decay mode with a beta-minus electron (f == 0), and
        // a record with no modes at all: the electron count is unknown, so nothing is emitted.
        for modes in [vec![(2.0, 1.0)], Vec::new()] {
            let n = nuclide(&[], Some(1.0e5), &modes);
            let src = brems_source(&n, 1.0, &BREMS_BOUNDS, 26.0);
            let b = src.bremsstrahlung.as_ref().unwrap();
            assert!(!b.inputs_complete, "modes {modes:?}");
            assert_eq!(b.missing_inputs.len(), 1, "modes {modes:?}");
            assert_eq!(b.missing_inputs[0].nuclide, "X");
            assert!(b.by_nuclide.is_empty());
            assert_eq!(b.photons_s_g, 0.0);
        }
    }

    #[test]
    fn p140_ph_f1_guard_pure_beta_minus_emitter_keeps_er_as_the_energy() {
        // BR(beta-) = 1: f = 1 and E0 = ER, so the repair must not move this case.
        let n = nuclide(&[], Some(7.0e5), &[(1.0, 1.0)]);
        let src = brems_source(&n, 2.0, &BREMS_BOUNDS, 26.0);
        let b = src.bremsstrahlung.as_ref().unwrap();
        assert!(close(b.by_nuclide[0].mean_beta_energy_eV, 7.0e5));
        let (photons, power, _) = expected_brems(2.0, 1.0, 7.0e5, 26.0, &BREMS_BOUNDS);
        assert!(close(b.photons_s_g, photons));
        assert!(close(b.power_W_g, power));
    }

    // ---- F6: completeness diagnostics. The field names below are the proposed wire names.

    #[test]
    fn p140_ph_f6_zero_edge_energy_share_is_reported() {
        // Share of the analytic emitted energy a Z E0^2 / 2 that falls below the first
        // nonzero edge u = 10 keV and is therefore not in the grouped photons.
        for er in [1.0e5, 2.5e5, 5.0e5] {
            let n = nuclide(&[], Some(er), &[(1.0, 1.0)]);
            let src = brems_source(&n, 2.0, &[0.0, 1.0e4, 1.0e5, 1.0e6], 26.0);
            let json = serde_json::to_value(src.bremsstrahlung.as_ref().unwrap()).unwrap();
            let e0 = er / 1000.0;
            let u = 10.0_f64;
            let expected = (e0 * u - 0.5 * u * u) / (0.5 * e0 * e0);
            let share = json["zero_lower_edge_energy_fraction"]
                .as_f64()
                .unwrap_or_else(|| panic!("no zero_lower_edge_energy_fraction in {json}"));
            assert!(close(share, expected), "E0 {e0} keV: {share} vs {expected}");
        }
    }

    #[test]
    fn p140_ph_f6_energy_closure_compares_emitted_to_the_analytic_total() {
        // E0 = 120 keV sits inside the [100, 200] keV group; Eq. (67) assigns that group's
        // photons the 150 keV midpoint, and the [10, 100] keV group its 55 keV midpoint, so
        // the emitted energy does not close on a Z E0^2 / 2 per electron.
        let bounds = [0.0, 1.0e4, 1.0e5, 2.0e5, 1.0e6];
        let (activity, z, er) = (4.0, 26.0, 1.2e5);
        let n = nuclide(&[], Some(er), &[(1.0, 1.0)]);
        let src = brems_source(&n, activity, &bounds, z);
        let json = serde_json::to_value(src.bremsstrahlung.as_ref().unwrap()).unwrap();
        let (_, power, zero_edge) = expected_brems(activity, 1.0, er, z, &bounds);
        let e0_keV = er / 1000.0;
        let analytic = activity * A * z * 0.5 * e0_keV * e0_keV * 1000.0 * EV;
        let expected = (power + zero_edge) / analytic;
        assert!(expected > 1.5, "scenario must overshoot: {expected}");
        let closure = json["energy_closure"]
            .as_f64()
            .unwrap_or_else(|| panic!("no energy_closure in {json}"));
        assert!(close(closure, expected), "{closure} vs {expected}");
    }

    // ---- F5: the point-source dose must not be reported while gamma power is unrepresented

    fn source_with_unrepresented_power() -> PhotonSourceOut {
        let normal = nuclide(&[(1.0e6, 1.0)], None, &[]);
        // Decay-record EM energy but no STYP=0 spectrum: its power cannot be placed in groups.
        let mut orphan = nuclide(&[], None, &[]);
        orphan.energies[2] = 2.0e5;
        let r = response();
        let (src, _) = source_for_step(
            &[("A", &normal, 1.0), ("B", &orphan, 1.0)],
            &GAMMA_BOUNDS,
            "test",
            1.0,
            Some(&r),
            &fractions(),
            true,
            2.0,
            0.0,
        )
        .unwrap();
        assert!(src.unrepresented_gamma_power_W_g > 0.0, "precondition");
        src
    }

    #[test]
    fn p140_ph_f5_point_source_dose_is_withheld_while_gamma_power_is_unrepresented() {
        let mut src = source_with_unrepresented_power();
        add_point_source_dose(&mut src, Some(&response()), &point(1.0), 1.0);
        let out = src.point_source_dose.as_ref().unwrap();
        assert!(
            out.gamma_air_dose_Sv_h.is_none(),
            "dose {:?} reported with {} W/g of gamma power unrepresented",
            out.gamma_air_dose_Sv_h,
            src.unrepresented_gamma_power_W_g
        );
        assert!(out.gamma_air_dose_Sv_h_per_g.is_none());
        assert!(out.unavailable_reason.is_some());
    }

    #[test]
    fn p140_ph_f5_unrepresented_gamma_power_is_counted_as_excluded_power() {
        let mut src = source_with_unrepresented_power();
        let missing_W = src.unrepresented_gamma_power_W_g * 1.0;
        add_point_source_dose(&mut src, Some(&response()), &point(1.0), 1.0);
        let out = src.point_source_dose.as_ref().unwrap();
        assert!(
            close(out.excluded_power_W, missing_W),
            "excluded {} vs unrepresented {missing_W}",
            out.excluded_power_W
        );
    }

    // ---- F7: add_point_source_dose is pub and must not trust its options

    fn simple_source(mass_g: f64) -> PhotonSourceOut {
        let n = nuclide(&[(1.0e6, 1.0)], None, &[]);
        let r = response();
        source_for_step(
            &[("A", &n, 2.0)],
            &GAMMA_BOUNDS,
            "test",
            mass_g,
            Some(&r),
            &fractions(),
            true,
            2.0,
            0.0,
        )
        .unwrap()
        .0
    }

    #[test]
    fn p140_ph_f7_point_source_dose_refuses_unusable_distances() {
        // Control: the shortest allowed distance is evaluated.
        let mut src = simple_source(1.0);
        add_point_source_dose(&mut src, Some(&response()), &point(0.3), 1.0);
        let d = src.point_source_dose.as_ref().unwrap().gamma_air_dose_Sv_h;
        assert!(d.is_some_and(f64::is_finite), "{d:?}");
        for bad in [0.0, 0.1, 0.29, -1.0, f64::NAN, f64::INFINITY] {
            let mut src = simple_source(1.0);
            add_point_source_dose(&mut src, Some(&response()), &point(bad), 1.0);
            let out = src.point_source_dose.as_ref().unwrap();
            assert!(
                out.gamma_air_dose_Sv_h.is_none(),
                "distance {bad}: dose {:?}",
                out.gamma_air_dose_Sv_h
            );
            assert!(out.gamma_air_dose_Sv_h_per_g.is_none(), "distance {bad}");
            assert!(
                out.unavailable_reason
                    .as_deref()
                    .is_some_and(|r| r.contains("distance")),
                "distance {bad}: {:?}",
                out.unavailable_reason
            );
            assert!(
                src.by_nuclide
                    .iter()
                    .all(|n| n.point_source_gamma_air_dose_Sv_h.is_none()),
                "distance {bad}: per-nuclide dose reported"
            );
        }
    }

    #[test]
    fn p140_ph_f7_point_source_dose_refuses_unusable_mass() {
        for bad in [0.0, -1.0, f64::NAN] {
            let mut src = simple_source(1.0);
            add_point_source_dose(&mut src, Some(&response()), &point(1.0), bad);
            let out = src.point_source_dose.as_ref().unwrap();
            assert!(
                out.gamma_air_dose_Sv_h.is_none() && out.gamma_air_dose_Sv_h_per_g.is_none(),
                "mass {bad}: dose {:?}, per g {:?}",
                out.gamma_air_dose_Sv_h,
                out.gamma_air_dose_Sv_h_per_g
            );
            assert!(
                out.unavailable_reason
                    .as_deref()
                    .is_some_and(|r| r.contains("mass")),
                "mass {bad}: {:?}",
                out.unavailable_reason
            );
        }
    }
}

mod estimate {
    use super::super::{
        add_point_source_dose, allowed_intervals, contact_extrema, curve_value, dose_range,
        estimate_model, estimate_shape, exp_moments, extent, material_mu, point_candidates,
        point_extrema, source_for_step, source_for_step_with, DoseModel, DoseRange, ModeClass,
        PhotonGroupOut, PhotonResponse, ResponseCurve, SourceModel, ESTIMATE_EXPONENT,
    };
    use crate::run::EV;
    use crate::spec::PointSourceOptions;
    use actinv_data::decay::{DiscreteRadiation, Mode, Nuclide, Spectrum};
    use std::collections::BTreeMap;

    const BOUNDS: [f64; 5] = [0.0, 1.0e4, 1.0e5, 1.0e6, 1.0e7];
    const ESTIMATE: SourceModel = SourceModel {
        estimate_missing: true,
        exclude_xrays: false,
    };

    fn rel(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs().max(1e-300)
    }

    fn mode(rtyp: f64, q: f64, br: f64) -> Mode {
        Mode {
            rtyp,
            rfs: 0.0,
            q,
            dq: 0.0,
            br,
            dbr: 0.0,
        }
    }

    fn line_spectrum(styp: f64, lines: &[(f64, f64)]) -> Spectrum {
        Spectrum {
            styp,
            lcon: 0,
            lcov: 0,
            fd: 1.0,
            d_fd: 0.0,
            average_energy: 0.0,
            d_average_energy: 0.0,
            fc: 0.0,
            d_fc: 0.0,
            discrete: lines
                .iter()
                .map(|&(energy, intensity)| DiscreteRadiation {
                    energy,
                    d_energy: 0.0,
                    rtyp: 0.0,
                    transition_type: 0.0,
                    intensity,
                    d_intensity: 0.0,
                    pair_intensity: 0.0,
                    d_pair_intensity: 0.0,
                    conversion_total: 0.0,
                    d_conversion_total: 0.0,
                    conversion_k: 0.0,
                    d_conversion_k: 0.0,
                    conversion_l: 0.0,
                    d_conversion_l: 0.0,
                })
                .collect(),
            continuous: None,
        }
    }

    fn nuclide(e_light: f64, e_em: f64, modes: Vec<Mode>, spectra: Vec<Spectrum>) -> Nuclide {
        Nuclide {
            mat: 0,
            za: 27060,
            awr: 58.0,
            liso: 0,
            nst: 0,
            half_life: 1.0,
            d_half_life: 0.0,
            energies: vec![e_light, 0.0, e_em],
            modes,
            spectra,
        }
    }

    fn curve(values: [f64; 5]) -> ResponseCurve {
        ResponseCurve {
            energy_eV: vec![1.0e3, 1.0e4, 1.0e5, 1.0e6, 1.0e7],
            values_cm2_g: values.to_vec(),
        }
    }

    fn response() -> PhotonResponse {
        let mut elements = BTreeMap::new();
        elements.insert("H".to_string(), curve([4500.0, 5.0, 0.15, 0.06, 0.03]));
        PhotonResponse {
            schema: "actinv-photon-response-1".into(),
            provenance: serde_json::Value::Null,
            air_mass_energy_absorption: curve([3000.0, 10.0, 0.2, 0.03, 0.05]),
            air_mass_attenuation: Some(curve([4000.0, 12.0, 0.17, 0.06, 0.04])),
            element_mass_attenuation: elements,
        }
    }

    fn fractions() -> BTreeMap<String, f64> {
        BTreeMap::from([("H".to_string(), 1.0)])
    }

    fn build(
        nu: &Nuclide,
        activity: f64,
        model: &SourceModel,
    ) -> (
        super::super::PhotonSourceOut,
        super::super::PhotonDiagnostics,
    ) {
        source_for_step_with(
            &[("Co60", nu, activity)],
            &BOUNDS,
            "test",
            2.0,
            Some(&response()),
            &fractions(),
            true,
            2.0,
            0.0,
            model,
        )
        .unwrap()
    }

    fn beta_minus() -> Nuclide {
        nuclide(2.0e5, 7.5e4, vec![mode(1.0, 0.0, 1.0)], vec![])
    }

    #[test]
    fn closed_form_matches_quadrature() {
        let (c, k, lo, hi) = (2.5, 4.0e-6, 3.0e5, 9.0e5);
        let (n, e) = exp_moments(c, k, lo, hi);
        let steps = 400_000;
        let dx = (hi - lo) / steps as f64;
        let (mut n_ref, mut e_ref) = (0.0, 0.0);
        for i in 0..steps {
            let x = lo + (i as f64 + 0.5) * dx;
            let y = c * (-k * x).exp();
            n_ref += y * dx;
            e_ref += x * y * dx;
        }
        assert!(rel(n, n_ref) < 1e-10, "{n} {n_ref}");
        assert!(rel(e, e_ref) < 1e-10, "{e} {e_ref}");
    }

    #[test]
    fn estimate_energy_is_the_mean_em_energy() {
        let nu = beta_minus();
        let model = estimate_model(&nu).unwrap();
        assert_eq!(model.mode, ModeClass::BetaMinus);
        assert_eq!(model.e_max_eV, 4.0e5);
        let sh = estimate_shape(&nu, &model, &BOUNDS).unwrap();
        let energy: f64 = sh.group_moment.iter().sum::<f64>() + sh.under_energy + sh.over_energy;
        assert!(rel(energy, 7.5e4) < 1e-12, "{energy}");
        let count: f64 = sh.group_count.iter().sum::<f64>() + sh.under_count + sh.over_count;
        // Independent closed form over (0, E_max]: C = E a^2 / (E_max^2 (1 - (1 + a) e^-a)).
        let a = ESTIMATE_EXPONENT;
        let c = 7.5e4 * a * a / (4.0e5_f64.powi(2) * (1.0 - (1.0 + a) * (-a).exp()));
        let count_ref = c * 4.0e5 * (1.0 - (-a).exp()) / a;
        assert!(rel(count, count_ref) < 1e-12, "{count} {count_ref}");
        assert!(rel(sh.source_count, count_ref) < 1e-12);
    }

    #[test]
    fn photons_beyond_the_structure_are_overflow_and_energy_is_conserved() {
        let nu = nuclide(2.0e6, 7.5e4, vec![mode(1.0, 0.0, 1.0)], vec![]);
        let model = estimate_model(&nu).unwrap();
        let short = [0.0, 1.0e4, 1.0e5, 1.0e6];
        let sh = estimate_shape(&nu, &model, &short).unwrap();
        assert!(sh.over_energy > 0.0 && sh.under_energy == 0.0);
        let energy: f64 = sh.group_moment.iter().sum::<f64>() + sh.under_energy + sh.over_energy;
        assert!(rel(energy, 7.5e4) < 1e-12);
    }

    #[test]
    fn q_value_caps_e_max() {
        let capped = nuclide(0.0, 1.0e5, vec![mode(2.0, 1.0e6, 1.0)], vec![]);
        let m = estimate_model(&capped).unwrap();
        assert_eq!(m.mode, ModeClass::BetaPlusEc);
        assert_eq!((m.e_max_manual_eV, m.e_max_eV), (5.0e6, 1.0e6));
        assert_eq!(m.q_cap_eV, Some(1.0e6));
        // A larger Q leaves the manual E_max; no Q-value leaves no cap.
        let loose = nuclide(0.0, 1.0e5, vec![mode(2.0, 8.0e6, 1.0)], vec![]);
        let m = estimate_model(&loose).unwrap();
        assert_eq!((m.e_max_eV, m.q_cap_eV), (5.0e6, Some(8.0e6)));
        let none = nuclide(0.0, 1.0e5, vec![mode(2.0, 0.0, 1.0)], vec![]);
        let m = estimate_model(&none).unwrap();
        assert_eq!((m.e_max_eV, m.q_cap_eV), (5.0e6, None));
        // A mode without branching does not set the cap.
        let zero = nuclide(
            0.0,
            1.0e5,
            vec![mode(1.0, 9.0e6, 0.0), mode(2.0, 1.0e6, 1.0)],
            vec![],
        );
        let m = estimate_model(&zero).unwrap();
        assert_eq!((m.mode, m.q_cap_eV), (ModeClass::BetaPlusEc, Some(1.0e6)));
    }

    #[test]
    fn dominant_mode_sets_e_max() {
        // The larger summed branching ratio wins, and the Q-value cap spans every mode.
        let nu = nuclide(
            1.0e5,
            3.0e4,
            vec![mode(1.0, 2.0e6, 0.3), mode(3.0, 5.0e4, 0.7)],
            vec![],
        );
        let m = estimate_model(&nu).unwrap();
        assert_eq!(m.mode, ModeClass::IsomericTransition);
        assert_eq!((m.e_max_manual_eV, m.e_max_eV), (3.0e4, 3.0e4));
        assert_eq!(m.q_cap_eV, Some(2.0e6));
        // Ties go to beta-minus; the sequential decay 1.5 is a beta-minus mode.
        let tie = nuclide(
            1.0e5,
            3.0e4,
            vec![mode(1.5, 0.0, 0.5), mode(2.0, 0.0, 0.5)],
            vec![],
        );
        let m = estimate_model(&tie).unwrap();
        assert_eq!((m.mode, m.e_max_eV), (ModeClass::BetaMinus, 2.0e5));
        // RTYP 10 (unknown origin), alpha and a record without modes are other.
        for modes in [
            vec![mode(10.0, 0.0, 1.0)],
            vec![mode(4.0, 0.0, 1.0)],
            Vec::new(),
        ] {
            let m = estimate_model(&nuclide(1.0e5, 3.0e4, modes, vec![])).unwrap();
            assert_eq!((m.mode, m.e_max_eV), (ModeClass::Other, 5.0e6));
        }
        // A beta-minus record without a light-particle energy falls back to 5 MeV.
        let m = estimate_model(&nuclide(0.0, 3.0e4, vec![mode(1.0, 0.0, 1.0)], vec![])).unwrap();
        assert_eq!(m.e_max_eV, 5.0e6);
        assert!(estimate_model(&nuclide(1.0e5, 0.0, vec![mode(1.0, 0.0, 1.0)], vec![])).is_none());
    }

    #[test]
    fn estimate_books_power_as_estimated_not_unrepresented() {
        let nu = beta_minus();
        let expected = 3.0e6 * 7.5e4 * EV;
        let (src, diag) = build(&nu, 3.0e6, &ESTIMATE);
        assert!(rel(src.estimated_gamma_power_W_g.unwrap(), expected) < 1e-12);
        assert_eq!(src.unrepresented_gamma_power_W_g, 0.0);
        assert!(rel(src.source_power_W_g, expected) < 1e-12);
        assert!(diag
            .nuclides_with_em_energy_but_no_photon_spectrum
            .is_empty());
        assert_eq!(diag.nuclides_with_estimated_photon_spectrum.len(), 1);
        let n = &src.estimated_spectra.as_ref().unwrap().by_nuclide[0];
        assert!(rel(n.power_W_g, expected) < 1e-12);
        assert!(rel(n.photons_s_g, 3.0e6 * n.photons_per_decay) < 1e-12);
        // The default books the same power as unrepresented.
        let (report, _) = build(&nu, 3.0e6, &SourceModel::default());
        assert_eq!(report.unrepresented_gamma_power_W_g, expected);
        assert_eq!(report.source_power_W_g, 0.0);
        assert!(report.estimated_spectra.is_none() && report.estimated_gamma_power_W_g.is_none());
    }

    /// Contact proxy per unit power at one energy, from the response directly (B = 2).
    fn contact_rho(e: f64) -> f64 {
        let r = response();
        let ratio = curve_value(&r.air_mass_energy_absorption, e).unwrap()
            / material_mu(&r, &fractions(), e).unwrap();
        ratio * 1000.0 * 3600.0
    }

    fn contact_range(groups: &[PhotonGroupOut], e_cap: f64) -> DoseRange {
        let r = response();
        let f = fractions();
        let value = |e: f64| {
            Some(
                curve_value(&r.air_mass_energy_absorption, e)? / material_mu(&r, &f, e)?
                    * 1000.0
                    * 3600.0,
            )
        };
        let extrema = |a: f64, b: f64| contact_extrema(&r, &f, 2.0, a, b);
        let model = DoseModel {
            value: &value,
            extrema: &extrema,
        };
        dose_range(groups, e_cap, 1.0e3, &model).range.unwrap()
    }

    #[test]
    fn contact_bounds_contain_the_estimate_and_are_exact_extrema() {
        let nu = beta_minus();
        let (src, _) = build(&nu, 3.0e6, &ESTIMATE);
        let est = src.estimated_spectra.as_ref().unwrap();
        let n = &est.by_nuclide[0];
        let range = n.contact_gamma_air_dose_proxy_Gy_h.as_ref().unwrap();
        assert!(range.lower <= range.estimate && range.estimate <= range.upper);
        let reference: f64 = n
            .groups
            .iter()
            .filter(|g| g.power_W_g > 0.0)
            .map(|g| g.power_W_g * contact_rho(g.centroid_eV))
            .sum();
        assert!(rel(range.estimate, reference) < 1e-12);
        // No Q-value: every group below the top of the structure counts.
        assert_eq!(n.e_cap_eV, 1.0e7);
        let power: f64 = n.groups.iter().map(|g| g.power_W_g).sum();
        // The part of the first group below the response's lowest energy gives no dose.
        assert_eq!(range.lower, 0.0);
        let (_, hi) = contact_extrema(&response(), &fractions(), 2.0, 1.0e3, 1.0e7).unwrap();
        assert!(rel(range.upper, power * hi) < 1e-12);
        // With no evaluated nuclide the step's estimate is the estimated nuclide's.
        let step = &est.contact_gamma_air_dose_proxy_Gy_h;
        assert_eq!(step.represented_only, Some(0.0));
        assert!(rel(step.estimate.unwrap(), range.estimate) < 1e-12);
        assert!(rel(step.upper.unwrap(), range.upper) < 1e-12);
        assert!(rel(step.estimated_share.unwrap(), 1.0) < 1e-12);
        assert!(rel(range.share_of_step_estimate.unwrap(), 1.0) < 1e-12);
    }

    #[test]
    fn q_cap_narrows_the_bounds_to_the_intervals_below_it() {
        let nu = nuclide(2.0e5, 7.5e4, vec![mode(1.0, 5.0e4, 1.0)], vec![]);
        let (src, _) = build(&nu, 3.0e6, &ESTIMATE);
        let n = &src.estimated_spectra.as_ref().unwrap().by_nuclide[0];
        assert_eq!(
            (n.e_max_manual_eV, n.e_max_eV, n.e_cap_eV),
            (4.0e5, 5.0e4, 5.0e4)
        );
        assert_eq!(
            allowed_intervals(&BOUNDS, n.e_cap_eV),
            vec![[0.0, 1.0e4], [1.0e4, 5.0e4]]
        );
        let range = n.contact_gamma_air_dose_proxy_Gy_h.as_ref().unwrap();
        let power: f64 = n.groups.iter().map(|g| g.power_W_g).sum();
        let (r, f) = (response(), fractions());
        let (_, hi_a) = contact_extrema(&r, &f, 2.0, 1.0e3, 1.0e4).unwrap();
        let (_, hi_b) = contact_extrema(&r, &f, 2.0, 1.0e4, 5.0e4).unwrap();
        assert_eq!(range.lower, 0.0);
        assert!(rel(range.upper, power * hi_a.max(hi_b)) < 1e-12);
        assert!(range.upper >= range.estimate);
    }

    #[test]
    fn power_law_ratio_has_its_extremum_at_an_endpoint() {
        let (r, f) = (response(), fractions());
        // One log-log piece (1e4 to 1e5 eV): the air-to-material ratio is a power law.
        let (lo, hi) = contact_extrema(&r, &f, 2.0, 2.0e4, 8.0e4).unwrap();
        let (a, b) = (contact_rho(2.0e4), contact_rho(8.0e4));
        assert!(rel(lo, a.min(b)) < 1e-12 && rel(hi, a.max(b)) < 1e-12);
        // Over the whole table no energy leaves the extrema.
        let (lo, hi) = contact_extrema(&r, &f, 2.0, 1.0e3, 1.0e7).unwrap();
        for i in 0..=4000 {
            let e = 1.0e3 * 1.0e4_f64.powf(i as f64 / 4000.0);
            let v = contact_rho(e.min(1.0e7));
            assert!(
                v >= lo * (1.0 - 1e-12) && v <= hi * (1.0 + 1e-12),
                "{e}: {v}"
            );
        }
        // Past the top of the table the extrema are unavailable.
        assert!(contact_extrema(&r, &f, 2.0, 1.0e6, 2.0e7).is_none());
    }

    #[test]
    fn point_source_curve_with_an_interior_maximum_is_found() {
        // f(E) = E exp(-1e-6 E) peaks at E* = 1/1e-6 = 1e6 eV, above both end values.
        let values = point_candidates(1.0, 1.0, 1.0, Some((1.0e-6, 1.0)), 1.0e5, 1.0e7);
        assert_eq!(values.len(), 3);
        let (_, hi) = extent(&values);
        let end = |e: f64| e * (-1.0e-6 * e).exp();
        assert!(rel(hi, 1.0e6 * (-1.0_f64).exp()) < 1e-12);
        assert!(hi > end(1.0e5) && hi > end(1.0e7));
        // A stationary point outside the interval, or no attenuation, adds no candidate.
        assert_eq!(
            point_candidates(1.0, 1.0, 1.0, Some((1.0e-6, 1.0)), 1.0e7, 2.0e7).len(),
            2
        );
        assert_eq!(point_candidates(1.0, 1.0, 1.0, None, 1.0e5, 1.0e7).len(), 2);
        // Dense scan: nothing exceeds the extrema.
        let (lo, hi) = extent(&values);
        for i in 0..=10_000 {
            let e = 1.0e5 + (1.0e7 - 1.0e5) * i as f64 / 10_000.0;
            assert!(end(e) >= lo * (1.0 - 1e-12) && end(e) <= hi * (1.0 + 1e-12));
        }
    }

    #[test]
    fn evaluated_spectrum_with_arbitrary_lines_lies_within_the_bounds() {
        // Lines at arbitrary energies, none above the cap; the model's own dose.
        let lines = [(3.3e3, 0.2), (4.7e4, 0.5), (7.7e5, 0.1), (2.9e6, 0.01)];
        let e_em: f64 = lines.iter().map(|&(e, y)| e * y).sum();
        let nu = nuclide(
            0.0,
            e_em,
            vec![mode(2.0, 0.0, 1.0)],
            vec![line_spectrum(0.0, &lines)],
        );
        let point = PointSourceOptions {
            distance_m: 1.0,
            air_attenuation: true,
            air_density_g_cm3: 1.20479e-3,
        };
        let (mut src, _) = build(&nu, 3.0e6, &SourceModel::default());
        add_point_source_dose(&mut src, Some(&response()), &point, 2.0);
        let proxy = src.contact_gamma_air_dose_proxy_Gy_h.unwrap();
        let dose = src
            .point_source_dose
            .as_ref()
            .unwrap()
            .gamma_air_dose_Sv_h
            .unwrap();
        let r = response();
        let value = |e: f64| {
            let mu_en = curve_value(&r.air_mass_energy_absorption, e)?;
            let mu_rho = curve_value(r.air_mass_attenuation.as_ref().unwrap(), e)?;
            Some(
                mu_en * 0.1 * (-mu_rho * point.air_density_g_cm3 * 100.0).exp()
                    / (4.0 * std::f64::consts::PI)
                    * 3600.0
                    * 2.0,
            )
        };
        let extrema =
            |a: f64, b: f64| point_extrema(&r, r.air_mass_attenuation.as_ref(), &point, 2.0, a, b);
        let point_model = DoseModel {
            value: &value,
            extrema: &extrema,
        };
        for cap in [1.0e7, 3.0e6] {
            let contact = contact_range(&src.groups, cap);
            assert!(rel(contact.estimate, proxy) < 1e-12);
            assert!(
                contact.lower <= proxy && proxy <= contact.upper,
                "cap {cap}"
            );
            let range = dose_range(&src.groups, cap, 1.0e3, &point_model)
                .range
                .unwrap();
            assert!(rel(range.estimate, dose) < 1e-12);
            assert!(range.lower <= dose && dose <= range.upper, "cap {cap}");
        }
    }

    #[test]
    fn point_source_dose_is_given_with_bounds_instead_of_withheld() {
        let nu = beta_minus();
        let point = PointSourceOptions {
            distance_m: 1.0,
            air_attenuation: true,
            air_density_g_cm3: 1.20479e-3,
        };
        let (mut src, _) = build(&nu, 3.0e6, &ESTIMATE);
        add_point_source_dose(&mut src, Some(&response()), &point, 2.0);
        let dose = src
            .point_source_dose
            .as_ref()
            .unwrap()
            .gamma_air_dose_Sv_h
            .unwrap();
        let est = src.estimated_spectra.as_ref().unwrap();
        let step = est.point_source_gamma_air_dose_Sv_h.as_ref().unwrap();
        assert_eq!(step.represented_only, Some(0.0));
        let (value, lower, upper) = (
            step.estimate.unwrap(),
            step.lower.unwrap(),
            step.upper.unwrap(),
        );
        assert!(lower <= value && value <= upper && lower < upper);
        assert_eq!(dose, value);
        let own = est.by_nuclide[0]
            .point_source_gamma_air_dose_Sv_h
            .as_ref()
            .unwrap();
        assert!(rel(own.estimate, value) < 1e-12);
        // Without the estimate the dose stays withheld.
        let (mut report, _) = build(&nu, 3.0e6, &SourceModel::default());
        add_point_source_dose(&mut report, Some(&response()), &point, 2.0);
        let out = report.point_source_dose.as_ref().unwrap();
        assert!(out.gamma_air_dose_Sv_h.is_none() && out.unavailable_reason.is_some());
        assert!(report.estimated_spectra.is_none());
    }

    #[test]
    fn step_point_source_dose_is_the_estimate_by_definition() {
        // An evaluated and an estimated nuclide share the 10 to 100 keV group, so one dose
        // of the combined groups would differ from the sum at each nuclide's own centroid.
        let evaluated = nuclide(
            0.0,
            4.7e4 * 0.5,
            vec![mode(2.0, 0.0, 1.0)],
            vec![line_spectrum(0.0, &[(4.7e4, 0.5)])],
        );
        let estimated = beta_minus();
        let point = PointSourceOptions {
            distance_m: 1.0,
            air_attenuation: true,
            air_density_g_cm3: 1.20479e-3,
        };
        let (mut src, _) = source_for_step_with(
            &[("Fe59", &evaluated, 3.0e6), ("Co60", &estimated, 3.0e6)],
            &BOUNDS,
            "test",
            2.0,
            Some(&response()),
            &fractions(),
            true,
            2.0,
            0.0,
            &ESTIMATE,
        )
        .unwrap();
        add_point_source_dose(&mut src, Some(&response()), &point, 2.0);
        let out = src.point_source_dose.as_ref().unwrap();
        let step = src
            .estimated_spectra
            .as_ref()
            .unwrap()
            .point_source_gamma_air_dose_Sv_h
            .as_ref()
            .unwrap();
        let own = src.estimated_spectra.as_ref().unwrap().by_nuclide[0]
            .point_source_gamma_air_dose_Sv_h
            .as_ref()
            .unwrap()
            .estimate;
        assert_eq!(out.gamma_air_dose_Sv_h, step.estimate);
        assert_eq!(
            out.gamma_air_dose_Sv_h_per_g,
            step.estimate.map(|d| d / 2.0)
        );
        assert!(out.unavailable_reason.is_none());
        assert!(rel(step.estimate.unwrap(), step.represented_only.unwrap() + own) < 1e-12);
    }

    fn xray_nuclide(e_em: f64) -> Nuclide {
        nuclide(
            0.0,
            e_em,
            vec![mode(2.0, 0.0, 1.0)],
            vec![
                line_spectrum(0.0, &[(1.0e5, 1.0)]),
                line_spectrum(9.0, &[(2.0e4, 0.5)]),
            ],
        )
    }

    #[test]
    fn xray_exclusion_removes_the_scaled_styp9_power() {
        // Evaluated total 1.1e5 eV against a mean EM energy of 2.2e5 eV: scale 2.
        let nu = xray_nuclide(2.2e5);
        let on = SourceModel {
            estimate_missing: false,
            exclude_xrays: true,
        };
        let (src, diag) = build(&nu, 4.0e3, &on);
        let excluded = 4.0e3 * 2.0 * 0.5 * 2.0e4 * EV;
        assert!(rel(src.excluded_xray_power_W_g.unwrap(), excluded) < 1e-12);
        assert!(rel(diag.excluded_xray_power_W_g, excluded) < 1e-12);
        assert!(rel(src.by_nuclide[0].excluded_xray_power_W_g.unwrap(), excluded) < 1e-12);
        assert!(rel(src.source_power_W_g, 4.0e3 * 2.0 * 1.0e5 * EV) < 1e-12);
        assert_eq!(src.unrepresented_gamma_power_W_g, 0.0);
        assert_eq!(src.lines.len(), 1);
        assert_eq!(src.lines[0].energy_eV, 1.0e5);
        let (full, _) = build(&nu, 4.0e3, &SourceModel::default());
        assert!(rel(full.source_power_W_g, 4.0e3 * 2.2e5 * EV) < 1e-12);
        assert!(full.excluded_xray_power_W_g.is_none());
        assert!(rel(src.source_power_W_g + excluded, full.source_power_W_g) < 1e-12);
        assert_eq!(src.by_nuclide[0].energy_normalization, 2.0);
    }

    #[test]
    fn xray_only_nuclide_is_excluded_not_unrepresented() {
        let nu = nuclide(
            0.0,
            1.0e4,
            vec![mode(2.0, 0.0, 1.0)],
            vec![line_spectrum(9.0, &[(2.0e4, 0.5)])],
        );
        let on = SourceModel {
            estimate_missing: false,
            exclude_xrays: true,
        };
        let (src, diag) = build(&nu, 4.0e3, &on);
        assert_eq!(src.unrepresented_gamma_power_W_g, 0.0);
        assert!(diag
            .nuclides_with_em_energy_but_no_photon_spectrum
            .is_empty());
        assert_eq!(src.source_power_W_g, 0.0);
        assert!(rel(src.excluded_xray_power_W_g.unwrap(), 4.0e3 * 1.0e4 * EV) < 1e-12);
        // Kept, the same nuclide is an ordinary source.
        let (full, _) = build(&nu, 4.0e3, &SourceModel::default());
        assert!(rel(full.source_power_W_g, 4.0e3 * 1.0e4 * EV) < 1e-12);
    }

    #[test]
    fn default_output_has_no_new_keys() {
        let nu = xray_nuclide(1.1e5);
        let (src, diag) = source_for_step(
            &[("Co60", &nu, 1.0)],
            &BOUNDS,
            "test",
            1.0,
            Some(&response()),
            &fractions(),
            true,
            2.0,
            0.0,
        )
        .unwrap();
        let value = serde_json::to_value(&src).unwrap();
        for key in [
            "estimated_gamma_power_W_g",
            "excluded_xray_power_W_g",
            "estimated_spectra",
        ] {
            assert!(value.get(key).is_none(), "{key}");
        }
        assert!(value["by_nuclide"][0]
            .get("excluded_xray_power_W_g")
            .is_none());
        let value = serde_json::to_value(&diag).unwrap();
        for key in [
            "nuclides_with_estimated_photon_spectrum",
            "estimated_gamma_power_W_g",
            "excluded_xray_power_W_g",
        ] {
            assert!(value.get(key).is_none(), "{key}");
        }
    }
}
