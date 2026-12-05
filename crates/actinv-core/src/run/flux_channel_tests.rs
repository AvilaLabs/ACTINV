//! P93 G1: unit tests for the flux (transport-tally statistical error) channel.
use super::*;
use crate::chain::{self, Chain, ChainLedger, RateLedger};
use crate::cram;
use actinv_data::fission::EffectiveYields;
use actinv_data::library::{Library, Row};

fn dense_get(csc: &Csc, row: usize, col: usize) -> C64 {
    for k in csc.colptr[col]..csc.colptr[col + 1] {
        if csc.rowidx[k] == row {
            return csc.vals[k];
        }
    }
    C64::new(0.0, 0.0)
}

// -- Sum identity: the flux channel's per-group directions must sum to
// -- exactly the reaction part of the nominal matrix, for a dense
// -- (709-group) input and a coarse custom input.

/// A two-row library (one MT=1 loss row, one MT=102 production row),
/// generalized from chain.rs's own
/// `derivative_free_assembly_preserves_rates_and_ledger` fixture to an
/// arbitrary group count, with a deterministic pattern that includes
/// exact-zero cross sections (exercising the `sigma == 0.0 { continue }`
/// skip in `build_flux_parameters`).
fn synthetic_library(ngroups: usize) -> Library {
    let mut bounds = Vec::with_capacity(ngroups + 1);
    for g in 0..=ngroups {
        bounds.push(1.0e-5 * 10f64.powf(11.0 * g as f64 / ngroups as f64));
    }
    let mut sig = Vec::with_capacity(2 * ngroups);
    for row in 0..2usize {
        for g in 0..ngroups {
            let phase = (row * 7 + g * 3) as f64;
            let value = (phase.sin() * 4.0 + 5.0).max(0.0);
            sig.push(if g % 4 == 0 { 0.0 } else { value });
        }
    }
    Library {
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
        sig,
        ngroups,
        bounds,
    }
}

fn synthetic_chain() -> Chain {
    Chain {
        index: HashMap::from([((26_056, 0), 0), ((26_057, 0), 1)]),
        keys: vec![(26_056, 0), (26_057, 0)],
        lambda: vec![0.0, 0.0],
        decay: Vec::new(),
        leak: 2,
        unit: 3,
        n: 4,
        ledger: ChainLedger::default(),
    }
}

fn synthetic_flux(ngroups: usize) -> Vec<f64> {
    (0..ngroups)
        .map(|g| {
            if g % 5 == 0 {
                0.0
            } else {
                1.0 + (g as f64 * 1.7).cos().abs()
            }
        })
        .collect()
}

fn check_sum_matches_nominal(ngroups: usize) {
    let library = synthetic_library(ngroups);
    let chain = synthetic_chain();
    let flux = synthetic_flux(ngroups);
    let targets = [(26_056, 0)];
    let yields: HashMap<(i32, i32), EffectiveYields> = HashMap::new();
    let mut ledger = RateLedger::default();
    let assembly = chain::reaction_rates_with_derivatives(
        &library,
        &targets,
        &flux,
        &chain,
        &yields,
        &mut ledger,
        None,
        None,
        false,
    );

    let mut nominal: BTreeMap<(usize, usize), C64> = BTreeMap::new();
    for &(row, col, value) in &assembly.triplets {
        *nominal
            .entry((row, col))
            .or_insert_with(|| C64::new(0.0, 0.0)) += C64::new(value, 0.0);
    }

    let mut derivative_sub_base: BTreeMap<usize, Vec<(usize, usize, C64)>> = BTreeMap::new();
    for derivative in &assembly.derivatives {
        if derivative.per_barn_s != 0.0 {
            derivative_sub_base
                .entry(derivative.library_row)
                .or_default()
                .push((
                    derivative.row,
                    derivative.column,
                    C64::new(derivative.per_barn_s, 0.0),
                ));
        }
    }

    let relative_error = vec![0.1; ngroups];
    let input = FluxInputGroups::Identity {
        boundaries_ev: library.boundaries_ev(),
        flux_per_group: &flux,
        relative_error: &relative_error,
        descending: false,
    };
    let (parameters, directions) = build_flux_parameters(
        &derivative_sub_base,
        &library,
        &targets,
        None,
        chain.n,
        &flux,
        &input,
    )
    .unwrap();
    assert_eq!(parameters.len(), directions.len());
    assert!(!directions.is_empty());

    let mut summed: BTreeMap<(usize, usize), C64> = BTreeMap::new();
    for direction in &directions {
        for col in 0..direction.n {
            for k in direction.colptr[col]..direction.colptr[col + 1] {
                let row = direction.rowidx[k];
                *summed
                    .entry((row, col))
                    .or_insert_with(|| C64::new(0.0, 0.0)) += direction.vals[k];
            }
        }
    }

    let mut keys: BTreeSet<(usize, usize)> = nominal.keys().copied().collect();
    keys.extend(summed.keys().copied());
    assert!(!keys.is_empty());
    for key in keys {
        let expected = nominal.get(&key).copied().unwrap_or(C64::new(0.0, 0.0));
        let actual = summed.get(&key).copied().unwrap_or(C64::new(0.0, 0.0));
        let scale = expected.norm().max(1e-300);
        assert!(
            (actual - expected).norm() <= 1e-12 * scale,
            "{key:?}: expected {expected}, got {actual} ({ngroups} groups)"
        );
    }
}

