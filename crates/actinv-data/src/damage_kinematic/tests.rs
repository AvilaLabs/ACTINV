//! Unit tests of the kinematic damage-energy builder.

use super::channel_models::{
    interpolate_records, per_photon_record_response, per_photon_table, recoil_spectrum_table,
    Capture, Continuum,
};
use super::channels::{evaluated_recoil_table, is_channel_mt, is_redundant, light_ejectile_in_lab};
use super::kinematics::{kalbach_a, km_pdf, two_body_cm_map, Recoil};
use super::numerics::{gauss_legendre, linear_response, Resp};
use super::options::{CapturePhotons, ContinuumRecoil, KinematicOptions};
use super::row::compute_row;
use super::tabulation::damage_upper_bound;
use super::wire_format::{
    DamageTable2, Table2Arc, Table2ArcParameter, Table2Displacement, Table2File, Table2Row,
    Table2Source,
};
use super::{
    build_damage_kinematic, displacement_energy_for, OTHERWISE_DISPLACEMENT_ENERGY_EV,
    TABLE_FORMAT_2, TABLE_UNITS_2,
};
use crate::activation::{parse_evaluations, Projectile};
use crate::displacement::{arc_displacements, Partition, ARC_DPA_CITATION, NEUTRON_REST_EV};
use crate::endf_distributions::{
    parse_damage_endf, Law1, Law1Energy, Mf6Body, Mf6Data, Mf6Particle,
};
use crate::groups::{GroupStructure, Tabulated};
use std::collections::{BTreeMap, BTreeSet};

use crate::endf_distributions::test_support::{num, packed, record};

#[test]
fn gauss_legendre_integrates_polynomials_exactly() {
    for n in [3usize, 8, 16, 40] {
        let (x, w) = gauss_legendre(n);
        let sum: f64 = w.iter().sum();
        assert!((sum - 2.0).abs() < 1e-13, "n={n}");
        // exact to degree 2n - 1: integral of x^4 over [-1, 1] is 0.4
        if 2 * n > 4 {
            let fourth: f64 = x.iter().zip(w).map(|(x, w)| w * x.powi(4)).sum();
            assert!((fourth - 0.4).abs() < 1e-13, "n={n}");
        }
    }
}

#[test]
fn elastic_recoil_kinematics() {
    let awr = 55.45;
    let e = 1.0e6;
    let (c0, c1) = two_body_cm_map(awr, 1.0, awr, 0.0, e).unwrap();
    // T = 2 A E / (A + 1)^2 (1 - mu)
    let expected = 2.0 * awr * e / (awr + 1.0).powi(2);
    assert!((c0 - expected).abs() < 1e-9 * expected);
    assert!((c1 - expected).abs() < 1e-9 * expected);
    assert!((c0 + c1 - 4.0 * awr * e / (awr + 1.0).powi(2)).abs() < 1e-6);
    assert!((c0 - c1).abs() < 1e-6);
}

#[test]
fn inelastic_kinematics_with_q() {
    let awr = 55.45;
    let q = -8.46778e5;
    let threshold = -q * (awr + 1.0) / awr;
    assert!(two_body_cm_map(awr, 1.0, awr, q, threshold * 0.999).is_none());
    // just above threshold the ejectile is at rest in the centre of mass: T = M_r E / (A + 1)^2
    let e = threshold * 1.000001;
    let (c0, c1) = two_body_cm_map(awr, 1.0, awr, q, e).unwrap();
    let drift = awr * e / (awr + 1.0).powi(2);
    assert!((c0 - drift).abs() < 1e-3 * drift);
    assert!(c1 < 0.01 * c0);
    // energy conservation on average over an isotropic distribution: the mean recoil energy c0 plus
    // the mean ejectile laboratory energy equals E + Q
    let e = 5.0e6;
    let (c0, _) = two_body_cm_map(awr, 1.0, awr, q, e).unwrap();
    let a1 = awr + 1.0;
    let e_c = awr * e / a1 + q;
    // <E_ej> = m (V^2 + s^2) / 2 with s^2 = 2 M_r E_c' / (m (A + 1)), m = 1
    let s2 = 2.0 * awr * e_c / a1;
    let v2 = 2.0 * e / (a1 * a1);
    let mean_ej = 0.5 * (v2 + s2);
    assert!((c0 + mean_ej - (e + q)).abs() < 1e-6 * (e + q));
}

#[test]
fn isotropic_elastic_with_a_constant_partition_matches_the_closed_form() {
    let awr = 55.45;
    let e = 2.0e6;
    let (c0, c1) = two_body_cm_map(awr, 1.0, awr, 0.0, e).unwrap();
    let identity = |t: f64| Resp {
        d: t,
        nrt: 0.0,
        arc: 0.0,
    };
    let pdf = |_: f64| 0.5;
    // no threshold: the mean recoil energy is c0
    let full = linear_response(&identity, 0.0, &[], c0, c1, &pdf, 8, &[]);
    assert!((full.d - c0).abs() < 1e-9 * c0);
    // threshold t0: integral over mu <= (c0 - t0)/c1 of (c0 - c1 mu)/2
    let t0 = 0.3 * (c0 + c1);
    let cut = (c0 - t0) / c1;
    let expected = 0.5 * (c0 * (cut + 1.0) - c1 * (cut * cut - 1.0) / 2.0);
    let cut_response = linear_response(&identity, t0, &[], c0, c1, &pdf, 8, &[]);
    assert!((cut_response.d - expected).abs() < 1e-9 * expected);
    // a kink inside the range does not change a smooth integrand
    let kinked = linear_response(&identity, t0, &[0.6 * (c0 + c1)], c0, c1, &pdf, 8, &[]);
    assert!((kinked.d - expected).abs() < 1e-9 * expected);
    // above the maximum recoil energy nothing is produced
    let none = linear_response(&identity, 1.1 * (c0 + c1), &[], c0, c1, &pdf, 8, &[]);
    assert_eq!(none, Resp::default());
}

