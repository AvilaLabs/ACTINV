//! Unit tests for projectile output and small helpers.
use super::{group_structure_mismatch, Heat, StepOut};
use std::collections::BTreeMap;

fn step(neutron: bool) -> StepOut {
    StepOut {
        step: 1,
        t_s: 2.0,
        flux: 3.0,
        flux_weighted_time_s: 6.0,
        fluence_n_cm2: neutron.then_some(12.0),
        fluence_particles_cm2: (!neutron).then_some(12.0),
        inventory: Vec::new(),
        activity_Bq_per_g: BTreeMap::new(),
        heat_W_per_g: Heat {
            total: 0.0,
            alpha: 0.0,
            beta: 0.0,
            gamma: 0.0,
        },
        leakage_atoms_per_g: 0.0,
        removed_atoms_per_g: None,
        negative_atoms_zeroed: 0.0,
        total_atoms_per_g: 0.0,
        n_states_populated: 0,
        numerical_floor_atoms_per_g: 0.0,
        n_states_below_floor: 0,
        atoms_below_floor: 0.0,
        heat_bound_from_below_floor_W_per_g: 0.0,
        photon_source: None,
        uncertainty: None,
        radiological: None,
        damage: None,
        gas: None,
        summary: None,
        fission: None,
        kerma: None,
        power: None,
    }
}

#[test]
fn neutron_and_charged_fluence_fields_are_disjoint() {
    let neutron = serde_json::to_value(step(true)).unwrap();
    assert_eq!(neutron["fluence_n_cm2"], 12.0);
    assert!(neutron.get("fluence_particles_cm2").is_none());

    let charged = serde_json::to_value(step(false)).unwrap();
    assert_eq!(charged["fluence_particles_cm2"], 12.0);
    assert!(charged.get("fluence_n_cm2").is_none());
}

#[test]
fn group_structure_comparison_distinguishes_absent_custom_and_mismatch() {
    assert!(!group_structure_mismatch(None, Some("fispact-709")));
    assert!(!group_structure_mismatch(Some("fispact-709"), None));
    assert!(!group_structure_mismatch(
        Some("fispact-709"),
        Some("fispact-709")
    ));
    assert!(!group_structure_mismatch(
        Some("custom"),
        Some("fispact-709")
    ));
    assert!(group_structure_mismatch(
        Some("fispact-709"),
        Some("fispact-162")
    ));
}

#[test]
fn fission_rate_groups_use_the_parent_row_flux_and_lethargy_midpoints() {
    // two targets, each with one fission row; sigma_f differs per group
    let lib = actinv_data::library::Library {
        rows: vec![
            actinv_data::library::Row {
                target: 0,
                mt: 18,
                zap: 0,
                lfs: 0,
                lmf: 3,
            },
            actinv_data::library::Row {
                target: 1,
                mt: 18,
                zap: 0,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 0.0, 4.0, 1.0, 1.0, 1.0],
        ngroups: 3,
        bounds: vec![1.0, 4.0, 16.0, 64.0],
    };
    let targets = [(92_235, 0), (92_238, 0)];
    let flux = [3.0, 5.0, 0.5];
    let u235 = super::fission_rate_groups(&lib, &targets, &flux, (92_235, 0)).unwrap();
    // group 1 has zero cross section and is skipped; midpoints sqrt(1*4) = 2 and sqrt(16*64) = 32
    assert_eq!(u235, vec![(2.0, 6.0), (32.0, 2.0)]);
    let u238 = super::fission_rate_groups(&lib, &targets, &flux, (92_238, 0)).unwrap();
    assert_eq!(u238.len(), 3);
    assert_eq!(u238[1], (8.0, 5.0));
    // a parent without a fission row, and a spectrum without fission, give nothing
    assert!(
        super::fission_rate_groups(&lib, &targets, &flux, (94_239, 0))
            .unwrap()
            .is_empty()
    );
    assert!(
        super::fission_rate_groups(&lib, &targets, &[0.0; 3], (92_235, 0))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zero_spectrum_is_not_collapsed() {
    assert!(super::collapsible_spectrum(&[0.0, 0.0]).is_none());
    assert!(super::collapsible_spectrum(&[]).is_none());
    assert!(super::collapsible_spectrum(&[0.0, f64::INFINITY]).is_none());
    assert_eq!(
        super::collapsible_spectrum(&[0.0, 2.5]),
        Some(&[0.0, 2.5][..])
    );
}

#[test]
fn isomer_name_detection() {
    assert!(super::is_isomer_name("W185m1"));
    assert!(super::is_isomer_name("Mn57m1"));
    assert!(super::is_isomer_name("Ta180m2"));
    assert!(!super::is_isomer_name("W185"));
    assert!(!super::is_isomer_name("Am241"));
    assert!(!super::is_isomer_name("Cm242"));
    assert!(!super::is_isomer_name("Pm147"));
    assert!(!super::is_isomer_name("Sm149"));
    assert!(!super::is_isomer_name("Tm170"));
    assert!(!super::is_isomer_name("W185m"));
    assert!(!super::is_isomer_name("m1"));
}