#[test]
fn flux_direction_sum_reproduces_nominal_matrix_dense_709_group() {
    check_sum_matches_nominal(709);
}

#[test]
fn flux_direction_sum_reproduces_nominal_matrix_coarse_custom() {
    check_sum_matches_nominal(5);
}

// -- CRAM tangent correctness: the flux parameter's tangent must match a
// -- central difference of plain CRAM steps at perturbed flux, and (at
// -- low burnup, single group, single reaction) the propagated relative
// -- standard uncertainty of the product activity must equal the
// -- declared relative error `e`.

fn one_group_one_reaction_matrix(rate: f64, lambda_b: f64) -> Csc {
    // State 0 = target (held exactly constant: no entries in its own
    // row/column other than feeding state 1), state 1 = product.
    Csc::from_triplets(
        2,
        &[
            (1, 0, C64::new(rate, 0.0)),
            (1, 1, C64::new(-lambda_b, 0.0)),
        ],
    )
}

#[test]
fn flux_tangent_matches_central_difference_of_plain_cram_steps() {
    let rate = 3.0e-3;
    let lambda_b = 1.0e-2;
    let n0 = [1.0, 0.0];
    let dt = 1.0;
    let c = super::cram(16);

    let a = one_group_one_reaction_matrix(rate, lambda_b);
    // ln(phi)-parameterized direction: d(rate)/d ln(phi) = rate itself,
    // since a single group's rate is linear in its own flux.
    let direction = Csc::from_triplets(2, &[(1, 0, C64::new(rate, 0.0))]);

    let step =
        cram::step_with_tangents(&a, &n0, &[vec![0.0, 0.0]], &[direction], &[1.0], dt, &c).unwrap();
    let tangent_b = step.tangents[0][1];

    let h = 1.0e-6;
    let a_plus = one_group_one_reaction_matrix(rate * (1.0 + h), lambda_b);
    let a_minus = one_group_one_reaction_matrix(rate * (1.0 - h), lambda_b);
    let (state_plus, _) = cram::step(&a_plus, &n0, dt, &c).unwrap();
    let (state_minus, _) = cram::step(&a_minus, &n0, dt, &c).unwrap();
    // d/d ln(phi) ~= (f(phi(1+h)) - f(phi(1-h))) / (ln(1+h) - ln(1-h))
    let central_difference = (state_plus[1] - state_minus[1]) / ((1.0 + h).ln() - (1.0 - h).ln());

    let scale = tangent_b.abs().max(1e-12);
    assert!(
        (tangent_b - central_difference).abs() <= 1.0e-6 * scale,
        "tangent {tangent_b} vs central difference {central_difference}"
    );
}

#[test]
fn low_burnup_relative_uncertainty_of_product_activity_equals_declared_error() {
    let rate = 1.0e-4;
    let lambda_b = 1.0e-3;
    let n0 = [1.0, 0.0];
    let dt = 1.0; // low burnup: rate*dt and lambda_b*dt are both << 1
    let c = super::cram(16);
    let e = 0.037; // declared relative statistical error of the one group

    let a = one_group_one_reaction_matrix(rate, lambda_b);
    let direction = Csc::from_triplets(2, &[(1, 0, C64::new(rate, 0.0))]);
    let step =
        cram::step_with_tangents(&a, &n0, &[vec![0.0, 0.0]], &[direction], &[1.0], dt, &c).unwrap();
    let n_b = step.state[1];
    let tangent_b = step.tangents[0][1];

    // activity = lambda_b * N_b; sensitivity = lambda_b * tangent_b; the
    // lambda_b factor cancels in the ratio, so this is exactly N_b's own
    // relative sensitivity to ln(phi).
    assert!(n_b > 0.0);
    let relative_standard_uncertainty = (tangent_b * e).abs() / n_b;
    assert!(
        (relative_standard_uncertainty - e).abs() <= 1.0e-3 * e,
        "relative_standard_uncertainty {relative_standard_uncertainty} vs declared e {e}"
    );
}

// -- Validation: `resolve_flux_relative_error` names the spectrum or the
// -- mesh cell when the channel is requested but no errors are given,
// -- and a mesh cell's own errors take priority over the spec's.

fn plain_spectrum(relative_error: Option<Vec<f64>>) -> Spectrum {
    Spectrum {
        structure: "custom".into(),
        flux_per_group: vec![1.0, 2.0],
        total: None,
        boundaries_eV: None,
        descending: false,
        relative_error,
        rebin: None,
        wall_loading_MW_m2: None,
    }
}

#[test]
fn plain_spec_without_relative_error_names_the_spectrum() {
    let spectrum = plain_spectrum(None);
    let err = resolve_flux_relative_error(&spectrum, None).unwrap_err();
    assert!(err.contains("spectrum.relative_error"), "{err}");
}