#[test]
fn arc_uses_its_reference_energy_whatever_the_nrt_energy() {
    let (b, c) = (-0.56, 0.12);
    let awr = 182.4;
    let at = |ed: f64| Recoil::new(74.0, awr, 74.0, awr, ed, Some((70.0, b, c)));
    let (rc90, rc70) = (at(90.0), at(70.0));
    for t in [50.0, 69.9, 70.0, 85.0, 95.0, 400.0, 3.0e3, 5.0e4] {
        let (r90, r70) = (rc90.response(t), rc70.response(t));
        assert_eq!(r90.arc, r70.arc, "arc at T = {t}");
    }
    // a recoil between the two thresholds counts for arc only
    let between = rc90.response(80.0);
    assert!(between.arc > 0.0 && between.nrt == 0.0 && between.d == 0.0);
    assert!(rc90.response(5.0e4).nrt < rc70.response(5.0e4).nrt);
    assert_eq!(rc90.threshold(), 70.0);
    // integrated over a recoil spectrum: the same arc, different NRT
    let e = 2.0e6;
    let (c0, c1) = two_body_cm_map(awr, 1.0, awr, 0.0, e).unwrap();
    let (i90, i70) = (
        rc90.integrate(c0, c1, &|_| 0.5, 8, &[]),
        rc70.integrate(c0, c1, &|_| 0.5, 8, &[]),
    );
    assert!(i90.arc > 0.0);
    // the NRT breakpoints are panel edges of the shared quadrature, so the integrals agree to its accuracy
    assert!(
        (i90.arc - i70.arc).abs() < 1e-4 * i70.arc,
        "{i90:?} {i70:?}"
    );
    assert!(
        (i90.nrt - i70.nrt).abs() > 1e-3 * i70.nrt,
        "{i90:?} {i70:?}"
    );
    // Fe at its reference energy: arc is the plain arc count of the damage energy
    let fe = Recoil::new(26.0, 55.45, 26.0, 55.45, 40.0, Some((40.0, -0.568, 0.286)));
    for t in [40.0, 500.0, 2.0e4, 3.0e5] {
        let r = fe.response(t);
        assert_eq!(r.arc, arc_displacements(r.d, 40.0, -0.568, 0.286));
    }
    assert_eq!(fe.threshold(), 40.0);
}

#[test]
fn default_displacement_energies_are_the_standard_table() {
    let mut options = KinematicOptions {
        projectile: None,
        groups: GroupStructure::fispact_709().unwrap(),
        temperature_K: 0.0,
        cache: None,
        displacement_energy_eV: BTreeMap::new(),
        default_displacement_energy_eV: OTHERWISE_DISPLACEMENT_ENERGY_EV,
        capture_photons: CapturePhotons::Evaluated,
        continuum_recoil: ContinuumRecoil::Kinematic,
        grid_density: 1.0,
        continue_on_error: false,
    };
    assert_eq!(displacement_energy_for(&options, "Fe"), 40.0);
    assert_eq!(displacement_energy_for(&options, "W"), 90.0);
    assert_eq!(displacement_energy_for(&options, "Be"), 31.0);
    assert_eq!(displacement_energy_for(&options, "Xe"), 25.0);
    options.displacement_energy_eV.insert("W".into(), 70.0);
    assert_eq!(displacement_energy_for(&options, "W"), 70.0);
    assert_eq!(displacement_energy_for(&options, "Fe"), 40.0);
}

#[test]
fn kalbach_density_is_normalized_and_a_is_sensible() {
    for (a, r) in [(0.0, 0.0), (1e-9, 0.3), (0.5, 0.0), (2.0, 0.4), (6.0, 1.0)] {
        let n = 4000;
        let mut sum = 0.0;
        for i in 0..n {
            let mu = -1.0 + (f64::from(i) + 0.5) * 2.0 / f64::from(n);
            sum += km_pdf(a, r, mu) * 2.0 / f64::from(n);
        }
        assert!((sum - 1.0).abs() < 1e-5, "a={a} r={r}: {sum}");
    }
    // forward peaking grows with the outgoing energy
    let low = kalbach_a(26, 56, 1, 14.0e6, 1.0e6);
    let high = kalbach_a(26, 56, 1, 14.0e6, 8.0e6);
    assert!(low.is_finite() && high.is_finite());
    assert!(high > low && low > 0.0, "{low} {high}");
    // r = 0 symmetrical density about mu = 0 is even
    assert!((km_pdf(3.0, 0.0, 0.4) - km_pdf(3.0, 0.0, -0.4)).abs() < 1e-14);
}

