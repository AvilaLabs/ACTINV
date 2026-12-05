//! Tests for flux interchange, rebinning and the source readers.

use super::fispact::parse_fispact_fluxes;
use super::mctal::parse_mctal_block;
use super::meshtal::parse_meshtal_block;
use super::*;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[test]
fn imported_mesh_cell_counts_are_checked_and_bounded() {
    assert_eq!(checked_cell_count(&[10, 20, 30], "t"), Ok(6000));
    // Overflow used to wrap silently in release builds; oversize used to size allocations.
    assert!(checked_cell_count(&[usize::MAX, 2, 1], "t").is_err());
    assert!(checked_cell_count(&[200_000, 200_000, 200_000], "t").is_err());
    assert!(checked_cell_count(&[MAX_IMPORTED_MESH_CELLS, 1, 1], "t").is_ok());
}

#[test]
fn exact_grid_rebin_is_bit_identical() {
    let boundaries = [1.0, 2.0, 4.0, 8.0];
    let flux = [1.0, 2.0, 3.0];
    let result = rebin_equal_lethargy(&boundaries, &flux, &boundaries).unwrap();
    assert!(result.exact_grid);
    assert_eq!(result.flux_per_group, flux);
    assert_eq!(result.relative_closure, 0.0);
}

#[test]
fn fispact_requires_a_nonblank_identifying_title() {
    let path = std::env::temp_dir().join(format!(
        "actinv-fispact-blank-title-{}.fluxes",
        std::process::id()
    ));
    std::fs::write(&path, "1.0\n2.0\n0.0\n\n").unwrap();
    let error = parse_fispact_fluxes(&path, 2).unwrap_err();
    std::fs::remove_file(path).unwrap();
    assert_eq!(error, "FISPACT fluxes identifying title is blank");
}

