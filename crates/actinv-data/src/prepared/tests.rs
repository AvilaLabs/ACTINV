//! Tests for the prepared artifacts.

use super::*;
use crate::library::{flux_window, read_npz, write_npz, Library, ReactionLibrary, Row};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
#[test]
fn a_dead_writers_lock_is_reclaimed_instead_of_timing_out() {
    let directory = std::env::temp_dir().join(format!(
        "actinv-stale-lock-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let artifact = directory.join("artifact.bin");
    let lock = lock_path(&artifact).unwrap();
    // A pid far above any live process: the writer was killed before cleanup.
    std::fs::write(&lock, "pid=4294967000 schema=x\n").unwrap();
    let started = std::time::Instant::now();
    let guard = acquire_artifact_lock(&artifact).unwrap();
    assert!(guard.is_some());
    assert!(
        started.elapsed() < LOCK_WAIT / 2,
        "stale lock was waited on"
    );
    // Our own live pid is never treated as stale.
    drop(guard);
    std::fs::write(&lock, format!("pid={} schema=x\n", std::process::id())).unwrap();
    assert!(!lock_is_stale(&lock));
    std::fs::remove_dir_all(&directory).unwrap();
}

fn scratch(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "actinv-prepared-{name}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    path
}

fn sha256_file(path: &Path) -> String {
    let mut file = File::open(path).unwrap();
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 4096];
    loop {
        let count = file.read(&mut buffer).unwrap();
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    format!("{:x}", hash.finalize())
}

fn fixture() -> Library {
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
                target: 1,
                mt: 18,
                zap: 0,
                lfs: 0,
                lmf: 3,
            },
            Row {
                target: 2,
                mt: 103,
                zap: 25_056,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![
            0.0, 2.0, 0.0, 4.0, 0.0, -0.0, 1.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
        ngroups: 5,
        bounds: vec![1.0, 2.0, 4.0, 8.0, 16.0, 32.0],
    }
}

#[test]
fn in_memory_preparation_and_collapse_equal_the_cache_artifacts_bit_for_bit() {
    let scratch = scratch("in-memory");
    let source = scratch.join("source.npz");
    let mut dense = fixture();
    // A leading gap, interior zeros, a negative zero, a late span and an all-zero row.
    dense.rows.push(Row {
        target: 0,
        mt: 16,
        zap: 26_055,
        lfs: 0,
        lmf: 3,
    });
    dense.sig.extend_from_slice(&[0.0, 0.0, 1.0e-3, 0.0, 7.25]);
    dense.rows.push(Row {
        target: 2,
        mt: 107,
        zap: 23_053,
        lfs: 0,
        lmf: 3,
    });
    dense.sig.extend_from_slice(&[0.0; 5]);
    write_npz(&source, &dense).unwrap();
    let bytes = std::fs::read(&source).unwrap();
    let library_sha = sha256_file(&source);
    let index_sha = "22".repeat(32);
    let cache = scratch.join("cache");
    let from_cache =
        load_or_prepare_groupwise_in(&cache, source.to_str().unwrap(), &library_sha, &index_sha)
            .unwrap();
    let in_memory = prepare_groupwise_from_npz_bytes(&bytes).unwrap();
    assert_eq!(in_memory.rows(), from_cache.rows());
    assert_eq!(in_memory.spans(), from_cache.spans());
    let bits = |values: &[f64]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(in_memory.values()), bits(from_cache.values()));
    assert_eq!(
        bits(in_memory.boundaries_ev()),
        bits(from_cache.boundaries_ev())
    );
    assert_eq!(in_memory.group_count(), from_cache.group_count());
    assert_eq!(in_memory.source_row_count(), from_cache.source_row_count());

    let spectra: [&[f64]; 4] = [
        &[0.0, 2.0, 3.0, 0.0, 5.0],
        &[1.0, 1.0, 1.0, 1.0, 1.0],
        &[0.0, 0.0, 0.0, 0.0, 0.0],
        &[0.0, 0.0, 0.25, 0.0, 0.0],
    ];
    for phi in spectra {
        let from_cache = load_or_prepare_collapsed_in(
            &cache,
            source.to_str().unwrap(),
            &library_sha,
            &index_sha,
            phi,
        )
        .unwrap();
        let in_memory = collapse_prepared(&in_memory, phi).unwrap();
        assert_eq!(in_memory.rows(), from_cache.rows());
        assert_eq!(
            bits(in_memory.one_group_barns()),
            bits(from_cache.one_group_barns())
        );
        assert_eq!(bits(in_memory.flux()), bits(from_cache.flux()));
        assert_eq!(
            in_memory.fission_average_energy_ev,
            from_cache.fission_average_energy_ev
        );
        assert_eq!(
            in_memory.fission_average_present,
            from_cache.fission_average_present
        );
    }
    std::fs::remove_dir_all(&scratch).unwrap();
}

#[test]
fn batched_collapse_equals_single_cell_collapse_bit_for_bit() {
    let scratch = scratch("batched-collapse");
    let source = scratch.join("source.npz");
    let mut dense = fixture();
    // Rows with a leading gap, interior zeros, a negative zero and a late span.
    dense.rows.push(Row {
        target: 0,
        mt: 16,
        zap: 26_055,
        lfs: 0,
        lmf: 3,
    });
    dense.sig.extend_from_slice(&[0.0, 0.0, 1.0e-3, 0.0, 7.25]);
    write_npz(&source, &dense).unwrap();
    let library_sha = sha256_file(&source);
    let index_sha = "22".repeat(32);
    let prepared = load_or_prepare_groupwise_in(
        &scratch.join("cache"),
        source.to_str().unwrap(),
        &library_sha,
        &index_sha,
    )
    .unwrap();
    let spectra: [&[f64]; 6] = [
        &[0.0, 2.0, 3.0, 0.0, 5.0],
        &[1.0, 0.0, 0.0, 0.0, 0.0],
        &[0.0, 0.0, 0.0, 0.0, 0.0],
        &[0.1, 0.2, 0.3, 0.4, 0.5],
        &[0.0, 0.0, 0.0, 9.0, 1.0e-30],
        &[3.0e14, 0.0, 1.0e-9, 0.0, 0.0],
    ];
    // Every flux positive: all cells share each row's window.
    let uniform: [&[f64]; 3] = [
        &[0.1, 0.2, 0.3, 0.4, 0.5],
        &[1.0, 2.0, 3.0, 4.0, 5.0],
        &[5.0, 4.0, 3.0, 2.0, 1.0e-300],
    ];
    let rows = prepared.rows().len();
    for spectra in [&spectra[..], &uniform[..]] {
        let mut out = vec![f64::NAN; rows * spectra.len()];
        prepared.collapse_rows_batched(spectra, 0..rows, &mut out);
        let mut tail = vec![f64::NAN; (rows - 1) * spectra.len()];
        prepared.collapse_rows_batched(spectra, 1..rows, &mut tail);
        for (cell, phi) in spectra.iter().enumerate() {
            let (denominator, first, last) = flux_window(phi, prepared.group_count());
            for row in 0..rows {
                let single = prepared.collapse_row(row, phi, denominator, first, last);
                assert_eq!(out[row * spectra.len() + cell].to_bits(), single.to_bits());
                if row > 0 {
                    assert_eq!(
                        tail[(row - 1) * spectra.len() + cell].to_bits(),
                        single.to_bits()
                    );
                }
            }
        }
    }
}

#[test]
fn collapsed_artifact_equals_groupwise_collapse_bit_for_bit() {
    let scratch = scratch("artifact-vs-groupwise");
    let source = scratch.join("source.npz");
    let mut dense = fixture();
    dense.rows.push(Row {
        target: 0,
        mt: 16,
        zap: 26_055,
        lfs: 0,
        lmf: 3,
    });
    dense.sig.extend_from_slice(&[0.0, 0.0, 1.0e-3, -0.0, 7.25]);
    write_npz(&source, &dense).unwrap();
    let library_sha = sha256_file(&source);
    let index_sha = "33".repeat(32);
    let source_text = source.to_str().unwrap();
    let groupwise = load_or_prepare_groupwise_in(
        &scratch.join("cache"),
        source_text,
        &library_sha,
        &index_sha,
    )
    .unwrap();
    let spectra: [&[f64]; 5] = [
        &[0.0, 2.0, 3.0, 0.0, 5.0],
        &[0.1, 0.2, 0.3, 0.4, 0.5],
        &[0.0, 0.0, 4.0, 0.0, 0.0],
        &[3.0e14, 1.0e-9, 0.0, 2.5e13, 1.0],
        &[5.0, 4.0, 3.0, 2.0, 1.0e-300],
    ];
    for phi in spectra {
        let collapsed = load_or_prepare_collapsed_in(
            &scratch.join("cache"),
            source_text,
            &library_sha,
            &index_sha,
            phi,
        )
        .unwrap();
        let (denominator, first, last) = flux_window(phi, groupwise.group_count());
        for row in 0..groupwise.rows().len() {
            let expected = groupwise.collapse_row(row, phi, denominator, first, last);
            assert_eq!(
                collapsed.one_group_barns()[row].to_bits(),
                expected.to_bits()
            );
            let row_meta = groupwise.rows()[row];
            if !(row_meta.mt == 18 && row_meta.zap == 0) {
                continue;
            }
            assert_eq!(
                collapsed
                    .fission_average_energy_ev(row, phi)
                    .unwrap()
                    .map(f64::to_bits),
                groupwise
                    .fission_average_energy_ev(row, phi)
                    .unwrap()
                    .map(f64::to_bits)
            );
        }
    }
}

#[test]
fn deterministic_exact_round_trip_and_indexed_selection() {
    let scratch = scratch("round-trip");
    let source = scratch.join("source.npz");
    write_npz(&source, &fixture()).unwrap();
    let library_sha = sha256_file(&source);
    let index_sha = "11".repeat(32);
    let phi = [0.0, 2.0, 3.0, 0.0, 5.0];
    let first_root = scratch.join("cache-a");
    let second_root = scratch.join("cache-b");
    let source_text = source.to_str().unwrap();

    let first =
        load_or_prepare_collapsed_in(&first_root, source_text, &library_sha, &index_sha, &phi)
            .unwrap();
    let second =
        load_or_prepare_collapsed_in(&second_root, source_text, &library_sha, &index_sha, &phi)
            .unwrap();
    let dense = read_npz(source_text).unwrap();
    assert_eq!(first.rows(), dense.rows);
    assert_eq!(first.boundaries_ev(), dense.bounds);
    assert_eq!(first.flux(), phi);
    assert_eq!(first.one_group_barns(), second.one_group_barns());
    let denominator = phi.iter().sum();
    for row in 0..dense.rows.len() {
        let expected = dense.collapse_row(row, &phi, denominator, 1, 5);
        assert_eq!(first.one_group_barns()[row].to_bits(), expected.to_bits());
        let expected_energy = dense.fission_average_energy_ev(row, &phi).unwrap();
        let actual_energy = first.fission_average_energy_ev(row, &phi).unwrap();
        assert_eq!(
            actual_energy.map(f64::to_bits),
            (dense.rows[row].mt == 18 && dense.rows[row].zap == 0)
                .then_some(expected_energy)
                .flatten()
                .map(f64::to_bits)
        );
    }

    let first_paths = cache_artifact_paths(&first_root, &library_sha, &index_sha, &phi).unwrap();
    let second_paths = cache_artifact_paths(&second_root, &library_sha, &index_sha, &phi).unwrap();
    assert_eq!(
        std::fs::read(&first_paths.prepared).unwrap(),
        std::fs::read(&second_paths.prepared).unwrap()
    );
    assert_eq!(
        std::fs::read(&first_paths.collapsed).unwrap(),
        std::fs::read(&second_paths.collapsed).unwrap()
    );

    let groupwise =
        load_or_prepare_groupwise_in(&first_root, source_text, &library_sha, &index_sha).unwrap();
    for row in 0..dense.rows.len() {
        for group in 0..dense.ngroups {
            assert_eq!(
                groupwise.cross_section(row, group).to_bits(),
                dense.sigma(row)[group].to_bits()
            );
        }
    }
    let selected = read_prepared_targets(
        &first_paths.prepared,
        &library_sha,
        &index_sha,
        &BTreeSet::from([1]),
    )
    .unwrap();
    assert_eq!(selected.rows(), &[dense.rows[1]]);
    assert_eq!(selected.spans()[0].source_row, 1);
    for group in 0..dense.ngroups {
        assert_eq!(
            selected.cross_section(0, group).to_bits(),
            dense.sigma(1)[group].to_bits()
        );
    }
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn corrupted_final_artifact_fails_instead_of_regenerating() {
    let scratch = scratch("corrupt");
    let source = scratch.join("source.npz");
    write_npz(&source, &fixture()).unwrap();
    let library_sha = sha256_file(&source);
    let index_sha = "22".repeat(32);
    let phi = [1.0; 5];
    let cache = scratch.join("cache");
    load_or_prepare_collapsed_in(
        &cache,
        source.to_str().unwrap(),
        &library_sha,
        &index_sha,
        &phi,
    )
    .unwrap();
    let paths = cache_artifact_paths(&cache, &library_sha, &index_sha, &phi).unwrap();
    let original = std::fs::read(&paths.collapsed).unwrap();
    let mut corrupted = original;
    let position = COLLAPSED_HEADER_BYTES + 8;
    corrupted[position] ^= 1;
    std::fs::write(&paths.collapsed, &corrupted).unwrap();
    let error = load_or_prepare_collapsed_in(
        &cache,
        source.to_str().unwrap(),
        &library_sha,
        &index_sha,
        &phi,
    )
    .unwrap_err();
    assert!(error.contains("integrity trailer"), "{error}");
    assert_eq!(std::fs::read(&paths.collapsed).unwrap(), corrupted);
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn validate_flux_accepts_zero_cache_only_for_zero_request() {
    let library = CollapsedLibrary {
        rows: Vec::new(),
        group_count: 3,
        boundaries_ev: vec![0.0, 1.0, 2.0, 3.0],
        flux: vec![0.0; 3],
        one_group_barns: vec![],
        fission_average_energy_ev: vec![],
        fission_average_present: vec![],
    };
    assert!(library.validate_flux(&[0.0, 0.0, 0.0]).is_ok());
    assert!(library.validate_flux(&[0.0, 0.0, 1.0]).is_err());
    assert!(library.validate_flux(&[0.0, 0.0]).is_err());
    assert!(library.validate_flux(&[0.0, f64::NAN, 0.0]).is_err());
    assert!(library.validate_flux(&[0.0, f64::INFINITY, 0.0]).is_err());
}

#[test]
fn validate_flux_accepts_rescaled_shape_and_rejects_shape_change() {
    let library = CollapsedLibrary {
        rows: Vec::new(),
        group_count: 3,
        boundaries_ev: vec![0.0, 1.0, 2.0, 3.0],
        flux: vec![2.0, 4.0, 6.0],
        one_group_barns: vec![],
        fission_average_energy_ev: vec![],
        fission_average_present: vec![],
    };
    // same shape, different normalization: collapsed rates are
    // flux-denominator-normalized, so reuse must be accepted
    assert!(library.validate_flux(&[1.0, 2.0, 3.0]).is_ok());
    assert!(library.validate_flux(&[200.0, 400.0, 600.0]).is_ok());
    // different shape fails closed
    let shape = library.validate_flux(&[2.0, 4.0, 6.001]).unwrap_err();
    assert!(shape.contains("does not match"), "{shape}");
    let count = library.validate_flux(&[2.0, 4.0]).unwrap_err();
    assert!(count.contains("groups"), "{count}");
    // a zero run spectrum is named as such, not as a cache mismatch
    let zero = library.validate_flux(&[0.0, 0.0, 0.0]).unwrap_err();
    assert!(zero.contains("no positive finite total flux"), "{zero}");
    assert!(!zero.contains("does not match"), "{zero}");
    // a zero cached spectrum is named as a cache defect
    let cached_zero = CollapsedLibrary {
        flux: vec![0.0, 0.0, 0.0],
        ..library
    };
    let message = cached_zero.validate_flux(&[1.0, 2.0, 3.0]).unwrap_err();
    assert!(message.contains("cache carries"), "{message}");
}