#[test]
fn continuum_kernel_matches_a_brute_force_integral() {
    // one histogram bin of ejectile energies, Kalbach-Mann with given a and r
    let law1 = Law1 {
        lang: 2,
        lep: 1,
        energies: vec![Law1Energy {
            energy: 10.0e6,
            nd: 0,
            na: 2,
            eprime: vec![1.0e6, 3.0e6, 5.0e6],
            f0: vec![2.0e-7, 1.0e-7, 0.0],
            angular: vec![0.2, 1.5, 0.4, 2.5, 0.0, 0.0],
        }],
        laws: vec![],
    };
    let awr = 55.45;
    let ed = 40.0;
    let m_res = awr;
    let rc = Recoil::new(26.0, m_res, 26.0, awr, ed, None);
    let model = Continuum {
        awr,
        z_t: 26,
        a_t: 56,
        ej_zap: 1,
        m_ej: 1.0,
        m_res,
        law1: &law1,
        lab: true,
        rc,
        evaluated_recoil: None,
    };
    let e = 10.0e6;
    let got = model.kernel(e);
    // brute force: histogram bin 1 has f = 2e-7 over [1, 3] MeV, bin 2 has 1e-7 over [3, 5] MeV;
    // normalization = 2e-7 * 2e6 + 1e-7 * 2e6 = 0.6
    let mut sum = 0.0;
    let n_e = 400;
    let n_mu = 2000;
    for (lo, hi, f, r, a) in [
        (1.0e6, 3.0e6, 2.0e-7, 0.2, 1.5),
        (3.0e6, 5.0e6, 1.0e-7, 0.4, 2.5),
    ] {
        for i in 0..n_e {
            let ep = lo + (f64::from(i) + 0.5) * (hi - lo) / f64::from(n_e);
            let mut inner = 0.0;
            for k in 0..n_mu {
                let mu = -1.0 + (f64::from(k) + 0.5) * 2.0 / f64::from(n_mu);
                let t = (e + ep - 2.0 * (e * ep).sqrt() * mu) / m_res;
                inner += km_pdf(a, r, mu) * rc.partition.damage_energy(t) * 2.0 / f64::from(n_mu);
            }
            sum += f * inner * (hi - lo) / f64::from(n_e);
        }
    }
    let expected = sum / 0.6;
    assert!(
        (got.d - expected).abs() < 2e-3 * expected,
        "{} vs {expected}",
        got.d
    );
    assert!(got.nrt > 0.0);
}

#[test]
fn centre_of_mass_continuum_reduces_to_the_two_body_map_for_a_line() {
    // a CM-frame discrete ejectile energy (single bin) must give the same c0, c1 as the two-body map
    let awr = 55.45;
    let e = 5.0e6;
    let q = -8.46778e5;
    let e_c = awr * e / (awr + 1.0) + q;
    // ejectile CM energy: E'_cm = M_r E_c' / (A + 1)
    let ep_cm = awr * e_c / (awr + 1.0);
    let (c0, c1) = two_body_cm_map(awr, 1.0, awr, q, e).unwrap();
    let a1 = awr + 1.0;
    let c0_cont = e * awr / (a1 * a1) + ep_cm / awr;
    let c1_cont = 2.0 * (e * ep_cm).sqrt() / a1;
    assert!((c0 - c0_cont).abs() < 1e-9 * c0, "{c0} {c0_cont}");
    assert!((c1 - c1_cont).abs() < 1e-9 * c1, "{c1} {c1_cont}");
}

#[test]
fn upper_bound_dominates_the_actual_recoil() {
    let awr = 55.45;
    // (n,2n) with Q = -11.2 MeV at 14 MeV: the bound is above the two-neutron isotropic maximum
    let e = 14.0e6;
    let q = -11.2e6;
    let bound = damage_upper_bound(awr, q, Some(2.0), e);
    assert!(bound > 0.0 && bound <= e + q);
    // the residual of mass A - 1 cannot exceed the bound even in the most favourable emission
    let m_res = awr - 1.0;
    let a1 = awr + 1.0;
    let kinetic = awr * e / a1 + q;
    let tmax = ((m_res * e).sqrt() / a1 + (kinetic * 2.0 / a1).sqrt()).powi(2);
    assert!((bound - tmax.min(e + q)).abs() < 1e-6);
    // unknown emission: total kinetic energy
    assert_eq!(damage_upper_bound(awr, -1.0e6, None, 2.0e6), 1.0e6);
    // below threshold nothing
    assert_eq!(damage_upper_bound(awr, -11.2e6, Some(2.0), 1.0e6), 0.0);
}

#[test]
fn redundant_and_channel_mt_rules() {
    let present: BTreeSet<i32> = [2, 4, 16, 51, 91, 102, 103, 649, 18, 19]
        .into_iter()
        .collect();
    assert!(is_redundant(4, &present));
    assert!(!is_redundant(16, &present));
    assert!(is_redundant(103, &present));
    assert!(is_redundant(18, &present));
    assert!(is_redundant(1, &present));
    assert!(!is_redundant(102, &present));
    assert!(is_channel_mt(2) && is_channel_mt(849) && is_channel_mt(5));
    assert!(!is_channel_mt(301) && !is_channel_mt(444) && !is_channel_mt(1));
}

