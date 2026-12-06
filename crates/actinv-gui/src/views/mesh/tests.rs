use super::{
    files::{
        cell_result, import_args, mesh_notes, mesh_spec, photon_nuclides, read_banded, read_flux,
        read_mesh, twin_spec,
    },
    state::{Component, Flux, FluxFormat, Limit, MeshState},
    widgets::{margin_words, plain, when_at},
    COVARIANCE,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn flux() -> Flux {
    Flux {
        path: "/data/flux.ndjson".into(),
        sha256: "a".repeat(64),
        cells: 2,
        groups: 3,
        units: "n cm^-2 s^-1".into(),
    }
}

fn run_spec() -> Value {
    json!({
        "spec": "actinv-spec-1", "title": "Fe plate", "projectile": "neutron",
        "library": {"path": "/lib/tendl.json"}, "decay": {"primary": "/lib/decay.json"},
        "material": {"mass_g": 1.0, "composition": {"FE": 100.0}},
        "spectrum": {"structure": "fispact-709", "flux_per_group": [1.0]},
        "schedule": [{"dt": "1 h", "flux": 1.0}, {"dt": "1 d", "flux": 0.0}],
        "options": {"mode": "auto"}, "pathways": {"top": 5}, "overrides": []
    })
}

#[test]
fn the_mesh_spec_takes_the_problem_and_puts_the_flux_in_place_of_the_spectrum() {
    let spec = mesh_spec(&run_spec(), &flux(), None, 4).unwrap();
    assert_eq!(spec["spec"], "actinv-mesh-spec-1");
    assert_eq!(spec["flux"]["path"], "/data/flux.ndjson");
    assert_eq!(spec["flux"]["sha256"], "a".repeat(64));
    assert!(spec["spectrum"].is_null() && spec["pathways"].is_null());
    assert!(spec["overrides"].is_null() && spec["uncertainty"].is_null());
    assert_eq!(spec["schedule"], run_spec()["schedule"]);
    assert_eq!(spec["threads"], 4);
    assert_eq!(spec["resume"], true);
    // the core accepts it as it stands
    actinv_core::mesh::MeshSpec::from_json(&spec.to_string()).unwrap();
}

#[test]
fn bands_cover_the_totals_and_the_photon_nuclides_and_keep_the_problems_own() {
    let nuclides = vec!["Mn56".to_owned(), "Co60".to_owned()];
    let spec = mesh_spec(&run_spec(), &flux(), Some(&nuclides), 1).unwrap();
    assert_eq!(spec["uncertainty"]["covariance"]["path"], COVARIANCE);
    assert_eq!(
        spec["uncertainty"]["responses"],
        json!([
            "activity.total",
            "heat.total",
            "activity:Mn56",
            "activity:Co60"
        ])
    );
    let mut own = run_spec();
    own["uncertainty"] = json!({"covariance": {"path": "/c.json", "sha256": "b"},
                                "responses": ["heat.total"]});
    let spec = mesh_spec(&own, &flux(), Some(&nuclides), 1).unwrap();
    assert_eq!(spec["uncertainty"]["covariance"]["path"], "/c.json");
    assert_eq!(
        spec["uncertainty"]["responses"],
        json!([
            "heat.total",
            "activity.total",
            "activity:Mn56",
            "activity:Co60"
        ])
    );
}

#[test]
fn notes_say_what_a_mesh_run_leaves_out_and_refuses_a_step_spectrum() {
    let (notes, refused) = mesh_notes(&run_spec());
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("pathways"));
    assert!(refused.is_none());
    let mut spec = run_spec();
    spec["options"]["outputs"] = json!(["activity"]);
    spec["schedule"][1]["spectrum"] = json!({"structure": "x"});
    let (notes, refused) = mesh_notes(&spec);
    assert!(notes.iter().any(|n| n.contains("photons")));
    assert!(refused.unwrap().contains("Step 2"));
    assert!(mesh_spec(&spec, &flux(), None, 1).is_err());
}

