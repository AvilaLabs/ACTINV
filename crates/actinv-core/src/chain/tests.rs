//! Unit tests for the decay network and the reaction-rate assembly.
use super::*;
use crate::gas;
use crate::quantity::{ParticleFlux, RatePerBarnSecond};
use actinv_data::decay::Mode;
use actinv_data::decay::Nuclide;
use actinv_data::library::{Library, Row};

fn nuclide(za: i32, liso: i32, half_life: f64, modes: &[(f64, f64, f64)]) -> Nuclide {
    Nuclide {
        mat: 0,
        za,
        awr: 0.0,
        liso,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: modes
            .iter()
            .map(|&(rtyp, rfs, br)| Mode {
                rtyp,
                rfs,
                q: 0.0,
                dq: 0.0,
                br,
                dbr: 0.0,
            })
            .collect(),
        spectra: Vec::new(),
    }
}

fn network(nuclides: Vec<Nuclide>) -> Chain {
    build(&nuclides.into_iter().map(|n| ((n.za, n.liso), n)).collect())
}

fn entries(chain: &Chain, column: (i32, i32)) -> Vec<(usize, f64)> {
    let k = chain.index[&column];
    let mut out: Vec<_> = chain
        .decay
        .iter()
        .filter(|t| t.1 == k)
        .map(|t| (t.0, t.2))
        .collect();
    out.sort_by_key(|entry| entry.0);
    out
}

#[test]
fn branching_shortfall_goes_to_leakage_and_excess_is_scaled_away() {
    let l = std::f64::consts::LN_2 / 10.0;
    // JEFF-3.3 Ir-169 lists only its 45% alpha branch; UKDD-2020 Er-152 sums to 1.01.
    let chain = network(vec![
        nuclide(77_169, 0, 10.0, &[(4.0, 0.0, 0.45)]),
        nuclide(75_165, 0, 0.0, &[]),
        nuclide(68_152, 0, 10.0, &[(1.0, 0.0, 0.61), (2.0, 0.0, 0.40)]),
        nuclide(69_152, 0, 0.0, &[]),
        nuclide(67_152, 0, 0.0, &[]),
    ]);
    let (ir, re) = (chain.index[&(77_169, 0)], chain.index[&(75_165, 0)]);
    assert_eq!(
        entries(&chain, (77_169, 0)),
        vec![(re, l * 0.45), (ir, -l), (chain.leak, l * (1.0 - 0.45))]
    );
    for column in [(77_169, 0), (68_152, 0)] {
        let net: f64 = entries(&chain, column).iter().map(|entry| entry.1).sum();
        assert!(net.abs() <= 1e-15 * l, "{column:?} loses {net}");
    }
    assert!(entries(&chain, (68_152, 0))
        .iter()
        .all(|entry| entry.0 != chain.leak));
    assert_eq!(
        chain.ledger.branching_sums,
        vec![((68_152, 0), 0.61 + 0.40), ((77_169, 0), 0.45)]
    );
}

#[test]
fn rounding_level_branching_sums_are_left_exact() {
    let l = std::f64::consts::LN_2 / 10.0;
    let chain = network(vec![
        nuclide(27_060, 0, 10.0, &[(1.0, 0.0, 0.9999995)]),
        nuclide(28_060, 0, 0.0, &[]),
    ]);
    let ni = chain.index[&(28_060, 0)];
    let produced = entries(&chain, (27_060, 0))
        .into_iter()
        .find(|entry| entry.0 == ni)
        .unwrap();
    assert_eq!(produced.1.to_bits(), (l * 0.9999995).to_bits());
    assert!(chain.ledger.branching_sums.is_empty());
    assert!(chain.decay.iter().all(|t| t.0 != chain.leak));
}

#[test]
fn a_transition_resolving_to_its_own_parent_is_booked_to_leakage() {
    let l = std::f64::consts::LN_2 / 10.0;
    // An isomeric transition from the ground state to an absent isomer falls back to the ground state.
    let chain = network(vec![nuclide(49_115, 0, 10.0, &[(3.0, 1.0, 1.0)])]);
    let k = chain.index[&(49_115, 0)];
    assert_eq!(entries(&chain, (49_115, 0)), vec![(k, -l), (chain.leak, l)]);
    assert_eq!(chain.ledger.daughters_missing.len(), 1);
}

#[test]
fn a_radioactive_state_without_decay_modes_decays_into_leakage() {
    let l = std::f64::consts::LN_2 / 2.0;
    // The P11 fixture's Mn-56 and Mn-57 carry a half-life and NDK = 0.
    let chain = network(vec![nuclide(25_056, 0, 2.0, &[])]);
    let k = chain.index[&(25_056, 0)];
    assert_eq!(entries(&chain, (25_056, 0)), vec![(k, -l), (chain.leak, l)]);
    assert_eq!(chain.ledger.branching_sums, vec![((25_056, 0), 0.0)]);
    assert!(chain.ledger.branching_sums[0].1.is_sign_positive());
}

fn network_with_sf(nuclides: Vec<Nuclide>, yields: &SpontaneousYields) -> Chain {
    build_with_spontaneous(
        &nuclides.into_iter().map(|n| ((n.za, n.liso), n)).collect(),
        Some(yields),
    )
}

/// A synthetic parent with an alpha branch and an SF branch, and two stable fragment states.
fn sf_parent_and_fragments() -> Vec<Nuclide> {
    vec![
        nuclide(98_252, 0, 10.0, &[(4.0, 0.0, 0.75), (6.0, 0.0, 0.25)]),
        nuclide(96_248, 0, 0.0, &[]),
        nuclide(54_140, 0, 0.0, &[]),
        nuclide(38_094, 0, 0.0, &[]),
    ]
}