fn table2() -> DamageTable2 {
    let row = Table2Row {
        damage_energy_barn_eV: vec![1.0, 2.0],
        elastic: vec![0.5, 1.0],
        inelastic: vec![0.25, 0.5],
        disappearance: vec![0.25, 0.5],
        uncovered_xs_barn: vec![0.1, 0.2],
        uncovered_damage_upper_barn_eV: vec![3.0, 4.0],
        displacement_nrt_barn: vec![0.01, 0.02],
        displacement_arc_barn: Some(vec![0.005, 0.01]),
        channels: serde_json::json!({"covered": [{"mt": 2}]}),
    };
    DamageTable2 {
        format: TABLE_FORMAT_2.into(),
        source: Table2Source {
            citation: "c".into(),
            edition: "e".into(),
            url: "u".into(),
        },
        projectile: "neutron".into(),
        group_structure: "g".into(),
        boundaries_eV: vec![1.0e-5, 1.0, 1.0e6],
        units: TABLE_UNITS_2.into(),
        temperature_K: Some(0.0),
        method: "kinematic".into(),
        files: vec![Table2File {
            path: "n-Fe056.tendl".into(),
            sha256: "0".repeat(64),
        }],
        uncovered: vec![],
        failed: vec![],
        displacement: Table2Displacement {
            displacement_energy_eV: BTreeMap::from([("Fe".to_owned(), 40.0)]),
            arc_dpa: Table2Arc {
                citation: ARC_DPA_CITATION.into(),
                parameters: BTreeMap::from([(
                    "Fe".to_owned(),
                    Table2ArcParameter {
                        b: -0.568,
                        c: 0.286,
                        reference_displacement_energy_eV: 40.0,
                    },
                )]),
            },
        },
        model: serde_json::json!({}),
        targets: BTreeMap::from([("Fe56".to_owned(), row)]),
    }
}

#[test]
fn table2_round_trips_through_json() {
    let table = table2();
    let text = serde_json::to_string_pretty(&table).unwrap();
    let back: DamageTable2 = serde_json::from_str(&text).unwrap();
    assert_eq!(back, table);
    // an element without arc constants serializes without the arc array
    let mut no_arc = table2();
    no_arc
        .targets
        .get_mut("Fe56")
        .unwrap()
        .displacement_arc_barn = None;
    let text = serde_json::to_string(&no_arc).unwrap();
    assert!(!text.contains("displacement_arc_barn"));
    let back: DamageTable2 = serde_json::from_str(&text).unwrap();
    assert_eq!(back, no_arc);
}

// ---- end to end on a synthetic evaluation ------------------------------------------------------

fn send(mat: i32, mf: i32) -> String {
    record(["", "", "", "", "", ""], mat, mf, 0, 99_999)
}

/// A TAB1 section `[mat, mf, mt]` with linear interpolation through `(x, y)` points.
fn tab1_lines(mf: i32, mt: i32, q: [f64; 2], points: &[(f64, f64)]) -> Vec<String> {
    let mat = 2631;
    let mut lines = vec![record(
        ["26056", "55.45", "0", "0", "0", "0"],
        mat,
        mf,
        mt,
        1,
    )];
    let mut seq = 2;
    lines.push(record(
        [
            &num(q[0]),
            &num(q[1]),
            "0",
            "0",
            "1",
            &points.len().to_string(),
        ],
        mat,
        mf,
        mt,
        seq,
    ));
    seq += 1;
    lines.push(record(
        [&points.len().to_string(), "2", "", "", "", ""],
        mat,
        mf,
        mt,
        seq,
    ));
    seq += 1;
    let values: Vec<String> = points
        .iter()
        .flat_map(|(x, y)| [num(*x), num(*y)])
        .collect();
    lines.extend(packed(&values, mat, mf, mt, &mut seq));
    lines.push(send(mat, mf));
    lines
}

fn synthetic_tape() -> String {
    let mat = 2631;
    let mut lines = vec![
        record(["26056", "55.45", "0", "0", "0", "0"], mat, 1, 451, 1),
        record(["0", "0", "0", "0", "0", "0"], mat, 1, 451, 2),
        record(["1", "2e8", "1", "0", "10", "2025"], mat, 1, 451, 3),
        record(["0", "0", "0", "0", "0", "0"], mat, 1, 451, 4),
        send(mat, 1),
    ];
    lines.extend(tab1_lines(3, 2, [0.0, 0.0], &[(1.0e-5, 3.0), (2.0e7, 3.0)]));
    lines.extend(tab1_lines(
        3,
        4,
        [0.0, -1.0e6],
        &[(1.1e6, 1.0), (2.0e7, 1.0)],
    ));
    lines.extend(tab1_lines(
        3,
        16,
        [-11.0e6, -11.0e6],
        &[(1.2e7, 0.1), (2.0e7, 0.2)],
    ));
    // MF=4 MT=2: isotropic (LI=1) in the centre of mass
    lines.push(record(["26056", "55.45", "0", "0", "0", "0"], mat, 4, 2, 1));
    lines.push(record(["0", "55.45", "1", "2", "0", "0"], mat, 4, 2, 2));
    lines.push(send(mat, 4));
    lines.join("\n")
}

