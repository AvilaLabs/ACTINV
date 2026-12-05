//! `inspect decay`: decay modes, daughters, gamma totals and the estimated photon spectrum.

use super::format::{nuclide_name, parse_nuclide, sci};
use super::Output;
use actinv_core::chain::{rtyp_digits, step_of};
use actinv_core::photon;
use actinv_core::report::Table;
use actinv_data::decay::Nuclide;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn mode_label(rtyp: f64) -> String {
    let names: Vec<&str> = rtyp_digits(rtyp)
        .into_iter()
        .map(|digit| match digit {
            1 => "beta-",
            2 => "beta+/EC",
            3 => "IT",
            4 => "alpha",
            5 => "n",
            6 => "SF",
            7 => "p",
            _ => "?",
        })
        .collect();
    if names.is_empty() {
        "?".to_string()
    } else {
        names.join(" + ")
    }
}

/// Daughter state of one decay mode, as the decay network resolves it; `None` for spontaneous
/// fission and for modes the network does not model.
pub(super) fn mode_daughter(za: i32, rtyp: f64, rfs: f64) -> Option<(i32, i32)> {
    let (mut z, mut a) = (za / 1000, za % 1000);
    for digit in rtyp_digits(rtyp) {
        let (delta_z, delta_a) = step_of(digit)?;
        z += delta_z;
        a += delta_a;
    }
    (z >= 1 && a >= 1).then(|| (z * 1000 + a, rfs.round() as i32))
}

pub(super) fn spectrum_label(styp: f64) -> &'static str {
    match styp.round() as i32 {
        0 => "gamma",
        1 => "beta-",
        2 => "beta+/EC",
        3 => "internal-transition",
        4 => "alpha",
        5 => "neutron",
        6 => "spontaneous-fission",
        7 => "proton",
        8 => "discrete-electron",
        9 => "x-ray/annihilation",
        _ => "other",
    }
}

/// Discrete line count and total energy per decay (eV) over the spectra of one ENDF STYP.
/// A line's yield per decay is the spectrum's discrete normalisation FD times its intensity RI.
pub(super) fn line_summary(nuclide: &Nuclide, styp: i32) -> (usize, f64) {
    let mut lines = 0;
    let mut energy = 0.0;
    for spectrum in nuclide
        .spectra
        .iter()
        .filter(|spectrum| spectrum.styp.round() as i32 == styp)
    {
        lines += spectrum.discrete.len();
        for line in &spectrum.discrete {
            energy += spectrum.fd * line.intensity * line.energy;
        }
    }
    (lines, energy)
}

pub(super) fn decay_entry(nuclide: &Nuclide) -> Value {
    let stable = nuclide.nst == 1 || nuclide.half_life <= 0.0;
    let modes: Vec<Value> = nuclide
        .modes
        .iter()
        .map(|mode| {
            let daughter = mode_daughter(nuclide.za, mode.rtyp, mode.rfs);
            json!({
                "rtyp": mode.rtyp,
                "type": mode_label(mode.rtyp),
                "branching_ratio": mode.br,
                "branching_ratio_uncertainty": mode.dbr,
                "q_eV": mode.q,
                "daughter": daughter.map(|(za, liso)| nuclide_name(za, liso)),
                "daughter_za": daughter.map(|(za, _)| za),
                "daughter_liso": daughter.map(|(_, liso)| liso),
            })
        })
        .collect();
    let (gamma_lines, gamma_energy) = line_summary(nuclide, 0);
    let spectra: Vec<Value> = nuclide
        .spectra
        .iter()
        .map(|spectrum| {
            json!({
                "type": spectrum_label(spectrum.styp),
                "styp": spectrum.styp,
                "discrete_lines": spectrum.discrete.len(),
                "has_continuum": spectrum.continuous.is_some(),
                "average_energy_eV": spectrum.average_energy,
            })
        })
        .collect();
    json!({
        "nuclide": nuclide_name(nuclide.za, nuclide.liso),
        "za": nuclide.za,
        "liso": nuclide.liso,
        "stable": stable,
        "half_life_s": if stable { Value::Null } else { json!(nuclide.half_life) },
        "half_life_uncertainty_s": if stable { Value::Null } else { json!(nuclide.d_half_life) },
        "decay_constant_per_s": nuclide.lambda(),
        "mean_energy_eV": {
            "beta": nuclide.e_light(),
            "gamma": nuclide.e_em(),
            "alpha": nuclide.e_heavy(),
        },
        "modes": modes,
        "gamma": {
            "discrete_lines": gamma_lines,
            "total_energy_eV_per_decay": gamma_energy,
        },
        "spectra": spectra,
    })
}