#[test]
fn photon_nuclides_rank_by_their_largest_share() {
    let source = |parts: &[(&str, f64)]| {
        json!({"total_photons_s_g": parts.iter().map(|p| p.1).sum::<f64>(),
               "by_nuclide": parts.iter().map(|(n, s)| json!({"nuclide": n,
                   "groups": [{"photons_s_g": s}]})).collect::<Vec<_>>()})
    };
    let result = json!({"steps": [
        {"photon_source": source(&[("Mn56", 90.), ("Co60", 10.), ("Fe59", 1e-6)])},
        {"photon_source": source(&[("Co60", 99.), ("Mn54", 1.)])},
        {}
    ]});
    assert_eq!(photon_nuclides(&result), ["Co60", "Mn56", "Mn54"]);
}

#[test]
fn import_args_name_the_tally_and_the_source_rate() {
    let mut state = MeshState {
        source: Some("/runs/statepoint.100.h5".into()),
        ..Default::default()
    };
    assert!(import_args(&state).unwrap_err().contains("source rate"));
    state.source_rate = 1e18;
    assert_eq!(
        import_args(&state).unwrap(),
        json!({"format": "openmc", "source": "/runs/statepoint.100.h5", "tally": 1,
               "source_rate": 1e18})
    );
    state.format = FluxFormat::Fispact;
    assert!(import_args(&state).unwrap_err().contains("group structure"));
    state.groups = Some("/runs/groups.json".into());
    assert_eq!(import_args(&state).unwrap()["groups"], "/runs/groups.json");
    state.format = FluxFormat::Actinv;
    assert!(import_args(&state).is_err());
}