#[test]
fn synthetic_evaluation_matches_an_independent_integral_and_bounds_uncovered() {
    let text = synthetic_tape();
    let evaluations = parse_evaluations(&text, Some(Projectile::Neutron)).unwrap();
    let distributions = parse_damage_endf(&text).unwrap();
    let evaluation = &evaluations[0];
    let endf = &distributions[&evaluation.metadata.mat];
    let groups = GroupStructure {
        name: "test".into(),
        boundaries_ev: vec![1.0e-5, 1.0e3, 1.0e5, 1.0e6, 1.0e7, 2.0e7],
    };
    let options = KinematicOptions {
        projectile: Some(Projectile::Neutron),
        groups,
        temperature_K: 0.0,
        cache: None,
        displacement_energy_eV: BTreeMap::new(),
        default_displacement_energy_eV: 40.0,
        capture_photons: CapturePhotons::Evaluated,
        continuum_recoil: ContinuumRecoil::Kinematic,
        grid_density: 1.0,
        continue_on_error: false,
    };
    let row = compute_row(
        evaluation,
        endf,
        &options,
        40.0,
        Some((40.0, -0.568, 0.286)),
    )
    .unwrap()
    .unwrap();
    assert_eq!(row.damage_energy_barn_eV.len(), 5);
    // independent value of the elastic damage in the group [1e6, 1e7]: sigma = 3 b, isotropic CM,
    // W(E) = 1/(2 c1) integral_{E_d}^{T_max} D(T) dT with the same Lindhard partition
    let awr = 55.45;
    let partition = Partition::new(26.0, awr, 26.0, awr, 40.0);
    let w = |e: f64| {
        let c = 2.0 * awr * e / (awr + 1.0).powi(2);
        let n = 4000;
        let (lo, hi) = (40.0, 2.0 * c);
        let mut sum = 0.0;
        for i in 0..n {
            let t = lo + (f64::from(i) + 0.5) * (hi - lo) / f64::from(n);
            sum += partition.damage_energy(t) * (hi - lo) / f64::from(n);
        }
        sum / (2.0 * c)
    };
    let (g0, g1) = (1.0e6, 1.0e7);
    let n = 400;
    let mut integral = 0.0;
    for i in 0..n {
        let l0 = (g0_f(g0, g1, i, n), g0_f(g0, g1, i + 1, n));
        let em = (l0.0 * l0.1).sqrt();
        integral += 3.0 * w(em) * (l0.1 / l0.0).ln();
    }
    let expected = integral / (g1 / g0).ln();
    let got = row.elastic[3];
    assert!(
        (got - expected).abs() < 5e-3 * expected,
        "elastic {got} vs {expected}"
    );
    // below the displacement threshold of the elastic channel (E_d (A+1)^2/(4A) ~ 570 eV) the first
    // group [1e-5, 1e3] is only partly active but nonnegative
    assert!(row.elastic[0] >= 0.0);
    // the elastic total equals damage energy when no other channel is covered
    assert_eq!(row.inelastic, vec![0.0; 5]);
    assert_eq!(row.disappearance, vec![0.0; 5]);
    assert_eq!(row.damage_energy_barn_eV, row.elastic);
    // displacements follow from the same integral: NRT count is positive in active groups and the
    // arc count is below it at high energy
    assert!(row.displacement_nrt_barn[3] > 0.0);
    let arc = row.displacement_arc_barn.as_ref().unwrap();
    assert!(arc[3] < row.displacement_nrt_barn[3] && arc[3] > 0.0);
    // uncovered: MT=16 (n,2n) is reported with its cross section, and MT=4 is skipped (no MT=51..91
    // present, so it is uncovered too: sigma = 1 b above 1.1 MeV)
    assert!(row.uncovered_xs_barn[3] > 0.9);
    assert!(row.uncovered_damage_upper_barn_eV[3] > 0.0);
    // the bound never lies below zero and the covered damage plus the bound is finite
    let notes = row.channels["uncovered"].as_array().unwrap();
    let mts: Vec<i64> = notes.iter().map(|n| n["mt"].as_i64().unwrap()).collect();
    assert_eq!(mts, vec![4, 16]);
    assert_eq!(row.channels["covered"][0]["mt"], 2);
}

