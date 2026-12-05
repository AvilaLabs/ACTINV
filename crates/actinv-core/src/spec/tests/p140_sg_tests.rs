//! P140 regressions (SG-02, SG-13): they assert the intended behaviour.
use super::{Projectile, Spec, Spectrum};
use actinv_data::groups::{GroupStructure, NAMED_STRUCTURES};
use serde_json::{json, Value};

fn flat_spectrum(structure: &str, groups: usize) -> Spectrum {
    serde_json::from_value(json!({
        "structure": structure,
        "flux_per_group": vec![1.0; groups],
    }))
    .unwrap()
}

#[test]
fn p140_sg02_step_library_accepts_every_named_neutron_structure() {
    for (name, _) in NAMED_STRUCTURES {
        if name == "fispact-162" {
            continue;
        }
        let groups = GroupStructure::named(name).unwrap().unwrap().groups();
        flat_spectrum(name, groups)
            .check_structure_for(Projectile::Neutron, "schedule step spectrum")
            .unwrap_or_else(|error| panic!("{name} on a neutron step library: {error}"));
        // A refinement of the named grid, as for the base spectrum.
        flat_spectrum(&format!("{name}x2"), 2 * groups)
            .check_structure_for(Projectile::Neutron, "schedule step spectrum")
            .unwrap_or_else(|error| panic!("{name}x2 on a neutron step library: {error}"));
        // A neutron grid does not suit a charged-particle step library.
        assert!(
            flat_spectrum(name, groups)
                .check_structure_for(Projectile::Proton, "schedule step spectrum")
                .is_err(),
            "{name} must not suit a proton library"
        );
        // The flux count is still checked against the grid.
        assert!(flat_spectrum(name, groups + 1)
            .check_structure_for(Projectile::Neutron, "schedule step spectrum")
            .is_err());
    }
    // fispact-162 suits every non-neutron projectile and no neutron library.
    let spectrum = flat_spectrum("fispact-162", 162);
    assert!(spectrum
        .check_structure_for(Projectile::Alpha, "schedule step spectrum")
        .is_ok());
    assert!(spectrum
        .check_structure_for(Projectile::Neutron, "schedule step spectrum")
        .is_err());
    assert!(flat_spectrum("fispact-nonsense", 3)
        .check_structure_for(Projectile::Neutron, "schedule step spectrum")
        .is_err());
}

fn geometry_spec(material_density: Option<f64>, geometry_density: Option<f64>) -> Value {
    let mut material = json!({"basis": "wt_percent", "composition": {"FE": 100.0}});
    if let Some(density) = material_density {
        material["density_g_cm3"] = json!(density);
    }
    let mut geometry = json!({
        "shape": "foil",
        "length_cm": 0.01,
        "resonance_files": [{"path": "w184.endf", "sha256": "0".repeat(64)}],
    });
    if let Some(density) = geometry_density {
        geometry["density_g_cm3"] = json!(density);
    }
    json!({
        "spec": "actinv-spec-1",
        "library": {"path": "activation.npz"},
        "decay": {"primary": "decay.endf"},
        "material": material,
        "spectrum": {
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0],
            "flux_per_group": [1.0],
        },
        "schedule": [{"dt": "1 s", "flux": 1.0}],
        "self_shielding": {"geometry": geometry},
    })
}

#[test]
fn p140_sg13_geometry_density_defaults_to_the_material_density() {
    // Expected: accepted; the target density is the material's. Current code requires the key.
    let spec = Spec::from_json(&geometry_spec(Some(19.3), None).to_string())
        .expect("geometry.density_g_cm3 may be omitted when material.density_g_cm3 is given");
    assert!(spec.self_shielding.is_some());
    // With neither density the section is still refused, naming the density.
    let error = Spec::from_json(&geometry_spec(None, None).to_string()).unwrap_err();
    assert!(error.contains("density_g_cm3"), "{error}");
}

#[test]
fn p140_sg13_geometry_density_disagreeing_with_the_material_density_is_an_error() {
    // Agreement is fine.
    assert!(Spec::from_json(&geometry_spec(Some(19.3), Some(19.3)).to_string()).is_ok());
    // Expected: iron at 7.874 g/cm^3 cannot be a 19.3 g/cm^3 foil. Current code accepts it.
    let error = Spec::from_json(&geometry_spec(Some(7.874), Some(19.3)).to_string())
        .expect_err("two different densities for one material must be refused");
    assert!(error.contains("density"), "{error}");
}