pub(super) fn decay_row(nuclide: &Nuclide) -> Vec<String> {
    let stable = nuclide.nst == 1 || nuclide.half_life <= 0.0;
    let modes = nuclide
        .modes
        .iter()
        .map(|mode| format!("{} {:.4}%", mode_label(mode.rtyp), mode.br * 100.0))
        .collect::<Vec<_>>()
        .join("; ");
    let (gamma_lines, gamma_energy) = line_summary(nuclide, 0);
    vec![
        nuclide_name(nuclide.za, nuclide.liso),
        if stable {
            "stable".to_string()
        } else {
            sci(nuclide.half_life)
        },
        modes,
        sci(nuclide.e_light()),
        sci(nuclide.e_em()),
        sci(nuclide.e_heavy()),
        gamma_lines.to_string(),
        sci(gamma_energy),
    ]
}

pub(super) fn decay_report(
    table: &HashMap<(i32, i32), Nuclide>,
    requested: &[String],
    source: &str,
) -> Result<Output, String> {
    let mut keys: Vec<(i32, i32)> = if requested.is_empty() {
        table.keys().copied().collect()
    } else {
        requested
            .iter()
            .map(|name| parse_nuclide(name))
            .collect::<Result<Vec<_>, String>>()?
    };
    keys.sort_unstable();
    keys.dedup();
    let mut entries = Vec::with_capacity(keys.len());
    let mut rows = Vec::with_capacity(keys.len());
    for &(za, liso) in &keys {
        let nuclide = table.get(&(za, liso)).ok_or_else(|| {
            format!(
                "{} (ZA={za} LISO={liso}) is not in {source}",
                nuclide_name(za, liso)
            )
        })?;
        entries.push(decay_entry(nuclide));
        rows.push(decay_row(nuclide));
    }
    let json = json!({
        "schema": "actinv-inspect-decay-1",
        "source": source,
        "count": entries.len(),
        "nuclides": entries,
    });
    let headers = [
        "Nuclide",
        "Half-life (s)",
        "Modes",
        "E beta (eV)",
        "E gamma (eV)",
        "E alpha (eV)",
        "Gamma lines",
        "Gamma E/decay (eV)",
    ];
    Ok(Output {
        json,
        tables: vec![Table {
            title: format!("Decay data: {source}"),
            headers: headers.iter().map(|header| header.to_string()).collect(),
            rows,
        }],
    })
}

/// Photon group boundaries chosen as the spec's `photon` block chooses them: `fispact-24`
/// (default), `steiner-22`, or `custom` boundaries given as a comma-separated list in eV.
pub(super) fn photon_group_selection(
    structure: Option<&str>,
    custom: Option<&str>,
) -> Result<(String, Vec<f64>), String> {
    match (structure, custom) {
        (None | Some("custom"), Some(list)) => {
            let boundaries = list
                .split(',')
                .map(|item| {
                    item.trim().parse::<f64>().map_err(|_| {
                        format!("--group-boundaries-eV entry '{item}' is not a number")
                    })
                })
                .collect::<Result<Vec<f64>, String>>()?;
            if boundaries.len() < 2
                || boundaries[0] < 0.0
                || boundaries.iter().any(|v| !v.is_finite())
                || boundaries.windows(2).any(|w| w[1] <= w[0])
            {
                return Err(
                    "--group-boundaries-eV must be at least two finite, nonnegative, strictly \
                     increasing energies"
                        .into(),
                );
            }
            Ok(("custom".into(), boundaries))
        }
        (Some(name), Some(_)) => Err(format!(
            "--group-boundaries-eV is only valid with --group-structure custom, not '{name}'"
        )),
        (None | Some("fispact-24"), None) => Ok((
            "fispact-24".into(),
            actinv_core::photon::FISPACT_24_BOUNDARIES_EV.to_vec(),
        )),
        (Some("steiner-22"), None) => Ok((
            "steiner-22".into(),
            actinv_core::photon::STEINER_22_BOUNDARIES_EV.to_vec(),
        )),
        (Some("custom"), None) => {
            Err("--group-structure custom needs --group-boundaries-eV".into())
        }
        (Some(other), None) => Err(format!("unknown photon group structure '{other}'")),
    }
}