#[test]
fn continue_on_error_lists_failed_evaluations() {
    let directory =
        std::env::temp_dir().join(format!("actinv-continue-on-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let input = directory.join("evaluations");
    std::fs::create_dir_all(&input).unwrap();
    std::fs::write(input.join("n-Fe056.tendl"), synthetic_tape()).unwrap();
    std::fs::write(input.join("n-Bad000.tendl"), "not an ENDF tape\n").unwrap();
    let mut options = KinematicOptions {
        projectile: Some(Projectile::Neutron),
        groups: GroupStructure {
            name: "test".into(),
            boundaries_ev: vec![1.0e-5, 1.0e3, 1.0e5, 1.0e6, 1.0e7, 2.0e7],
        },
        temperature_K: 0.0,
        cache: None,
        displacement_energy_eV: BTreeMap::new(),
        default_displacement_energy_eV: 40.0,
        capture_photons: CapturePhotons::Evaluated,
        continuum_recoil: ContinuumRecoil::Kinematic,
        grid_density: 1.0,
        continue_on_error: false,
    };
    let output = directory.join("table.json");
    assert!(build_damage_kinematic(&input, &output, &options).is_err());
    options.continue_on_error = true;
    let summary = build_damage_kinematic(&input, &output, &options).unwrap();
    assert_eq!((summary.targets, summary.failed_evaluations), (1, 1));
    let table: DamageTable2 =
        serde_json::from_str(&std::fs::read_to_string(&output).unwrap()).unwrap();
    assert_eq!(table.failed.len(), 1);
    assert_eq!(table.failed[0].file, "n-Bad000.tendl");
    assert_eq!(table.failed[0].sha256.len(), 64);
    assert!(!table.failed[0].error.is_empty());
    assert_eq!(table.files.len(), 2);
    assert!(table.targets.contains_key("Fe56"));
    assert!(table.targets["Fe56"]
        .channels
        .get("zero_k_clipped")
        .is_none());
    std::fs::remove_dir_all(&directory).unwrap();
}

fn g0_f(g0: f64, g1: f64, i: usize, n: usize) -> f64 {
    g0 * (g1 / g0).powf(i as f64 / n as f64)
}

#[test]
fn capture_one_photon_recoil_and_threshold() {
    let awr = 55.45;
    let capture = Capture {
        awr,
        q: Some(7.646e6),
        photons: None,
        rc: Recoil::new(26.0, awr + 1.0, 26.0, awr, 40.0, None),
        njoy_one_photon: true,
        per_photon: None,
    };
    // thermal capture: recoil from one photon of the Q-value energy, E_gamma^2 / (2 M c^2)
    let e = 0.0253;
    let kernel = capture.kernel(e);
    let tg = 7.646e6_f64.powi(2) / (2.0 * (awr + 1.0) * NEUTRON_REST_EV);
    let expected = Partition::new(26.0, awr + 1.0, 26.0, awr, 40.0).damage_energy(tg);
    assert!(
        (kernel.d - expected).abs() < 1e-5 * expected,
        "{} {expected}",
        kernel.d
    );
    assert!(kernel.nrt > 0.0);
    // a lower Q puts the photon recoil below E_d: no damage at thermal energy
    let weak = Capture {
        q: Some(1.0e6),
        ..capture
    };
    assert_eq!(weak.kernel(e).d, 0.0);
}

fn photon_record(energy: f64, nd: usize, eprime: &[f64], f0: &[f64]) -> Law1Energy {
    Law1Energy {
        energy,
        nd,
        na: 0,
        eprime: eprime.to_vec(),
        f0: f0.to_vec(),
        angular: Vec::new(),
    }
}

fn photon_yield(value: f64) -> Tabulated {
    Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0e-5, 2.0e7],
        y: vec![value, value],
    }
}

#[test]
fn capture_photons_parse_names_the_per_photon_mode() {
    assert_eq!(
        CapturePhotons::parse("per-photon"),
        Ok(CapturePhotons::PerPhoton)
    );
    assert_eq!(CapturePhotons::PerPhoton.name(), "per-photon");
    assert!(CapturePhotons::parse("two-photon").is_err());
}

// NJOY HEATR tabsq6 on discrete lines: h = yield * sum_i p_i df(E_i^2 / (2 tm)) / sum_i p_i, tm = (A + 1) m_n c^2,
// no incident-neutron momentum.
#[test]
fn per_photon_discrete_lines_match_the_hand_sum() {
    let awr = 55.45;
    let a1 = awr + 1.0;
    let rc = Recoil::new(26.0, a1, 26.0, awr, 40.0, None);
    let rec = photon_record(1.0e-5, 2, &[3.0e6, 6.0e6], &[0.3, 0.2]);
    let law1 = Law1 {
        lang: 1,
        lep: 2,
        energies: vec![rec],
        laws: vec![2],
    };
    let table = per_photon_table(&law1, &photon_yield(2.0), &rc, a1).unwrap();
    let partition = Partition::new(26.0, a1, 26.0, awr, 40.0);
    let tm = NEUTRON_REST_EV * a1;
    let df = |x: f64| partition.damage_energy(x * x / (2.0 * tm));
    let expected = 2.0 * (0.3 * df(3.0e6) + 0.2 * df(6.0e6)) / 0.5;
    assert!(expected > 0.0);
    let capture = Capture {
        awr,
        q: None,
        photons: None,
        rc,
        njoy_one_photon: false,
        per_photon: Some(table),
    };
    // thermal and 1 MeV neutrons give the same recoil: no neutron momentum term
    for e in [0.0253, 1.0e6] {
        let got = capture.kernel(e).d;
        assert!(
            (got - expected).abs() < 1e-12 * expected,
            "{got} {expected}"
        );
    }
}