fn write(name: &str, lines: &[Value]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("actinv-mesh-view-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&path, text.join("\n") + "\n").unwrap();
    path
}

fn cell(id: &str, activity: f64) -> Value {
    json!({"record": "cell", "id": id, "ordinal": 0, "bounds_cm": [[0, 1], [0, 1], [0, 1]],
           "volume_cm3": 1.0, "result": {"spec_title": "Fe", "steps": [
               {"step": 1, "t_s": 3600.0, "flux": 1.0,
                "inventory": [], "activity_Bq_per_g": {"Mn56": activity}, "heat_W_per_g": {"total": 1e-9},
                "photon_source": {"contact_gamma_air_dose_proxy_Gy_h": 2e-3},
                "uncertainty": {"responses": {"activity.total": {}, "activity:Mn56": {}}}},
               {"step": 2, "t_s": 90000.0, "flux": 0.0,
                "inventory": [], "activity_Bq_per_g": {"Mn56": activity / 1e3}, "heat_W_per_g": {"total": 0.0}}]}})
}

#[test]
fn a_mesh_result_is_read_with_its_cells_bands_and_whether_it_finished() {
    let header = json!({"record": "header", "schema": "actinv-mesh-result-1", "cell_count": 2});
    let path = write(
        "mesh.ndjson",
        &[
            header.clone(),
            cell("a", 10.),
            cell("b", 30.),
            json!({"record": "footer", "cell_count": 2}),
        ],
    );
    let mesh = read_mesh(&path, None).unwrap();
    assert_eq!(mesh.cells, 2);
    assert!(mesh.complete && mesh.photons && mesh.geometry);
    assert_eq!(mesh.banded, ["activity.total", "activity:Mn56"]);
    assert_eq!(mesh.rows[1].steps[0], (30., 1e-9, Some(2e-3)));
    assert_eq!(mesh.steps(), 2);
    assert_eq!(mesh.shutdown_s(), Some(3600.));
    assert_eq!(mesh.when(1), "1 d after shutdown");
    let opened = cell_result(&path, "b").unwrap();
    assert_eq!(opened.value["spec_title"], "Fe, cell b");
    assert!(cell_result(&path, "c").is_err());

    // a run stopped mid-write: no footer, a torn last line
    let path = write("stopped.ndjson", &[header, cell("a", 10.)]);
    std::fs::write(
        &path,
        std::fs::read_to_string(&path).unwrap() + "{\"record\":\"ce",
    )
    .unwrap();
    let mesh = read_mesh(&path, None).unwrap();
    assert_eq!(mesh.cells, 1);
    assert!(!mesh.complete);
}

#[test]
fn the_twin_spec_needs_banded_limits_and_lists_component_cells() {
    let header = json!({"record": "header", "schema": "actinv-mesh-result-1", "cell_count": 1});
    let path = write(
        "twin-mesh.ndjson",
        &[header, cell("a", 10.), json!({"record": "footer"})],
    );
    let mesh = read_mesh(&path, None).unwrap();
    let mut state = MeshState::default();
    assert!(twin_spec(&state, &mesh).is_err());
    state.limits.push(Limit {
        name: "".into(),
        response: "heat.total".into(),
        value: 2.,
        at_most: true,
    });
    assert!(twin_spec(&state, &mesh).unwrap_err().contains("no band"));
    state.limits[0].response = "activity.total".into();
    state.components.push(Component {
        name: "plate".into(),
        cells: "a, b".into(),
    });
    let spec = twin_spec(&state, &mesh).unwrap();
    assert_eq!(spec["spec"], "actinv-twin-1");
    assert_eq!(
        spec["limits"],
        json!([{"name": "limit-1", "response": "activity.total", "limit": 2.0, "sense": "le"}])
    );
    assert_eq!(spec["components"]["plate"], json!(["a", "b"]));
    assert!(spec["times_s"].is_null());
    state.twin_step = Some(1);
    assert_eq!(
        twin_spec(&state, &mesh).unwrap()["times_s"],
        json!([90000.0])
    );
    state.twin_step = Some(5);
    assert!(twin_spec(&state, &mesh).is_err());
    assert_eq!(when_at(Some(&mesh), 90000.), "1 d after shutdown");
    assert_eq!(when_at(None, 90000.), "t = 1.04 d");
}

#[test]
fn sizes_read_plainly_when_they_can() {
    assert_eq!(plain(1.), "1");
    assert_eq!(plain(12.5), "12.5");
    assert_eq!(plain(1e6), "1.00e6");
}

#[test]
fn margins_read_as_how_far_under_or_over_the_limit() {
    assert_eq!(margin_words(0.678), "68% under the limit");
    assert_eq!(margin_words(-0.529), "53% over the limit");
    assert_eq!(margin_words(-1124.2), "1125 times the limit");
}

#[test]
fn a_flux_file_is_pinned_by_its_hash() {
    let header = json!({"record": "header", "schema": "actinv-flux-1", "cell_count": 2,
                        "energy_boundaries_eV": [1.0, 2.0, 3.0], "flux_units": "n cm^-2 s^-1"});
    let path = write("flux.ndjson", &[header]);
    let flux = read_flux(&path).unwrap();
    assert_eq!((flux.cells, flux.groups), (2, 2));
    let expected: String = Sha256::digest(std::fs::read(&path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(flux.sha256, expected);
    let path = write("not-flux.ndjson", &[json!({"schema": "other"})]);
    assert!(read_flux(&path).is_err());
}

#[test]
fn the_banded_source_is_read_with_its_totals() {
    let path = write(
        "r2s.ndjson",
        &[
            json!({"record": "header", "step": 2}),
            json!({"record": "cell", "id": "a", "photons_s": 10.0,
                   "sigma_photons_s_independent": 1.0, "sigma_photons_s_conservative": 2.0,
                   "coverage": {"unbanded_photon_share": 0.25}}),
            json!({"record": "footer", "total_photons_s": 10.0}),
        ],
    );
    let banded = read_banded(&path).unwrap();
    assert_eq!(banded["cells"][0]["unbanded"], 0.25);
    assert_eq!(banded["footer"]["total_photons_s"], 10.0);
}