#[test]
fn spontaneous_fission_with_yields_feeds_products_and_moves_nothing_to_leakage() {
    let l = std::f64::consts::LN_2 / 10.0;
    // Two fragments of yield 1 each: two product atoms per fission (a synthetic evaluation).
    let yields: SpontaneousYields = HashMap::from([(
        (98_252, 0),
        BTreeMap::from([((54_140, 0), 1.0), ((38_094, 0), 1.0)]),
    )]);
    let chain = network_with_sf(sf_parent_and_fragments(), &yields);
    let parent = chain.index[&(98_252, 0)];
    let (cm, xe, sr) = (
        chain.index[&(96_248, 0)],
        chain.index[&(54_140, 0)],
        chain.index[&(38_094, 0)],
    );
    let sf_rate = l * 0.25;
    let column = entries(&chain, (98_252, 0));
    let into = |row: usize| -> f64 {
        column
            .iter()
            .filter(|entry| entry.0 == row)
            .map(|entry| entry.1)
            .sum()
    };
    assert_eq!(into(parent), -l);
    assert_eq!(into(cm), l * 0.75);
    assert_eq!(into(xe), sf_rate);
    assert_eq!(into(sr), sf_rate);
    // lambda * BR_SF * 2 product atoms per decay, and nothing on leakage.
    assert_eq!(into(xe) + into(sr), 2.0 * sf_rate);
    assert_eq!(into(chain.leak), 0.0);
    assert!(column.iter().all(|entry| entry.0 != chain.leak));
    assert_eq!(chain.ledger.sf_branches, 0);
    assert_eq!(chain.ledger.sf_routed, vec![(98_252, 0)]);
    assert!(chain.ledger.sf_uncovered.is_empty());
    assert!(chain.ledger.sf_product_leakage.is_empty());
    // The fission count and neutron source still see the decay rate.
    assert_eq!(chain.ledger.sf_decay, vec![(parent, sf_rate)]);
}

#[test]
fn spontaneous_fission_without_yield_data_stays_on_leakage_and_is_listed() {
    let l = std::f64::consts::LN_2 / 10.0;
    // Yields exist, but for another parent: this state is uncovered.
    let yields: SpontaneousYields = HashMap::from([(
        (96_244, 0),
        BTreeMap::from([((54_140, 0), 1.0), ((38_094, 0), 1.0)]),
    )]);
    let chain = network_with_sf(sf_parent_and_fragments(), &yields);
    let parent = chain.index[&(98_252, 0)];
    let column = entries(&chain, (98_252, 0));
    let leaked: f64 = column
        .iter()
        .filter(|entry| entry.0 == chain.leak)
        .map(|entry| entry.1)
        .sum();
    assert_eq!(leaked, l * 0.25);
    for product in [(54_140, 0), (38_094, 0)] {
        assert!(column.iter().all(|entry| entry.0 != chain.index[&product]));
    }
    assert_eq!(chain.ledger.sf_branches, 1);
    assert!(chain.ledger.sf_routed.is_empty());
    assert_eq!(chain.ledger.sf_uncovered, vec![(98_252, 0)]);
    assert_eq!(chain.ledger.sf_decay, vec![(parent, l * 0.25)]);
    // Without any yield input the matrix is exactly `build`'s.
    let plain = network(sf_parent_and_fragments());
    let none = build_with_spontaneous(
        &sf_parent_and_fragments()
            .into_iter()
            .map(|n| ((n.za, n.liso), n))
            .collect(),
        None,
    );
    assert_eq!(plain.decay, none.decay);
    assert_eq!(plain.ledger.sf_branches, 1);
    assert!(plain.ledger.sf_uncovered.is_empty());
}

#[test]
fn a_routed_product_absent_from_the_decay_library_is_booked_to_leakage_by_name() {
    let l = std::f64::consts::LN_2 / 10.0;
    let yields: SpontaneousYields = HashMap::from([(
        (98_252, 0),
        BTreeMap::from([((54_140, 0), 1.0), ((38_094, 0), 1.0)]),
    )]);
    let mut nuclides = sf_parent_and_fragments();
    nuclides.pop(); // Sr-94 has no decay-library entry
    let chain = network_with_sf(nuclides, &yields);
    let column = entries(&chain, (98_252, 0));
    let leaked: f64 = column
        .iter()
        .filter(|entry| entry.0 == chain.leak)
        .map(|entry| entry.1)
        .sum();
    assert_eq!(leaked, l * 0.25);
    assert_eq!(
        chain.ledger.sf_product_leakage,
        vec![SpontaneousProductLeakage {
            parent: "98252_0".into(),
            product: "38094_0".into(),
            yield_value: 1.0,
            production_rate_per_parent_s: l * 0.25,
        }]
    );
    assert_eq!(chain.ledger.sf_branches, 0);
}