#[test]
fn per_photon_continuum_matches_fine_quadrature_across_the_threshold() {
    let awr = 55.45;
    let a1 = awr + 1.0;
    let rc = Recoil::new(26.0, a1, 26.0, awr, 40.0, None);
    // one line plus a linear continuum whose range straddles the E_d photon energy (about 2.06 MeV)
    let rec = photon_record(1.0e-5, 1, &[1.0e6, 1.0e6, 7.0e6], &[0.1, 0.05, 0.25]);
    let response = per_photon_record_response(&rec, 2, &rc, a1).unwrap();
    let partition = Partition::new(26.0, a1, 26.0, awr, 40.0);
    let tm = NEUTRON_REST_EV * a1;
    let n = 2_000_000;
    let (lo, hi) = (1.0e6, 7.0e6);
    let (mut sum, mut norm) = (0.0, 0.1);
    for i in 0..n {
        let x = lo + (f64::from(i) + 0.5) * (hi - lo) / f64::from(n);
        let f = 0.05 + (0.25 - 0.05) * (x - lo) / (hi - lo);
        sum += partition.damage_energy(x * x / (2.0 * tm)) * f * (hi - lo) / f64::from(n);
        norm += f * (hi - lo) / f64::from(n);
    }
    // the 1 MeV line recoils 4.7 eV, below E_d
    let expected = sum / norm;
    assert!(
        (response.d - expected).abs() < 1e-6 * expected,
        "{} {expected}",
        response.d
    );
    assert!(response.nrt > 0.0);
}

#[test]
fn per_photon_interpolates_linearly_between_records() {
    let awr = 55.45;
    let a1 = awr + 1.0;
    let rc = Recoil::new(26.0, a1, 26.0, awr, 40.0, None);
    let low = photon_record(1.0e-5, 1, &[5.0e6], &[1.0]);
    let high = photon_record(1.0e6, 1, &[6.0e6], &[1.0]);
    let law1 = Law1 {
        lang: 1,
        lep: 2,
        energies: vec![low, high],
        laws: vec![2, 2],
    };
    let table = per_photon_table(&law1, &photon_yield(1.5), &rc, a1).unwrap();
    let (a, b) = (table[0].1.d, table[1].1.d);
    assert!(a > 0.0 && b > a);
    let middle = interpolate_records(&table, 0.5e6).d;
    let expected = a + (0.5e6 - 1.0e-5) / (1.0e6 - 1.0e-5) * (b - a);
    assert!((middle - expected).abs() < 1e-12 * expected);
    assert_eq!(interpolate_records(&table, 5.0e7).d, b);
    // a record with no spectrum weight makes the whole table unusable (one-photon fallback)
    let empty = Law1 {
        lang: 1,
        lep: 2,
        energies: vec![photon_record(1.0e-5, 0, &[1.0e6, 2.0e6], &[0.0, 0.0])],
        laws: vec![2],
    };
    assert!(per_photon_table(&empty, &photon_yield(1.0), &rc, a1).is_none());
}

fn recoil_law1(energies: Vec<Law1Energy>) -> Law1 {
    let laws = vec![2; energies.len().saturating_sub(1)];
    Law1 {
        lang: 1,
        lep: 1,
        energies,
        laws,
    }
}

#[test]
fn continuum_recoil_names_parse() {
    assert_eq!(
        ContinuumRecoil::parse("evaluated"),
        Ok(ContinuumRecoil::Evaluated)
    );
    assert_eq!(
        ContinuumRecoil::parse("kinematic"),
        Ok(ContinuumRecoil::Kinematic)
    );
    assert_eq!(ContinuumRecoil::Evaluated.name(), "evaluated");
    assert!(ContinuumRecoil::parse("lab").is_err());
}

// HEATR getsix label 400: the record value is the density-weighted damage function of the recoil histogram.
#[test]
fn evaluated_recoil_histogram_matches_the_hand_sum_and_interpolates() {
    let awr = 55.45;
    let rc = Recoil::new(26.0, awr, 26.0, awr, 40.0, None);
    // histogram: 2e-6 per eV on [0, 1e5], 1e-6 on [1e5, 3e5]; norm = 0.2 + 0.2
    let low = photon_record(5.0e6, 0, &[0.0, 1.0e5, 3.0e5], &[2.0e-6, 1.0e-6, 0.0]);
    let high = photon_record(7.0e6, 0, &[0.0, 2.0e5, 4.0e5], &[1.0e-6, 1.0e-6, 0.0]);
    let law1 = recoil_law1(vec![low, high]);
    let table = recoil_spectrum_table(&law1, &photon_yield(1.0), &rc).unwrap();
    let partition = Partition::new(26.0, awr, 26.0, awr, 40.0);
    let hand = |bins: &[(f64, f64, f64)]| {
        let (mut sum, mut norm) = (0.0, 0.0);
        for &(lo, hi, f) in bins {
            let n = 200_000;
            for i in 0..n {
                let t = lo + (f64::from(i) + 0.5) * (hi - lo) / f64::from(n);
                sum += partition.damage_energy(t) * f * (hi - lo) / f64::from(n);
            }
            norm += f * (hi - lo);
        }
        sum / norm
    };
    // 8-point Gauss-Legendre over a 2e5 eV panel of the Robinson partition is good to about 1e-6.
    let first = hand(&[(0.0, 1.0e5, 2.0e-6), (1.0e5, 3.0e5, 1.0e-6)]);
    let second = hand(&[(0.0, 2.0e5, 1.0e-6), (2.0e5, 4.0e5, 1.0e-6)]);
    assert!(
        (table[0].1.d - first).abs() < 1e-5 * first,
        "{} {first}",
        table[0].1.d
    );
    assert!(
        (table[1].1.d - second).abs() < 1e-5 * second,
        "{} {second}",
        table[1].1.d
    );
    assert!(table[0].1.nrt > 0.0);
    let records = (table[0].1.d, table[1].1.d);
    let capture_free = Continuum {
        awr,
        z_t: 26,
        a_t: 56,
        ej_zap: 1,
        m_ej: 1.0,
        m_res: awr,
        law1: &law1,
        lab: false,
        rc,
        evaluated_recoil: Some(table),
    };
    // linear in E between records, independent of the neutron data
    let middle = capture_free.kernel(6.0e6).d;
    assert!((middle - 0.5 * (records.0 + records.1)).abs() < 1e-12 * middle);
}