#[test]
fn mesh_cell_without_relative_error_names_the_cell() {
    let spectrum = plain_spectrum(None);
    let boundaries = [1.0, 2.0, 3.0];
    let flux = [1.0, 2.0];
    let origin = MeshFluxOrigin {
        source_boundaries_eV: &boundaries,
        source_flux_per_group: &flux,
        source_relative_error: None,
    };
    let err = resolve_flux_relative_error(&spectrum, Some(&origin)).unwrap_err();
    assert!(err.contains("mesh cell"), "{err}");
}

#[test]
fn mesh_cell_relative_error_takes_priority_over_the_specs_own() {
    let spectrum = plain_spectrum(Some(vec![0.9, 0.9]));
    let boundaries = [1.0, 2.0, 3.0];
    let flux = [1.0, 2.0];
    let cell_error = [0.05, 0.06];
    let origin = MeshFluxOrigin {
        source_boundaries_eV: &boundaries,
        source_flux_per_group: &flux,
        source_relative_error: Some(&cell_error),
    };
    let resolved = resolve_flux_relative_error(&spectrum, Some(&origin)).unwrap();
    assert_eq!(resolved, vec![0.05, 0.06]);
}

#[test]
fn plain_spec_relative_error_is_used_when_no_mesh_origin() {
    let spectrum = plain_spectrum(Some(vec![0.1, 0.2]));
    let resolved = resolve_flux_relative_error(&spectrum, None).unwrap();
    assert_eq!(resolved, vec![0.1, 0.2]);
}

#[test]
fn plain_spec_relative_error_honours_descending_reorder() {
    let mut spectrum = plain_spectrum(Some(vec![0.1, 0.2]));
    spectrum.descending = true;
    let resolved = resolve_flux_relative_error(&spectrum, None).unwrap();
    assert_eq!(resolved, vec![0.2, 0.1]);
}

#[test]
fn dense_get_reads_absent_entries_as_zero() {
    let csc = Csc::from_triplets(2, &[(1, 0, C64::new(3.0, 0.0))]);
    assert_eq!(dense_get(&csc, 1, 0), C64::new(3.0, 0.0));
    assert_eq!(dense_get(&csc, 0, 0), C64::new(0.0, 0.0));
    assert_eq!(dense_get(&csc, 0, 1), C64::new(0.0, 0.0));
}

#[test]
fn descending_flag_maps_reported_group_index_to_the_declared_order() {
    // `flux_per_group`/`relative_error` reach `build_flux_parameters`
    // already reordered ascending (as `run_started_profiled` always
    // passes them): only the reported `FluxParameter.group` label
    // should undo the reversal, matching the array the spec declared.
    let ngroups = 4;
    let library = synthetic_library(ngroups);
    let chain = synthetic_chain();
    let flux = synthetic_flux(ngroups);
    let targets = [(26_056, 0)];
    let yields: HashMap<(i32, i32), EffectiveYields> = HashMap::new();
    let mut ledger = RateLedger::default();
    let assembly = chain::reaction_rates_with_derivatives(
        &library,
        &targets,
        &flux,
        &chain,
        &yields,
        &mut ledger,
        None,
        None,
        false,
    );
    let mut derivative_sub_base: BTreeMap<usize, Vec<(usize, usize, C64)>> = BTreeMap::new();
    for derivative in &assembly.derivatives {
        if derivative.per_barn_s != 0.0 {
            derivative_sub_base
                .entry(derivative.library_row)
                .or_default()
                .push((
                    derivative.row,
                    derivative.column,
                    C64::new(derivative.per_barn_s, 0.0),
                ));
        }
    }
    let relative_error = vec![0.1; ngroups];
    let ascending_input = FluxInputGroups::Identity {
        boundaries_ev: library.boundaries_ev(),
        flux_per_group: &flux,
        relative_error: &relative_error,
        descending: false,
    };
    let descending_input = FluxInputGroups::Identity {
        boundaries_ev: library.boundaries_ev(),
        flux_per_group: &flux,
        relative_error: &relative_error,
        descending: true,
    };
    let (ascending_parameters, _) = build_flux_parameters(
        &derivative_sub_base,
        &library,
        &targets,
        None,
        chain.n,
        &flux,
        &ascending_input,
    )
    .unwrap();
    let (descending_parameters, _) = build_flux_parameters(
        &derivative_sub_base,
        &library,
        &targets,
        None,
        chain.n,
        &flux,
        &descending_input,
    )
    .unwrap();
    assert_eq!(ascending_parameters.len(), descending_parameters.len());
    assert!(!ascending_parameters.is_empty());
    for (ascending, descending) in ascending_parameters.iter().zip(&descending_parameters) {
        // Same ascending group physically (same energy bounds, flux and
        // error): only the reported label differs.
        assert_eq!(ascending.lower_bound_eV, descending.lower_bound_eV);
        assert_eq!(ascending.upper_bound_eV, descending.upper_bound_eV);
        assert_eq!(ascending.flux_per_cm2_s, descending.flux_per_cm2_s);
        assert_eq!(descending.group, ngroups - 1 - ascending.group);
    }
}