#[test]
fn derivative_free_assembly_preserves_rates_and_ledger() {
    let library = Library {
        rows: vec![
            Row {
                target: 0,
                mt: 102,
                zap: 26_057,
                lfs: 0,
                lmf: 3,
            },
            Row {
                target: 0,
                mt: 1,
                zap: -1,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![9.0, 1.0, 3.0, 8.0, 7.0, 2.0, 4.0, 6.0],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    };
    let chain = Chain {
        index: HashMap::from([((26_056, 0), 0), ((26_057, 0), 1)]),
        keys: vec![(26_056, 0), (26_057, 0)],
        lambda: vec![0.0, 0.0],
        decay: Vec::new(),
        leak: 2,
        unit: 3,
        n: 4,
        ledger: ChainLedger::default(),
    };
    let flux = [0.0, 5.0, 7.0, 0.0];
    let targets = [(26_056, 0)];
    let yields = HashMap::new();
    let mut plain_ledger = RateLedger::default();
    let plain = reaction_rates(
        &library,
        &targets,
        &flux,
        &chain,
        &yields,
        &mut plain_ledger,
        None,
        None,
        false,
    );
    let mut derivative_ledger = RateLedger::default();
    let with_derivatives = reaction_rates_with_derivatives(
        &library,
        &targets,
        &flux,
        &chain,
        &yields,
        &mut derivative_ledger,
        None,
        None,
        false,
    );

    assert_eq!(plain, with_derivatives.triplets);
    assert_eq!(plain_ledger, derivative_ledger);
    assert_eq!(with_derivatives.derivatives.len(), library.rows.len());
    let rate_per_barn =
        RatePerBarnSecond::from_particle_flux(ParticleFlux::sum_groups(&flux)).get();
    assert_eq!(
        plain[0].2.to_bits(),
        (library.one_group(0, &flux) * rate_per_barn).to_bits()
    );
    assert_eq!(
        plain[1].2.to_bits(),
        (-library.one_group(1, &flux) * rate_per_barn).to_bits()
    );
}

// ---- P92 gas ----

#[test]
fn ensure_light_states_is_a_no_op_when_all_present() {
    let mut nuclides = vec![nuclide(25_056, 0, 2.0, &[])];
    for za in gas::LIGHT_STATES {
        nuclides.push(nuclide(za.0, za.1, 0.0, &[]));
    }
    let chain = network(nuclides);
    let (before_n, before_leak, before_unit) = (chain.n, chain.leak, chain.unit);
    let before_decay = chain.decay.clone();
    let (same, missing) = ensure_light_states(chain);
    assert!(missing.is_empty());
    assert_eq!(same.n, before_n);
    assert_eq!(same.leak, before_leak);
    assert_eq!(same.unit, before_unit);
    assert_eq!(same.decay, before_decay);
}

#[test]
fn ensure_light_states_appends_stand_ins_and_remaps_leak_references() {
    // Mn-56 has a half-life but no decay modes in this fixture, so `build` books its whole
    // decay rate to leakage (mirrors the P11 fixture case above).
    let chain = network(vec![nuclide(25_056, 0, 2.0, &[])]);
    let old_leak = chain.leak;
    let k = chain.index[&(25_056, 0)];
    let (augmented, missing) = ensure_light_states(chain);
    assert_eq!(missing, gas::LIGHT_STATES.to_vec());
    assert_eq!(augmented.n, old_leak + 5 + 2);
    assert_eq!(augmented.leak, old_leak + 5);
    assert_eq!(augmented.unit, old_leak + 6);
    for za in gas::LIGHT_STATES {
        let idx = augmented.index[&za];
        assert_eq!(augmented.keys[idx], za);
        assert_eq!(augmented.lambda[idx], 0.0);
    }
    let l = std::f64::consts::LN_2 / 2.0;
    assert!(augmented.decay.contains(&(augmented.leak, k, l)));
    assert!(!augmented
        .decay
        .iter()
        .any(|&(r, c, _)| r == old_leak && c == k));
}

#[test]
fn add_gas_decay_edges_tallies_one_digit_per_alpha_or_proton() {
    let l = std::f64::consts::LN_2 / 10.0;
    let nuclides: HashMap<(i32, i32), Nuclide> = vec![
        // one alpha branch (RTYP 1.4, digit 4 once) and one proton branch (RTYP 7).
        nuclide(94_238, 0, 10.0, &[(1.4, 0.0, 0.5), (7.0, 0.0, 0.5)]),
        // RTYP 4.4: two alphas from a single decay mode.
        nuclide(96_242, 0, 10.0, &[(4.4, 0.0, 1.0)]),
        // shortfall branching (assigned 0.4 < 1): build() leaves it unscaled, and so does
        // add_gas_decay_edges — the He4 edge carries the raw br, not a rescaled one.
        nuclide(94_239, 0, 10.0, &[(4.0, 0.0, 0.4)]),
    ]
    .into_iter()
    .map(|n| ((n.za, n.liso), n))
    .collect();
    let chain = build(&nuclides);
    let (mut chain, missing) = ensure_light_states(chain);
    assert_eq!(missing.len(), 5);
    add_gas_decay_edges(&nuclides, &mut chain);
    let he4 = chain.index[&gas::HE4];
    let h1 = chain.index[&gas::H1];
    let p1 = chain.index[&(94_238, 0)];
    let p2 = chain.index[&(96_242, 0)];
    let p3 = chain.index[&(94_239, 0)];

    let sum_edges = |row: usize, col: usize| -> Vec<f64> {
        chain
            .decay
            .iter()
            .filter(|&&(r, c, _)| r == row && c == col)
            .map(|t| t.2)
            .collect()
    };
    assert_eq!(sum_edges(he4, p1), vec![l * 0.5]);
    assert_eq!(sum_edges(h1, p1), vec![l * 0.5]);
    let p2_alphas = sum_edges(he4, p2);
    assert_eq!(p2_alphas, vec![l, l]); // two pushes, one per matching RTYP digit
    assert_eq!(sum_edges(he4, p3), vec![l * 0.4]); // unscaled shortfall branching
    assert!(sum_edges(h1, p2).is_empty());
}

#[test]
fn add_gas_decay_edges_is_a_no_op_without_light_states() {
    let nuclides: HashMap<(i32, i32), Nuclide> = vec![nuclide(94_238, 0, 10.0, &[(1.4, 0.0, 1.0)])]
        .into_iter()
        .map(|n| ((n.za, n.liso), n))
        .collect();
    let mut chain = build(&nuclides); // no ensure_light_states call: He4/H1 absent
    let before = chain.decay.clone();
    add_gas_decay_edges(&nuclides, &mut chain);
    assert_eq!(chain.decay, before);
}

fn gas_test_fixture() -> (Library, [(i32, i32); 1], Chain) {
    let library = Library {
        rows: vec![
            // (n,p): H1, normal mapped product row.
            Row {
                target: 0,
                mt: 103,
                zap: 27_057,
                lfs: 0,
                lmf: 3,
            },
            // (n,t): H3, product unmapped -> leak, gas still applies.
            Row {
                target: 0,
                mt: 105,
                zap: 999_999,
                lfs: 0,
                lmf: -2,
            },
            // fission: always uncovered, no ejectiles.
            Row {
                target: 0,
                mt: 18,
                zap: 0,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![1.0; 3 * 4],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    };
    let targets = [(26_056, 0)];
    let chain = Chain {
        index: HashMap::from([
            ((26_056, 0), 0),
            ((27_057, 0), 1),
            (gas::H1, 2),
            (gas::H3, 3),
        ]),
        keys: vec![(26_056, 0), (27_057, 0), gas::H1, gas::H3],
        lambda: vec![0.0; 4],
        decay: Vec::new(),
        leak: 4,
        unit: 5,
        n: 6,
        ledger: ChainLedger::default(),
    };
    (library, targets, chain)
}

#[test]
fn gas_ejectiles_are_added_for_normal_and_unmapped_rows_and_fission_is_uncovered() {
    let (library, targets, chain) = gas_test_fixture();
    let flux = [0.0, 5.0, 7.0, 0.0];
    let yields = HashMap::new();
    let mut led = RateLedger::default();
    let trip = reaction_rates(
        &library, &targets, &flux, &chain, &yields, &mut led, None, None, true,
    );
    let edges = |row: usize, col: usize| -> Vec<f64> {
        trip.iter()
            .filter(|&&(r, c, _)| r == row && c == col)
            .map(|t| t.2)
            .collect()
    };
    let residual_rate = edges(1, 0)[0]; // the mt103 product (Co-57) row
    assert_eq!(edges(2, 0), vec![residual_rate]); // H1 gas: same row's rate, mult 1
    let leak_edges = edges(4, 0); // mt105 unmapped product + mt18 fission-no-yields
    assert_eq!(leak_edges.len(), 2);
    let h3_rate = edges(3, 0)[0];
    assert!(leak_edges.contains(&h3_rate)); // H3 gas from the lmf=-2 row
    assert_eq!(led.gas_uncovered.len(), 1);
    assert!(led.gas_uncovered.contains_key("18"));
}

#[test]
fn unselected_fission_parent_books_its_rate_to_leakage_under_its_own_key() {
    let (library, targets, chain) = gas_test_fixture();
    let flux = [0.0, 5.0, 7.0, 0.0];
    let yields = HashMap::new();
    let mut plain = RateLedger::default();
    let plain_trip = reaction_rates(
        &library, &targets, &flux, &chain, &yields, &mut plain, None, None, false,
    );
    let parent = plain
        .fission_no_yields
        .keys()
        .next()
        .expect("the fixture's parent fissions")
        .clone();
    let mut led = RateLedger::default();
    led.fission_unselected_parents.insert(targets[0]);
    let trip = reaction_rates(
        &library, &targets, &flux, &chain, &yields, &mut led, None, None, false,
    );
    // the matrix is the same; only the ledger key moves
    assert_eq!(trip, plain_trip);
    assert!(led.fission_no_yields.is_empty());
    assert_eq!(led.fission_unselected.len(), 1);
    assert_eq!(
        led.fission_unselected[&parent],
        plain.fission_no_yields[&parent]
    );
    assert_eq!(
        led.fission_unselected[&parent],
        led.fission_rate_per_atom[&0]
    );
}

#[test]
fn gas_off_adds_no_ejectiles_or_uncovered_ledger_entries() {
    let (library, targets, chain) = gas_test_fixture();
    let flux = [0.0, 5.0, 7.0, 0.0];
    let yields = HashMap::new();
    let mut led = RateLedger::default();
    let trip = reaction_rates(
        &library, &targets, &flux, &chain, &yields, &mut led, None, None, false,
    );
    assert!(trip.iter().all(|&(r, _, _)| r != 2 && r != 3));
    assert!(led.gas_uncovered.is_empty());
}

/// One CRAM-16 step of a chain's decay triplets alone (no reactions), for the analytic-integral
/// tests below: real matrix exponential math over a hand-built `Chain`, no files or Spec.
fn decay_step(chain: &Chain, y0: &[f64], dt: f64) -> Vec<f64> {
    use crate::cram::{step, Cram};
    use crate::cram_coeffs::{CRAM16_ALPHA, CRAM16_ALPHA0, CRAM16_THETA};
    use crate::sparse::Csc;
    use num_complex::Complex64 as C64;
    let c = Cram {
        alpha0: CRAM16_ALPHA0,
        theta: CRAM16_THETA.iter().map(|(r, i)| C64::new(*r, *i)).collect(),
        alpha: CRAM16_ALPHA.iter().map(|(r, i)| C64::new(*r, *i)).collect(),
    };
    let trip: Vec<(usize, usize, C64)> = chain
        .decay
        .iter()
        .map(|&(r, c, v)| (r, c, C64::new(v, 0.0)))
        .collect();
    let a = Csc::from_triplets(chain.n, &trip);
    step(&a, y0, dt, &c).expect("CRAM step succeeds").0
}

#[test]
fn gas_produced_from_a_constant_reservoir_matches_the_exact_linear_integral() {
    // T has no decay: its only edge is a hand-added constant-rate feed into He4, mirroring
    // the matrix a reaction triplet would produce for a target with no library loss row
    // (chain.rs's own gas_test_fixture has none). With T's diagonal exactly zero the 2x2
    // generator is nilpotent (A^2 = 0), so the true solution is the exact affine integral
    // He4(t) = He4_0 + R*T0*t, and CRAM (a rational approximation to exp matching its low-order
    // Taylor terms) reproduces it to machine precision, not just approximately.
    let nuclides: HashMap<(i32, i32), Nuclide> = vec![nuclide(26_056, 0, 0.0, &[])] // T: stable stand-in, no decay
        .into_iter()
        .map(|n| ((n.za, n.liso), n))
        .collect();
    let chain = build(&nuclides);
    let (mut chain, missing) = ensure_light_states(chain);
    assert_eq!(missing.len(), 5);
    let t = chain.index[&(26_056, 0)];
    let he4 = chain.index[&gas::HE4];
    let rate = 3.0e-7; // R, s^-1 per target atom; arbitrary, just not zero
    chain.decay.push((he4, t, rate));

    let t0 = 1.0e10; // T0, atoms/g
    let mut y0 = vec![0.0; chain.n];
    y0[t] = t0;
    let dt = 100.0;
    let y1 = decay_step(&chain, &y0, dt);

    let want_he4 = rate * t0 * dt;
    let rel = (y1[he4] - want_he4).abs() / want_he4;
    assert!(
        rel < 1e-9,
        "He4 {} vs analytic {want_he4}, rel {rel}",
        y1[he4]
    );
    // T itself must be untouched: A's (t,t) entry is exactly zero, so only CRAM's own
    // floating-point solve error (not any depletion) can move it.
    assert!((y1[t] - t0).abs() / t0 < 1e-9, "T {} vs {t0}", y1[t]);
}

#[test]
fn h3_ejectiles_decay_to_he3_at_the_tabulated_lambda() {
    // H3 already real (as P92 requires once gas is on) with tritium's actual half-life
    // (12.32 y) and its real beta-minus branch (RTYP 1: Z -> Z+1, A unchanged); He3 already
    // present as its stable daughter. `ensure_light_states` must leave both alone — they are
    // not among its 5 missing stand-ins — and ordinary decay integration must reproduce the
    // textbook exponential to high precision.
    let half_life_s = 12.32 * 365.25 * 86_400.0; // tabulated tritium half-life
    let nuclides: HashMap<(i32, i32), Nuclide> = vec![
        nuclide(1_003, 0, half_life_s, &[(1.0, 0.0, 1.0)]), // H3 -> He3, 100% beta-minus
        nuclide(2_003, 0, 0.0, &[]),                        // He3: stable
    ]
    .into_iter()
    .map(|n| ((n.za, n.liso), n))
    .collect();
    let chain = build(&nuclides);
    assert_eq!(chain.index[&gas::H3], chain.index[&(1_003, 0)]);
    let (chain, missing) = ensure_light_states(chain);
    assert_eq!(missing.len(), 3); // H1, H2, He4 stand in; H3 and He3 were already real
    assert!(!missing.contains(&gas::H3) && !missing.contains(&gas::HE3));
    let h3 = chain.index[&gas::H3];
    let he3 = chain.index[&gas::HE3];

    let lambda = std::f64::consts::LN_2 / half_life_s;
    let h3_0 = 1.0e12;
    let mut y0 = vec![0.0; chain.n];
    y0[h3] = h3_0;
    let dt = half_life_s * 0.37; // an arbitrary fraction of a half-life
    let y1 = decay_step(&chain, &y0, dt);

    let want_h3 = h3_0 * (-lambda * dt).exp();
    let want_he3 = h3_0 - want_h3;
    assert!((y1[h3] - want_h3).abs() / want_h3 < 1e-9);
    assert!((y1[he3] - want_he3).abs() / want_he3 < 1e-9);
}

#[test]
fn decay_alpha_case_feeds_he4_at_the_parents_lambda() {
    // A pure-alpha decaying nuclide (P92's gas-decay path, not the ordinary daughter-mapping
    // path H3->He3 exercises above): He4 comes from `add_gas_decay_edges`, at the parent's own
    // lambda, exactly matching the parent's own depletion curve.
    let half_life_s = 87.7 * 365.25 * 86_400.0; // Pu-238-like, arbitrary but realistic scale
    let nuclides: HashMap<(i32, i32), Nuclide> =
        vec![nuclide(94_238, 0, half_life_s, &[(4.0, 0.0, 1.0)])] // 100% alpha, daughter absent (leaks)
            .into_iter()
            .map(|n| ((n.za, n.liso), n))
            .collect();
    let chain = build(&nuclides);
    let (mut chain, missing) = ensure_light_states(chain);
    assert_eq!(missing.len(), 5);
    add_gas_decay_edges(&nuclides, &mut chain);
    let p = chain.index[&(94_238, 0)];
    let he4 = chain.index[&gas::HE4];

    let lambda = std::f64::consts::LN_2 / half_life_s;
    let p0 = 5.0e9;
    let mut y0 = vec![0.0; chain.n];
    y0[p] = p0;
    let dt = half_life_s * 1.5;
    let y1 = decay_step(&chain, &y0, dt);

    let want_p = p0 * (-lambda * dt).exp();
    let want_he4 = p0 - want_p;
    assert!((y1[p] - want_p).abs() / want_p < 1e-9);
    assert!((y1[he4] - want_he4).abs() / want_he4 < 1e-9);
}

#[test]
fn p140_pf_f1_beta_delayed_fission_is_not_spontaneous_fission() {
    let l = std::f64::consts::LN_2 / 10.0;
    // Bk-238-like: an EC/beta+ branch followed by fission (RTYP 2.6) beside the ordinary EC branch.
    // The fission happens in the daughter, so the parent has no spontaneous-fission branch.
    let parent = (97_238, 0);
    let nuclides = || {
        vec![
            nuclide(97_238, 0, 10.0, &[(2.6, 0.0, 5.0e-4), (2.0, 0.0, 0.9995)]),
            nuclide(96_238, 0, 0.0, &[]),
        ]
    };
    let yields: SpontaneousYields = HashMap::from([(
        parent,
        BTreeMap::from([((54_140, 0), 1.0), ((38_094, 0), 1.0)]),
    )]);
    for (label, chain) in [
        ("without yields", network(nuclides())),
        ("with yields", network_with_sf(nuclides(), &yields)),
    ] {
        assert!(
            chain.ledger.sf_decay.is_empty(),
            "{label}: RTYP 2.6 recorded as spontaneous fission: {:?}",
            chain.ledger.sf_decay
        );
        assert_eq!(chain.ledger.sf_branches, 0, "{label}");
        assert!(chain.ledger.sf_uncovered.is_empty(), "{label}");
        assert!(chain.ledger.sf_routed.is_empty(), "{label}");
        // P140 Amendment B: the branch is counted where the result ledger reports it.
        assert_eq!(chain.ledger.unknown_modes, 1, "{label}");
        // The delayed-fission branch is an unmodelled mode: it goes to leakage, and the EC branch
        // still feeds the daughter.
        let column = entries(&chain, parent);
        let leaked: f64 = column
            .iter()
            .filter(|entry| entry.0 == chain.leak)
            .map(|entry| entry.1)
            .sum();
        assert!(
            (leaked - l * 5.0e-4).abs() <= 1e-12 * l,
            "{label}: {leaked}"
        );
        let daughter = chain.index[&(96_238, 0)];
        let fed: f64 = column
            .iter()
            .filter(|entry| entry.0 == daughter)
            .map(|entry| entry.1)
            .sum();
        assert!((fed - l * 0.9995).abs() <= 1e-12 * l, "{label}: {fed}");
    }
    // A genuine spontaneous-fission branch (RTYP 6.0) is unchanged.
    let genuine = network(vec![nuclide(98_252, 0, 10.0, &[(6.0, 0.0, 1.0)])]);
    assert_eq!(genuine.ledger.sf_decay.len(), 1);
    assert_eq!(genuine.ledger.sf_branches, 1);
}

// ---- mutation-pinned behaviour ----

use actinv_data::fission::EffectiveYields;

fn assert_close(got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-12 * want.abs().max(1e-300),
        "{got} vs {want}"
    );
}

/// Values of the triplets at (row, col), in insertion order.
fn edge_values(triplets: &[(usize, usize, f64)], row: usize, col: usize) -> Vec<f64> {
    triplets
        .iter()
        .filter(|t| t.0 == row && t.1 == col)
        .map(|t| t.2)
        .collect()
}

#[test]
fn elementary_decay_steps_move_charge_and_mass_by_their_modes() {
    assert_eq!(step_of(1), Some((1, 0))); // beta-
    assert_eq!(step_of(2), Some((-1, 0))); // beta+ / EC
    assert_eq!(step_of(3), Some((0, 0))); // isomeric transition
    assert_eq!(step_of(4), Some((-2, -4))); // alpha
    assert_eq!(step_of(5), Some((0, -1))); // neutron emission
    assert_eq!(step_of(7), Some((-1, -1))); // proton emission
    assert_eq!(step_of(6), None);
    assert_eq!(step_of(0), None);
}

#[test]
fn decay_daughters_resolve_by_mode_with_isomer_fallback_and_missing_booked_to_leakage() {
    let l = std::f64::consts::LN_2 / 10.0;
    // Parent Sn-120 with five modes of distinct branching ratios (sum 1).
    let chain = network(vec![
        nuclide(
            50_120,
            0,
            10.0,
            &[
                (1.0, 1.0, 0.1),  // beta- to the Sb-120 isomer 1, present
                (4.0, 0.0, 0.2),  // alpha to Cd-116, present
                (2.0, 2.0, 0.3),  // beta+ to In-120 isomer 2, absent: falls back to ground
                (5.0, 0.0, 0.15), // neutron emission to Sn-119, absent altogether
                (7.0, 0.0, 0.25), // proton emission to In-119, present
            ],
        ),
        nuclide(51_120, 0, 0.0, &[]),
        nuclide(51_120, 1, 0.0, &[]),
        nuclide(48_116, 0, 0.0, &[]),
        nuclide(49_120, 0, 0.0, &[]),
        nuclide(49_119, 0, 0.0, &[]),
    ]);
    // Six states sorted by (ZA, LISO); leakage and unit follow them.
    assert_eq!(chain.keys.len(), 6);
    assert_eq!(chain.leak, 6);
    assert_eq!(chain.unit, 7);
    assert_eq!(chain.n, 8);
    let parent = chain.index[&(50_120, 0)];
    let to = |za: (i32, i32)| edge_values(&chain.decay, chain.index[&za], parent);
    assert_eq!(to((51_120, 1)).len(), 1);
    assert_close(to((51_120, 1))[0], l * 0.1);
    assert!(to((51_120, 0)).is_empty());
    assert_close(to((48_116, 0))[0], l * 0.2);
    assert_close(to((49_120, 0))[0], l * 0.3);
    assert_close(to((49_119, 0))[0], l * 0.25);
    assert_eq!(edge_values(&chain.decay, chain.leak, parent).len(), 1);
    assert_close(edge_values(&chain.decay, chain.leak, parent)[0], l * 0.15);
    assert_eq!(chain.ledger.daughters_missing.len(), 1);
    let (za, liso, rate) = chain.ledger.daughters_missing[0];
    assert_eq!((za, liso), (50_119, 0));
    assert_close(rate, l * 0.15);
}

#[test]
fn spontaneous_fission_products_carry_rate_times_their_own_yield() {
    let l = std::f64::consts::LN_2 / 10.0;
    // Yields other than 1 tell a product from its yield divided into the rate.
    let yields: SpontaneousYields = HashMap::from([(
        (98_252, 0),
        BTreeMap::from([((54_140, 0), 0.5), ((38_094, 0), 1.5)]),
    )]);
    let chain = network_with_sf(sf_parent_and_fragments(), &yields);
    let parent = chain.index[&(98_252, 0)];
    let xe = edge_values(&chain.decay, chain.index[&(54_140, 0)], parent);
    let sr = edge_values(&chain.decay, chain.index[&(38_094, 0)], parent);
    assert_eq!(xe.len(), 1);
    assert_eq!(sr.len(), 1);
    assert_close(xe[0], l * 0.25 * 0.5);
    assert_close(sr[0], l * 0.25 * 1.5);
}

#[test]
fn gas_decay_edges_split_by_branching_ratio_and_rescale_only_a_real_excess() {
    let l = std::f64::consts::LN_2 / 10.0;
    let nuclides: HashMap<(i32, i32), Nuclide> = vec![
        // Positive branching sums to 1.2: both edges are scaled by 1/1.2. The negative branch
        // is not counted in the sum and adds no alpha.
        nuclide(
            94_238,
            0,
            10.0,
            &[(4.0, 0.0, 0.6), (7.0, 0.0, 0.6), (4.0, 0.0, -0.5)],
        ),
        // A sum of 1.000001 is within the rounding tolerance: left exact, not rescaled.
        nuclide(96_242, 0, 10.0, &[(4.0, 0.0, 1.000001)]),
    ]
    .into_iter()
    .map(|n| ((n.za, n.liso), n))
    .collect();
    let (mut chain, _) = ensure_light_states(build(&nuclides));
    add_gas_decay_edges(&nuclides, &mut chain);
    let he4 = chain.index[&gas::HE4];
    let h1 = chain.index[&gas::H1];
    let excess = chain.index[&(94_238, 0)];
    let rounding = chain.index[&(96_242, 0)];

    let alphas = edge_values(&chain.decay, he4, excess);
    assert_eq!(alphas.len(), 1);
    assert_close(alphas[0], l * 0.5); // 0.6 / 1.2 = 0.5
    let protons = edge_values(&chain.decay, h1, excess);
    assert_eq!(protons.len(), 1);
    assert_close(protons[0], l * 0.5);
    assert_eq!(
        edge_values(&chain.decay, he4, rounding),
        vec![l * 1.000001 * 1.0]
    );
}

/// A one-group library; a flux of 2e24 gives a rate per barn-second of 2 (a barn is 1e-24 cm^2).
fn one_group_library(rows: Vec<(Row, f64)>) -> Library {
    Library {
        sig: rows.iter().map(|r| r.1).collect(),
        rows: rows.into_iter().map(|r| r.0).collect(),
        ngroups: 1,
        bounds: vec![1.0, 2.0],
    }
}

fn row(mt: i32, zap: i32, lfs: i32, lmf: i32) -> Row {
    Row {
        target: 0,
        mt,
        zap,
        lfs,
        lmf,
    }
}

fn chain_of(keys: Vec<(i32, i32)>) -> Chain {
    let n_nuc = keys.len();
    Chain {
        index: keys.iter().enumerate().map(|(i, k)| (*k, i)).collect(),
        lambda: vec![0.0; n_nuc],
        keys,
        decay: Vec::new(),
        leak: n_nuc,
        unit: n_nuc + 1,
        n: n_nuc + 2,
        ledger: ChainLedger::default(),
    }
}

const RPB: f64 = 1.0e-24 * 2.0e24;
const TARGET: [(i32, i32); 1] = [(26_056, 0)];

#[test]
fn gas_ejectile_edges_and_derivatives_scale_by_multiplicity_and_uncovered_rates_accumulate() {
    // Index: Fe-56 0, Co-57 1, He-4 2; leakage 3.
    let chain = chain_of(vec![(26_056, 0), (27_057, 0), gas::HE4]);
    // MT 23 emits three alphas; MT 18 (fission) has no ejectile entry.
    let library = one_group_library(vec![(row(23, 27_057, 0, 3), 5.0), (row(18, 0, 0, 3), 4.0)]);
    let mut led = RateLedger::default();
    let assembly = reaction_rates_with_derivatives(
        &library,
        &TARGET,
        &[2.0e24],
        &chain,
        &HashMap::new(),
        &mut led,
        None,
        None,
        true,
    );
    // rate = 5 b * RPB = 10 per atom per second.
    let residual = edge_values(&assembly.triplets, 1, 0);
    assert_eq!(residual.len(), 1);
    assert_close(residual[0], 5.0 * RPB);
    let alphas = edge_values(&assembly.triplets, 2, 0);
    assert_eq!(alphas.len(), 1);
    assert_close(alphas[0], 3.0 * 5.0 * RPB);
    // Derivatives: the residual row, then the alpha row at three times the rate per barn-second.
    let d = &assembly.derivatives;
    assert_eq!((d[0].library_row, d[0].row, d[0].column), (0, 1, 0));
    assert_close(d[0].per_barn_s, RPB);
    assert_eq!((d[1].library_row, d[1].row, d[1].column), (0, 2, 0));
    assert_close(d[1].per_barn_s, 3.0 * RPB);
    // Fission with no yields: leakage, and its rate booked as uncovered gas under MT 18.
    assert_eq!(led.gas_uncovered.len(), 1);
    assert_close(led.gas_uncovered["18"], 4.0 * RPB);
    assert_close(led.fission_rate_per_atom[&0], 4.0 * RPB);
}

fn fission_yields(
    products: &[((i32, i32), f64)],
    sum: f64,
) -> HashMap<(i32, i32), EffectiveYields> {
    HashMap::from([(
        (26_056, 0),
        EffectiveYields {
            requested_energy_ev: 0.0,
            lower_energy_ev: 0.0,
            upper_energy_ev: 0.0,
            upper_weight: 0.0,
            clamped: false,
            products: products.iter().copied().collect(),
            uncertainties: BTreeMap::new(),
            sum,
        },
    )])
}

#[test]
fn fission_yields_route_rate_times_yield_to_mapped_products_and_leakage() {
    // Index: Fe-56 0, Sr-94 1, Cs-140 2; leakage 3. Sn-130 is absent from the chain.
    let chain = chain_of(vec![(26_056, 0), (38_094, 0), (55_140, 0)]);
    let (sr, cs) = (1, 2);
    let library = one_group_library(vec![(row(18, 0, 0, 3), 3.0)]);
    let yields = fission_yields(
        &[
            ((36_090, 0), 0.0), // a zero yield is skipped outright
            ((38_094, 0), 1.5),
            ((50_130, 0), 0.2), // not in the chain: leaks
            ((55_140, 0), 0.3),
        ],
        2.0,
    );
    let mut led = RateLedger::default();
    let assembly = reaction_rates_with_derivatives(
        &library,
        &TARGET,
        &[2.0e24],
        &chain,
        &yields,
        &mut led,
        None,
        None,
        false,
    );
    let rate = 3.0 * RPB;
    let t = &assembly.triplets;
    assert_eq!(t.len(), 3);
    assert_close(edge_values(t, sr, 0)[0], 1.5 * rate);
    assert_close(edge_values(t, cs, 0)[0], 0.3 * rate);
    assert_close(edge_values(t, chain.leak, 0)[0], 0.2 * rate);
    // Per-barn derivatives: yield times the rate per barn-second, one per nonzero yield.
    let d = &assembly.derivatives;
    assert_eq!(d.len(), 3);
    let per_barn = |r: usize| d.iter().find(|x| x.row == r).unwrap().per_barn_s;
    assert_close(per_barn(sr), 1.5 * RPB);
    assert_close(per_barn(cs), 0.3 * RPB);
    assert_close(per_barn(chain.leak), 0.2 * RPB);
    // Yield derivatives equal the parent's fission rate.
    let y = &assembly.yield_derivatives;
    assert_eq!(y.len(), 3);
    assert!(y.iter().all(|x| x.parent == (26_056, 0) && x.column == 0));
    for x in y {
        assert_close(x.per_yield_s, rate);
    }
    // Ledger: mapped and leaked yield sums add up, the leaked product is named.
    let b = &led.fission_balance["26056_0"];
    assert_close(b.fission_rate_per_parent_s, rate);
    assert_eq!(b.raw_yield_sum, 2.0);
    assert_close(b.mapped_yield_sum, 1.8);
    assert_close(b.leakage_yield_sum, 0.2);
    assert_eq!(led.fission_product_leakage.len(), 1);
    let leaked = &led.fission_product_leakage[0];
    assert_eq!(leaked.parent, "26056_0");
    assert_eq!(leaked.product, "50130_0");
    assert_eq!(leaked.yield_value, 0.2);
    assert_close(leaked.production_rate_per_parent_s, 0.2 * rate);
    assert_close(led.fission_rate_per_atom[&0], rate);
}

#[test]
fn a_zero_rate_fission_row_under_flux_adds_derivatives_but_no_triplets_or_ledger_balance() {
    let chain = chain_of(vec![(26_056, 0), (38_094, 0), (55_140, 0)]);
    let library = one_group_library(vec![(row(18, 0, 0, 3), 0.0)]);
    let yields = fission_yields(&[((38_094, 0), 1.0), ((50_130, 0), 1.0)], 2.0);
    let mut led = RateLedger::default();
    let assembly = reaction_rates_with_derivatives(
        &library,
        &TARGET,
        &[2.0e24],
        &chain,
        &yields,
        &mut led,
        None,
        None,
        false,
    );
    // The cross section is zero but the flux is not, so the row's derivatives still exist.
    assert!(assembly.triplets.is_empty());
    assert_eq!(assembly.derivatives.len(), 2);
    assert!(assembly.yield_derivatives.is_empty());
    assert!(led.fission_balance.is_empty());
    assert!(led.fission_product_leakage.is_empty());
    assert!(led.fission_rate_per_atom.is_empty());
}

#[test]
fn rows_under_zero_flux_are_skipped_entirely() {
    let chain = chain_of(vec![(26_056, 0), (27_057, 0)]);
    let library = one_group_library(vec![(row(102, 27_057, 0, 3), 5.0), (row(1, -1, 0, 3), 5.0)]);
    let mut led = RateLedger::default();
    let assembly = reaction_rates_with_derivatives(
        &library,
        &TARGET,
        &[0.0],
        &chain,
        &HashMap::new(),
        &mut led,
        None,
        None,
        false,
    );
    assert!(assembly.triplets.is_empty());
    assert!(assembly.derivatives.is_empty());
    assert_eq!(led, RateLedger::default());
}

#[test]
fn product_routing_books_unmapped_isomer_and_missing_products_by_name() {
    // Index: Fe-56 0, Co-57 1, Ni-59 2; leakage 3.
    let chain = chain_of(vec![(26_056, 0), (27_057, 0), (28_059, 0)]);
    let library = one_group_library(vec![
        (row(102, 27_057, 1, 3), 5.0), // 0: isomer 1 absent, falls back to Co-57 ground (scaled)
        (row(102, 27_057, 2, 3), 0.0), // 1: same fallback at zero rate: no ledger entry
        (row(16, 99_999, 0, 3), 3.0),  // 2: product has no decay data: leaks
        (row(17, 88_888, 0, 3), 0.0),  // 3: the same at zero rate: no ledger entry
        (row(105, 123, 0, -2), 2.0),   // 4: unmapped product: leaks
        (row(102, 0, 0, 3), 1.0),      // 5: ZA 0 on a capture row is not fission
        (row(18, 28_059, 0, 3), 1.0),  // 6: MT 18 with a product is an ordinary product row
        (row(102, 27_057, 0, 2), 1.0), // 7: LMF 2 is a mapped product, not the unmapped marker
    ]);
    let scale = HashMap::from([(0, 0.25)]);
    let mut led = RateLedger::default();
    let trip = reaction_rates(
        &library,
        &TARGET,
        &[2.0e24],
        &chain,
        &HashMap::new(),
        &mut led,
        None,
        Some(&scale),
        false,
    );
    assert_eq!(trip.len(), 6);
    // Row 0: 5 b * RPB * 0.25 = 2.5 into the Co-57 ground state; row 7 adds 2.
    let co = edge_values(&trip, 1, 0);
    assert_eq!(co.len(), 2);
    assert_close(co[0], 5.0 * RPB * 0.25);
    assert_close(co[1], RPB);
    assert_eq!(led.isomer_fell_back_to_ground.len(), 1);
    assert_close(led.isomer_fell_back_to_ground["27057_m1"], 5.0 * RPB * 0.25);
    assert_close(edge_values(&trip, 2, 0)[0], RPB); // row 6
    assert_eq!(led.products_no_decay_data.len(), 2);
    assert_close(led.products_no_decay_data["99999_0"], 3.0 * RPB);
    assert_close(led.products_no_decay_data["0_0"], RPB);
    assert_eq!(led.products_unmapped.len(), 1);
    assert_close(led.products_unmapped["26056_0_MT105"], 2.0 * RPB);
    assert_eq!(edge_values(&trip, chain.leak, 0).len(), 3);
    assert!(led.fission_no_yields.is_empty());
    assert!(led.fission_rate_per_atom.is_empty());
}