#[test]
fn evaluated_recoil_needs_a_laboratory_heavy_law1_subsection() {
    let awr = 55.45;
    let rc = Recoil::new(26.0, awr, 26.0, awr, 40.0, None);
    let law1 = recoil_law1(vec![photon_record(
        5.0e6,
        0,
        &[0.0, 1.0e5, 3.0e5],
        &[2.0e-6, 1.0e-6, 0.0],
    )]);
    let particle = |zap: i32, body: Mf6Body| Mf6Particle {
        zap,
        awp: 55.0,
        law: 1,
        yield_table: photon_yield(1.0),
        body,
    };
    let data = |lct: i32, products: Vec<Mf6Particle>| Mf6Data { lct, products };
    let heavy = || particle(26056, Mf6Body::Law1(law1.clone()));
    assert!(evaluated_recoil_table(&data(3, vec![heavy()]), &rc).is_some());
    assert!(evaluated_recoil_table(&data(1, vec![heavy()]), &rc).is_some());
    // centre-of-mass recoil spectrum, no recoil subsection, a LAW=4 two-body recoil, a light particle only
    assert!(evaluated_recoil_table(&data(2, vec![heavy()]), &rc).is_none());
    assert!(evaluated_recoil_table(
        &data(3, vec![particle(1, Mf6Body::Law1(law1.clone()))]),
        &rc
    )
    .is_none());
    assert!(
        evaluated_recoil_table(&data(3, vec![particle(26056, Mf6Body::Other(4))]), &rc).is_none()
    );
}

// Pinned to NJOY2016.79 acecm.f90 `bachaa` (neutron incident, MeV), Fe-56 target, hand-evaluated:
//   (n,n'), E = 14, E' = 5: Ac = 57, Zc = 26, Nc = 31; the residual equals the target, so sb = sa = 9.95787.
//     ecm = 56 * 14 / 57 = 13.75439, ea = ecm + sa = 23.71226 (below both breakpoints 41 and 130, so x1 = x3 = eb)
//     eb = 5 * 57 / 56 + sb = 5.08929 + 9.95787 = 15.04716
//     a = 0.04 eb + 1.8e-6 eb^3 + 6.7e-7 * fb * eb^4, fb = 1/2 for an emitted neutron
//       = 0.601886 + 0.006132 + 0.017174 = 0.625192
//   (n,n'), E = 2, E' = 0.5: ea = 1.96491 + 9.95787 = 11.92278, eb = 0.50893 + 9.95787 = 10.46680,
//     a = 0.418672 + 0.002064 + 0.004020 = 0.424757
//   (n,p), E = 20, E' = 8 (zap 1001; Zb = 25, Ab = 56): sb = 8.42682 (no light-particle correction for protons),
//     ea = 29.60699, eb = 8 * 57 / 56 + 8.42682 = 16.56968, fb = 1,
//     a = 0.662787 + 0.008189 + 0.050507 = 0.721483
// sa = 15.68 - 28.07 (25/57 - 16/56) - 18.56 (57^(2/3) - 56^(2/3)) + 33.22 (25/57^(4/3) - 16/56^(4/3))
//      - 0.717 (676/57^(1/3) - 676/56^(1/3)) + 1.211 (676/57 - 676/56) = 9.95787.
#[test]
fn kalbach_a_pinned_to_njoy_bachaa() {
    for (z, a_t, zap, e, ep, expected) in [
        (26, 56, 1, 14.0e6, 5.0e6, 0.625192),
        (26, 56, 1, 2.0e6, 0.5e6, 0.424757),
        (26, 56, 1001, 20.0e6, 8.0e6, 0.721481),
    ] {
        let a = kalbach_a(z, a_t, zap, e, ep);
        assert!((a - expected).abs() < 1e-5, "{a} {expected}");
    }
}

#[test]
fn lct_3_reads_light_ejectiles_in_the_centre_of_mass() {
    assert!(light_ejectile_in_lab(1, 1));
    assert!(!light_ejectile_in_lab(2, 1));
    for zap in [1, 1001, 1002, 1003, 2003, 2004] {
        assert!(!light_ejectile_in_lab(3, zap), "{zap}");
    }
    assert!(light_ejectile_in_lab(3, 26055));
}
