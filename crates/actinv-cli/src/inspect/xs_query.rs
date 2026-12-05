//! `inspect xs`: reactions of an activation library and the one-group collapse of a spectrum.

use super::format::{nuclide_name, sci};
use super::library_query::{
    mt_label, product_name, same_boundaries_bitwise, structure_name, LibraryIndex,
};
use super::Output;
use actinv_core::report::Table;
use actinv_core::spec::Spectrum;
use actinv_data::groups::GroupStructure;
use actinv_data::library::{Library, ReactionLibrary};
use serde_json::{json, Value};

pub(super) struct XsSelection {
    pub(super) target: Option<usize>,
    pub(super) target_label: Option<String>,
    pub(super) mt: Option<i32>,
}

pub(super) fn load_spectrum(path: &str) -> Result<Spectrum, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read spectrum {path}: {error}"))?;
    let doc: Value = serde_json::from_str(&text)
        .map_err(|error| format!("cannot parse spectrum {path}: {error}"))?;
    let node = doc.get("spectrum").cloned().unwrap_or(doc);
    serde_json::from_value(node)
        .map_err(|error| format!("{path} is neither a spectrum nor a run spec: {error}"))
}

/// Ascending group fluxes of `spectrum` on the library's groups, checked against the library's group
/// structure as the solver checks it: a named structure must have the library's boundaries bitwise, a
/// custom one within the solver's 1e-12 relative tolerance, and a `rebin` spectrum is converted onto its
/// (named) destination structure, which must be the library's.
pub(super) fn spectrum_flux(spectrum: &Spectrum, library: &Library) -> Result<Vec<f64>, String> {
    let named = if spectrum.structure == "custom" {
        None
    } else {
        Some(
            GroupStructure::resolve_named(&spectrum.structure)?
                .ok_or_else(|| format!("unknown spectrum.structure '{}'", spectrum.structure))?,
        )
    };
    if let Some(named) = &named {
        if !same_boundaries_bitwise(&named.boundaries_ev, &library.bounds) {
            return Err(format!(
                "spectrum structure '{}' is not the library's group structure (its {} boundaries differ from the library's {})",
                spectrum.structure,
                named.boundaries_ev.len(),
                library.bounds.len()
            ));
        }
    }
    let flux = if spectrum.rebin.is_some() {
        spectrum.resolved_flux("spectrum")?.0
    } else {
        if spectrum.flux_per_group.len() != library.ngroups {
            return Err(format!(
                "spectrum has {} group fluxes; the library has {} groups",
                spectrum.flux_per_group.len(),
                library.ngroups
            ));
        }
        if spectrum.structure == "custom" {
            let bounds = spectrum
                .boundaries_eV
                .as_ref()
                .ok_or("custom spectrum needs boundaries_eV")?;
            if bounds.len() != library.bounds.len()
                || bounds.iter().zip(&library.bounds).any(|(left, right)| {
                    (left - right).abs() > 1e-12 * left.abs().max(right.abs()).max(1.0)
                })
            {
                return Err(
                    "spectrum boundaries_eV differ from the library group boundaries".into(),
                );
            }
        }
        spectrum.ascending_flux()
    };
    if flux.len() != library.ngroups {
        return Err(format!(
            "spectrum has {} group fluxes after rebin; the library has {} groups",
            flux.len(),
            library.ngroups
        ));
    }
    if flux.iter().any(|flux| !flux.is_finite() || *flux < 0.0) {
        return Err("spectrum group fluxes must be finite and nonnegative".into());
    }
    Ok(flux)
}