/// The estimated photon spectrum (`photon.missing_spectra: "estimate"`) of each requested
/// nuclide in a photon group structure, beside its evaluated grouped spectrum when the record
/// has one. Both are per decay.
pub(super) fn estimated_spectrum_report(
    table: &HashMap<(i32, i32), Nuclide>,
    requested: &[String],
    source: &str,
    structure: &str,
    boundaries: &[f64],
) -> Result<Output, String> {
    let mut keys: Vec<(i32, i32)> = if requested.is_empty() {
        table.keys().copied().collect()
    } else {
        requested
            .iter()
            .map(|name| parse_nuclide(name))
            .collect::<Result<Vec<_>, String>>()?
    };
    keys.sort_unstable();
    keys.dedup();
    let mut entries = Vec::with_capacity(keys.len());
    let mut tables = Vec::new();
    for &(za, liso) in &keys {
        let name = nuclide_name(za, liso);
        let nuclide = table
            .get(&(za, liso))
            .ok_or_else(|| format!("{name} (ZA={za} LISO={liso}) is not in {source}"))?;
        let estimated = photon::estimated_grouped_spectrum(nuclide, boundaries)?;
        let evaluated = photon::evaluated_grouped_spectrum(nuclide, boundaries)?;
        let to_value = |spectrum: &photon::GroupedSpectrum| {
            serde_json::to_value(spectrum).map_err(|error| format!("serialise spectrum: {error}"))
        };
        let estimate_json = match &estimated {
            Some((model, spectrum)) => {
                let e_cap = model
                    .q_cap_eV
                    .unwrap_or_else(|| boundaries[boundaries.len() - 1]);
                json!({
                    "decay_mode": model.mode.label(),
                    "exponent_a": photon::ESTIMATE_EXPONENT,
                    "e_max_manual_eV": model.e_max_manual_eV,
                    "e_max_eV": model.e_max_eV,
                    "q_cap_eV": model.q_cap_eV,
                    "e_cap_eV": e_cap,
                    // Where a dose bound may place this nuclide's photons: each group whose
                    // lower edge is below e_cap, clipped to e_cap.
                    "allowed_intervals_eV": photon::allowed_intervals(boundaries, e_cap),
                    "spectrum": to_value(spectrum)?,
                })
            }
            None => Value::Null,
        };
        let evaluated_json = match &evaluated {
            Some(spectrum) => to_value(spectrum)?,
            None => Value::Null,
        };
        entries.push(json!({
            "nuclide": name,
            "za": za,
            "liso": liso,
            "mean_energy_eV": {
                "beta": nuclide.e_light(),
                "gamma": nuclide.e_em(),
            },
            "estimate": estimate_json,
            "evaluated": evaluated_json,
        }));
        let mut rows = Vec::with_capacity(boundaries.len() - 1);
        for g in 0..boundaries.len() - 1 {
            let estimate_cells = match &estimated {
                Some((_, spectrum)) => [
                    sci(spectrum.groups[g].photons_per_decay),
                    sci(spectrum.groups[g].energy_eV_per_decay),
                ],
                None => ["-".to_string(), "-".to_string()],
            };
            let evaluated_cells = match &evaluated {
                Some(spectrum) => [
                    sci(spectrum.groups[g].photons_per_decay),
                    sci(spectrum.groups[g].energy_eV_per_decay),
                ],
                None => ["-".to_string(), "-".to_string()],
            };
            let [estimated_photons, estimated_energy] = estimate_cells;
            let [evaluated_photons, evaluated_energy] = evaluated_cells;
            rows.push(vec![
                sci(boundaries[g]),
                sci(boundaries[g + 1]),
                estimated_photons,
                estimated_energy,
                evaluated_photons,
                evaluated_energy,
            ]);
        }
        let title = match &estimated {
            Some((model, _)) => {
                let cap = match model.q_cap_eV {
                    Some(q) => format!("Q cap {} eV", sci(q)),
                    None => "no Q cap".to_string(),
                };
                format!(
                    "Estimated photon spectrum of {name} ({structure}): mode {}, E_max {} eV \
                     (manual {} eV, {cap})",
                    model.mode.label(),
                    sci(model.e_max_eV),
                    sci(model.e_max_manual_eV),
                )
            }
            None => format!("Estimated photon spectrum of {name} ({structure}): no mean EM energy"),
        };
        tables.push(Table {
            title,
            headers: [
                "Low (eV)",
                "High (eV)",
                "Estimated photons/decay",
                "Estimated E/decay (eV)",
                "Evaluated photons/decay",
                "Evaluated E/decay (eV)",
            ]
            .iter()
            .map(|header| header.to_string())
            .collect(),
            rows,
        });
    }
    let json = json!({
        "schema": "actinv-inspect-decay-estimated-spectrum-1",
        "source": source,
        "group_structure": structure,
        "boundaries_eV": boundaries,
        "exponent_a": photon::ESTIMATE_EXPONENT,
        "count": entries.len(),
        "nuclides": entries,
    });
    Ok(Output { json, tables })
}