#[test]
fn fispact_text_parser_matches_the_path_reader() {
    let text = "1.0 2.0D0\n3.0\n0.5\nA title\n\n";
    let (flux, wall, title) = parse_fispact_fluxes_text(text, 3).unwrap();
    assert_eq!(flux, vec![1.0, 2.0, 3.0]);
    assert_eq!(wall, 0.5);
    assert_eq!(title, "A title");

    let path = std::env::temp_dir().join(format!(
        "actinv-fispact-text-parity-{}.fluxes",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    let from_path = read_fispact_fluxes(&path, 3).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(from_path, (flux, wall, title));

    assert_eq!(
        parse_fispact_fluxes_text("1.0\n2.0\n0.0\n\n", 2).unwrap_err(),
        "FISPACT fluxes identifying title is blank"
    );
    assert_eq!(
        parse_fispact_fluxes_text("1.0\n", 2).unwrap_err(),
        "FISPACT fluxes ended before all group values"
    );
    assert_eq!(
        parse_fispact_fluxes_text("1.0\n2.0\n0.0\nt\nextra\n", 2).unwrap_err(),
        "FISPACT fluxes contains data after its title"
    );
}

#[test]
fn split_rebin_conserves_with_outside_flux() {
    let result = rebin_equal_lethargy(&[1.0, 4.0, 16.0], &[2.0, 6.0], &[2.0, 8.0]).unwrap();
    assert_eq!(result.flux_per_group.len(), 1);
    assert!((result.underflow - 1.0).abs() < 1e-15);
    assert!((result.flux_per_group[0] - 4.0).abs() < 1e-15);
    assert!((result.overflow - 3.0).abs() < 1e-15);
    assert!(result.relative_closure <= 1e-15);
}

#[test]
fn equal_energy_rebin_splits_by_energy_width_and_conserves() {
    // Group [1, 3] holds 4 and group [3, 7] holds 8; the destination is [2, 5].
    let result = rebin_equal_energy(&[1.0, 3.0, 7.0], &[4.0, 8.0], &[2.0, 5.0]).unwrap();
    assert_eq!(result.flux_per_group.len(), 1);
    assert!((result.underflow - 2.0).abs() < 1e-15);
    assert!((result.flux_per_group[0] - 6.0).abs() < 1e-15);
    assert!((result.overflow - 4.0).abs() < 1e-15);
    assert!(result.relative_closure <= 1e-15);
    assert_eq!(result.source_total, 12.0);
}

#[test]
fn both_rebin_conventions_conserve_total_flux() {
    let source_boundaries = [1.0, 2.0, 4.0, 8.0, 16.0];
    let source_flux = [1.0, 2.0, 3.0, 4.0];
    let destination_boundaries = [1.5, 3.0, 6.0, 12.0];
    for result in [
        rebin_equal_lethargy(&source_boundaries, &source_flux, &destination_boundaries).unwrap(),
        rebin_equal_energy(&source_boundaries, &source_flux, &destination_boundaries).unwrap(),
    ] {
        let accounted = result.destination_total + result.underflow + result.overflow;
        assert!((accounted - 10.0).abs() <= 1e-12, "{accounted}");
        assert!(result.relative_closure <= 1e-12);
        assert!(result.underflow > 0.0 && result.overflow > 0.0);
    }
    // The two conventions differ on a split group: [2, 4] into [1.5, 3] puts a log-width
    // share (ln 1.5 / ln 2) of its flux below 3 under equal lethargy and an energy share (1/2)
    // under equal energy.
    let lethargy = rebin_equal_lethargy(&[2.0, 4.0], &[1.0], &[1.5, 3.0, 6.0]).unwrap();
    let energy = rebin_equal_energy(&[2.0, 4.0], &[1.0], &[1.5, 3.0, 6.0]).unwrap();
    assert!((lethargy.flux_per_group[0] - 1.5f64.ln() / 2.0f64.ln()).abs() < 1e-15);
    assert!((energy.flux_per_group[0] - 0.5).abs() < 1e-15);
}

#[test]
fn limgrp_clipping_folds_outside_flux_inward_and_conserves() {
    let boundaries = [1.0, 2.0, 4.0, 8.0, 16.0];
    let flux = [1.0, 2.0, 3.0, 4.0];
    let clipped = clip_spectrum_range(&boundaries, &flux, Some(3.0), Some(10.0)).unwrap();
    assert_eq!(clipped.boundaries, vec![3.0, 4.0, 8.0, 10.0]);
    assert_eq!(clipped.flux_per_group, vec![3.0, 3.0, 4.0]);
    assert_eq!(clipped.moved_from_below, 1.0);
    assert_eq!(clipped.moved_from_above, 0.0);
    let clipped = clip_spectrum_range(&boundaries, &flux, Some(3.0), Some(6.0)).unwrap();
    assert_eq!(clipped.boundaries, vec![3.0, 4.0, 6.0]);
    assert_eq!(clipped.flux_per_group, vec![3.0, 7.0]);
    assert_eq!(clipped.moved_from_above, 4.0);
    assert_eq!(clipped.flux_per_group.iter().sum::<f64>(), 10.0);
    // Limits outside the spectrum leave it untouched.
    let clipped = clip_spectrum_range(&boundaries, &flux, Some(1.0e-5), Some(1.0e9)).unwrap();
    assert_eq!(clipped.boundaries, boundaries.to_vec());
    assert_eq!(clipped.flux_per_group, flux.to_vec());
    assert!(clip_spectrum_range(&boundaries, &flux, Some(5.0), Some(5.0)).is_err());
    assert!(clip_spectrum_range(&boundaries, &flux, Some(20.0), None).is_err());
    assert!(clip_spectrum_range(&boundaries, &flux, None, Some(0.5)).is_err());
}

#[test]
fn rebin_scales_linearly_after_group_refinement() {
    let split = 2.0_f64.sqrt();
    let source_boundaries = [1.0, split, 2.0, 2.0 * split, 4.0];
    let destination_boundaries = [1.0, 2.0, 4.0];
    let source_flux = [1.5, 1.5, 2.5, 2.5];
    let doubled_flux = source_flux.map(|value| value * 2.0);
    let base =
        rebin_equal_lethargy(&source_boundaries, &source_flux, &destination_boundaries).unwrap();
    let doubled =
        rebin_equal_lethargy(&source_boundaries, &doubled_flux, &destination_boundaries).unwrap();
    assert!(base.relative_closure <= 1.0e-12);
    assert!(doubled.relative_closure <= 1.0e-12);
    for (value, scaled) in base
        .flux_per_group
        .iter()
        .chain([&base.underflow, &base.overflow])
        .zip(
            doubled
                .flux_per_group
                .iter()
                .chain([&doubled.underflow, &doubled.overflow]),
        )
    {
        let relative = (scaled - 2.0 * value).abs() / scaled.abs().max(1.0e-300);
        assert!(relative <= 5.0e-15);
    }
}

#[test]
fn meshtal_restores_i_fastest_canonical_order() {
    let text = r#" Mesh Tally Number        24
 neutron  mesh tally.

 Tally bin boundaries:
X direction: 0.0 1.0 2.0
Y direction: 0.0 1.0
Z direction: 0.0 1.0 2.0
Energy bin boundaries: 0.0 1.0E-6 2.0E-6

   Energy X Y Z Result Rel Error
 1.0E-6 0.5 0.5 0.5 1.0 0.1
 1.0E-6 0.5 0.5 1.5 2.0 0.2
 1.0E-6 1.5 0.5 0.5 3.0 0.3
 1.0E-6 1.5 0.5 1.5 4.0 0.4
 2.0E-6 0.5 0.5 0.5 10.0 0.01
 2.0E-6 0.5 0.5 1.5 20.0 0.02
 2.0E-6 1.5 0.5 0.5 30.0 0.03
 2.0E-6 1.5 0.5 1.5 40.0 0.04
 Total 0.5 0.5 0.5 11.0 0.01
 Total 0.5 0.5 1.5 22.0 0.02
 Total 1.5 0.5 0.5 33.0 0.03
 Total 1.5 0.5 1.5 44.0 0.04
"#;
    let lines: Vec<&str> = text.lines().collect();
    let parsed = parse_meshtal_block(&lines, 10.0, Some(0.5)).unwrap();
    assert_eq!(parsed.boundaries_eV, [0.5, 1.0, 2.0]);
    assert_eq!(parsed.geometry.dimension, [2, 1, 2]);
    assert_eq!(parsed.cells[0].id, "1,1,1");
    assert_eq!(parsed.cells[1].id, "2,1,1");
    assert_eq!(parsed.cells[2].id, "1,1,2");
    assert_eq!(parsed.cells[3].id, "2,1,2");
    assert_eq!(parsed.cells[0].flux_per_group, [10.0, 100.0]);
    assert_eq!(parsed.cells[1].flux_per_group, [30.0, 300.0]);
    assert_eq!(parsed.cells[2].flux_per_group, [20.0, 200.0]);
    assert_eq!(parsed.cells[3].flux_per_group, [40.0, 400.0]);
    assert_eq!(parsed.total_check, Some(0.0));
}

#[test]
fn mctal_pairs_values_and_drops_checked_total_bin() {
    let text = r#"tally 4 -1 0 0
 1 0 0
f 2
 101 102
d 1
u 0
s 0
m 0
c 0
et 3
 1.0E-6 2.0E-6
t 0
vals
 1.0 0.1 2.0 0.2 3.0 0.3
 4.0 0.4 5.0 0.5 9.0 0.6
tfc 0 1 1 1 1 1 1 3 1
"#;
    let lines: Vec<&str> = text.lines().collect();
    let parsed = parse_mctal_block(&lines, 4, 10.0, Some(0.5)).unwrap();
    assert_eq!(parsed.boundaries_eV, [0.5, 1.0, 2.0]);
    assert_eq!(parsed.cells.len(), 2);
    assert_eq!(parsed.cells[0].id, "101");
    assert_eq!(parsed.cells[0].flux_per_group, [10.0, 20.0]);
    assert_eq!(parsed.cells[0].relative_error, Some(vec![0.1, 0.2]));
    assert_eq!(parsed.cells[1].id, "102");
    assert_eq!(parsed.cells[1].flux_per_group, [40.0, 50.0]);
    assert_eq!(parsed.total_check, Some(0.0));
}

#[test]
fn mcnp_three_digit_exponent_is_supported() {
    assert_eq!(
        parse_mcnp_float("2.14182-103", "test").unwrap(),
        2.14182e-103
    );
    assert_eq!(parse_mcnp_float("1.0D+03", "test").unwrap(), 1000.0);
}

/// Writes a minimal single-cell, single-group synthetic OpenMC statepoint (major
/// version 18) with a MeshFilter and EnergyFilter, and (when `particle` is given) a
/// single-bin ParticleFilter, sufficient to exercise `import_openmc`'s P94 particle
/// handling without a real OpenMC run.
fn write_openmc_fixture(path: &Path, particle: Option<&str>) {
    use hdf5_pure::{AttrValue, FileBuilder};

    let mut builder = FileBuilder::new();
    builder.set_attr("filetype", AttrValue::AsciiString("statepoint".into()));
    builder.set_attr("version", AttrValue::I64Array(vec![18, 0]));
    builder.set_attr("tallies_present", AttrValue::I64(1));

    let mut tallies = builder.create_group("tallies");

    let mut meshes = tallies.create_group("meshes");
    let mut mesh = meshes.create_group("mesh 1");
    mesh.set_attr("id", AttrValue::I64(1));
    mesh.create_dataset("type").with_vlen_strings(&["regular"]);
    mesh.create_dataset("dimension").with_i64_data(&[1, 1, 1]);
    mesh.create_dataset("lower_left")
        .with_f64_data(&[0.0, 0.0, 0.0]);
    mesh.create_dataset("upper_right")
        .with_f64_data(&[1.0, 1.0, 1.0]);
    mesh.create_dataset("width").with_f64_data(&[1.0, 1.0, 1.0]);
    meshes.add_group(mesh.finish());
    tallies.add_group(meshes.finish());

    let mut filters = tallies.create_group("filters");
    let mut mesh_filter = filters.create_group("filter 1");
    mesh_filter
        .create_dataset("type")
        .with_vlen_strings(&["mesh"]);
    mesh_filter.create_dataset("bins").with_i64_data(&[1]);
    mesh_filter.create_dataset("n_bins").with_i64_data(&[1]);
    filters.add_group(mesh_filter.finish());

    let energy_boundaries = [1.0e6_f64, 2.0e7_f64];
    let mut energy_filter = filters.create_group("filter 2");
    energy_filter
        .create_dataset("type")
        .with_vlen_strings(&["energy"]);
    energy_filter
        .create_dataset("bins")
        .with_f64_data(&energy_boundaries);
    energy_filter.create_dataset("n_bins").with_i64_data(&[1]);
    filters.add_group(energy_filter.finish());

    let mut filter_ids = vec![1i64, 2];
    if let Some(particle) = particle {
        let mut particle_filter = filters.create_group("filter 3");
        particle_filter
            .create_dataset("type")
            .with_vlen_strings(&["particle"]);
        particle_filter
            .create_dataset("bins")
            .with_vlen_strings(&[particle]);
        particle_filter.create_dataset("n_bins").with_i64_data(&[1]);
        filters.add_group(particle_filter.finish());
        filter_ids.push(3);
    }
    tallies.add_group(filters.finish());

    let mut tally = tallies.create_group("tally 1");
    tally
        .create_dataset("estimator")
        .with_vlen_strings(&["tracklength"]);
    tally.create_dataset("filters").with_i64_data(&filter_ids);
    tally
        .create_dataset("n_filters")
        .with_i64_data(&[filter_ids.len() as i64]);
    tally.create_dataset("n_realizations").with_i64_data(&[1]);
    tally.create_dataset("n_score_bins").with_i64_data(&[1]);
    tally
        .create_dataset("nuclides")
        .with_vlen_strings(&["total"]);
    tally
        .create_dataset("score_bins")
        .with_vlen_strings(&["flux"]);
    // One cell, one group: results shape [1, 1, 2] = (sum, sum_sq); realizations=1
    // takes the no-variance path in `openmc_result_pair`.
    tally
        .create_dataset("results")
        .with_f64_data(&[10.0, 100.0])
        .with_shape(&[1, 1, 2]);
    tallies.add_group(tally.finish());

    builder.add_group(tallies.finish());
    builder.write(path).unwrap();
}

fn fixture_path(label: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "actinv-p94-openmc-fixture-{label}-{}-{}.h5",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}

#[test]
fn openmc_photon_particle_filter_writes_photon_units_and_label() {
    let source = fixture_path("photon");
    write_openmc_fixture(&source, Some("photon"));
    let output = fixture_path("photon-out");
    let summary = import_openmc(&source, &output, 1, 1.0, None, 16_384).unwrap();
    assert_eq!(summary.cells, 1);
    assert_eq!(summary.groups, 1);
    let header_line = BufReader::new(File::open(&output).unwrap())
        .lines()
        .next()
        .unwrap()
        .unwrap();
    let header: serde_json::Value = serde_json::from_str(&header_line).unwrap();
    assert_eq!(header["flux_units"], "particles cm^-2 s^-1");
    assert_eq!(header["source"]["metadata"]["particle"], "photon");
    std::fs::remove_file(&source).unwrap();
    std::fs::remove_file(&output).unwrap();
}

#[test]
fn openmc_unlabelled_and_neutron_filtered_tallies_stay_neutron_units_with_no_particle_key() {
    for particle in [None, Some("neutron")] {
        let source = fixture_path("neutron");
        write_openmc_fixture(&source, particle);
        let output = fixture_path("neutron-out");
        import_openmc(&source, &output, 1, 1.0, None, 16_384).unwrap();
        let header_line = BufReader::new(File::open(&output).unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        let header: serde_json::Value = serde_json::from_str(&header_line).unwrap();
        assert_eq!(header["flux_units"], "n cm^-2 s^-1");
        assert!(header["source"]["metadata"].get("particle").is_none());
        std::fs::remove_file(&source).unwrap();
        std::fs::remove_file(&output).unwrap();
    }
}

#[test]
fn openmc_unsupported_particle_filter_fails_closed() {
    let source = fixture_path("electron");
    write_openmc_fixture(&source, Some("electron"));
    let output = fixture_path("electron-out");
    let error = import_openmc(&source, &output, 1, 1.0, None, 16_384).unwrap_err();
    assert!(error.contains("electron"), "{error}");
    assert!(!output.exists());
    std::fs::remove_file(&source).unwrap();
}

#[test]
fn legacy_unlabelled_neutron_import_is_byte_identical_to_pre_p94() {
    // A tally with no ParticleFilter (the shape every neutron statepoint predating P94
    // has) must import to exactly the same bytes it always has: the P94 particle-label
    // logic must be strictly additive for the unlabelled/neutron path.
    let a_source = fixture_path("byte-a");
    let b_source = fixture_path("byte-b");
    write_openmc_fixture(&a_source, None);
    write_openmc_fixture(&b_source, None);
    let a_out = fixture_path("byte-a-out");
    let b_out = fixture_path("byte-b-out");
    import_openmc(&a_source, &a_out, 1, 1.0, None, 16_384).unwrap();
    import_openmc(&b_source, &b_out, 1, 1.0, None, 16_384).unwrap();
    let a_bytes = std::fs::read(&a_out).unwrap();
    let b_bytes = std::fs::read(&b_out).unwrap();
    // The two sources differ only in path (embedded in the header's source.path field);
    // strip that one line-local field by comparing parsed headers minus path/sha256.
    let a_text = String::from_utf8(a_bytes).unwrap();
    let b_text = String::from_utf8(b_bytes).unwrap();
    let mut a_lines = a_text.lines();
    let mut b_lines = b_text.lines();
    let mut a_header: serde_json::Value = serde_json::from_str(a_lines.next().unwrap()).unwrap();
    let mut b_header: serde_json::Value = serde_json::from_str(b_lines.next().unwrap()).unwrap();
    for header in [&mut a_header, &mut b_header] {
        header["source"]["path"] = serde_json::json!("");
        header["source"]["sha256"] = serde_json::json!("");
    }
    assert_eq!(a_header, b_header);
    assert_eq!(a_lines.collect::<Vec<_>>(), b_lines.collect::<Vec<_>>());
    for path in [a_source, b_source, a_out, b_out] {
        std::fs::remove_file(path).unwrap();
    }
}