pub(super) fn xs_report(
    library: &Library,
    index: Option<&LibraryIndex>,
    source: &str,
    selection: &XsSelection,
    spectrum: Option<&Spectrum>,
) -> Result<Output, String> {
    let structure = structure_name(library.ngroups, &library.bounds, index);
    let flux = spectrum
        .map(|spectrum| spectrum_flux(spectrum, library))
        .transpose()?;
    let total_flux = flux.as_ref().map(|flux| flux.iter().sum::<f64>());
    let selected: Vec<usize> = library
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            selection.target.is_none_or(|target| row.target == target)
                && selection.mt.is_none_or(|mt| row.mt == mt)
        })
        .map(|(position, _)| position)
        .collect();
    if selected.is_empty() {
        return Err(format!(
            "no reactions match target {} and MT {} in {source}",
            selection.target_label.as_deref().unwrap_or("(any)"),
            selection
                .mt
                .map_or("(any)".to_string(), |mt| mt.to_string())
        ));
    }
    // Group-resolved values are only listed for one chosen target; a whole library would be huge.
    let include_groups = selection.target.is_some();
    let target_name = |target: usize| -> Option<String> {
        index
            .and_then(|index| index.targets.get(target))
            .map(|&(za, liso)| nuclide_name(za, liso))
    };
    let mut reactions = Vec::with_capacity(selected.len());
    let mut summary_rows = Vec::with_capacity(selected.len());
    let mut last_one_group: Option<(f64, f64)> = None;
    for &position in &selected {
        let row = &library.rows[position];
        let sigma = library.sigma(position);
        let nonzero = sigma.iter().filter(|value| **value > 0.0).count();
        let peak = sigma.iter().copied().fold(0.0_f64, f64::max);
        let product = product_name(row);
        let mut entry = json!({
            "target_index": row.target,
            "target": target_name(row.target),
            "mt": row.mt,
            "label": mt_label(row.mt),
            "product": product,
            "product_za": row.zap,
            "product_lfs": row.lfs,
            "lmf": row.lmf,
            "group_count": library.ngroups,
            "energy_structure": structure,
            "nonzero_groups": nonzero,
            "max_cross_section_b": peak,
        });
        if include_groups {
            entry["cross_section_b"] = json!(sigma.to_vec());
        }
        let mut one_group = None;
        if let (Some(flux), Some(total)) = (flux.as_ref(), total_flux) {
            let xs = <Library as ReactionLibrary>::one_group(library, position, flux);
            let rate = xs * 1e-24 * total;
            entry["one_group_xs_b"] = json!(xs);
            entry["reaction_rate_per_target_atom_per_s"] = json!(rate);
            one_group = Some((xs, rate));
            last_one_group = one_group;
        }
        let mut cells = vec![
            target_name(row.target).unwrap_or_else(|| row.target.to_string()),
            row.mt.to_string(),
            mt_label(row.mt).unwrap_or("").to_string(),
            product.unwrap_or_default(),
            library.ngroups.to_string(),
            nonzero.to_string(),
            sci(peak),
        ];
        if let Some((xs, rate)) = one_group {
            cells.push(sci(xs));
            cells.push(sci(rate));
        }
        summary_rows.push(cells);
        reactions.push(entry);
    }

    let mut json = json!({
        "schema": "actinv-inspect-xs-1",
        "source": source,
        "projectile": index.and_then(|index| index.text("projectile")),
        "energy_structure": structure,
        "group_count": library.ngroups,
        "target": selection.target_label,
        "mt": selection.mt,
        "reaction_count": reactions.len(),
        "group_cross_sections_included": include_groups,
        "reactions": reactions,
    });
    if include_groups {
        json["group_bounds_eV"] = json!(library.bounds);
    }
    if let (Some(spectrum), Some(total)) = (spectrum, total_flux) {
        json["spectrum"] = json!({
            "structure": spectrum.structure,
            "groups": library.ngroups,
            "total_flux_cm2_s": total,
        });
    }

    let tables = if let [position] = selected.as_slice() {
        // One reaction: print its group cross sections (and the flux when a spectrum is given).
        let sigma = library.sigma(*position);
        let mut headers = vec!["Group", "E low (eV)", "E high (eV)", "Sigma (b)"];
        if flux.is_some() {
            headers.push("Flux");
        }
        let rows = (0..library.ngroups)
            .map(|group| {
                let mut cells = vec![
                    group.to_string(),
                    sci(library.bounds[group]),
                    sci(library.bounds[group + 1]),
                    sci(sigma[group]),
                ];
                if let Some(flux) = &flux {
                    cells.push(sci(flux[group]));
                }
                cells
            })
            .collect();
        let row = &library.rows[*position];
        let mut tables = vec![Table {
            title: format!(
                "Group cross sections: {} MT={} ({} groups, {structure})",
                target_name(row.target).unwrap_or_else(|| row.target.to_string()),
                row.mt,
                library.ngroups
            ),
            headers: headers.iter().map(|header| header.to_string()).collect(),
            rows,
        }];
        if let Some((xs, rate)) = last_one_group {
            tables.push(Table {
                title: String::new(),
                headers: vec![
                    "One-group xs (b)".to_string(),
                    "Rate (1/atom/s)".to_string(),
                ],
                rows: vec![vec![sci(xs), sci(rate)]],
            });
        }
        tables
    } else {
        let mut headers = vec![
            "Target",
            "MT",
            "Reaction",
            "Product",
            "Groups",
            "Nonzero",
            "Max xs (b)",
        ];
        if flux.is_some() {
            headers.push("One-group xs (b)");
            headers.push("Rate (1/atom/s)");
        }
        vec![Table {
            title: format!("Reactions: {source} ({structure})"),
            headers: headers.iter().map(|header| header.to_string()).collect(),
            rows: summary_rows,
        }]
    };
    Ok(Output { json, tables })
}
