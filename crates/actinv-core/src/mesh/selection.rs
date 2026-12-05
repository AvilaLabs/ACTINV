//! Which result fields a mesh keeps per cell: field lists, selection validation, and the lean cell text.

use crate::damage::DamageStepOut;
use crate::fission_count::{FissionCountOut, FissionStepOut, SfNeutronSourceOut};
use crate::photon::PhotonSourceOut;
use crate::power::{KermaStepOut, PowerStepOut};
use crate::radiological::RadiologicalStepOut;
use crate::run::{GasOut, GasSpecies, Heat, RunResult, StepOut};
use crate::summary::StepSummary;
use crate::uncertainty::StepUncertainty;
use std::collections::BTreeMap;

/// Top-level `RunResult` keys a `cell_result_fields` selection may keep.
pub(super) const RESULT_FIELDS: &[&str] = &[
    "spec_title",
    "entry_point",
    "projectile",
    "mode",
    "pruned_states",
    "total_states",
    "steps",
    "pathways",
    "pathway_closure",
    "ledger",
    "certificate",
    "ms",
];

/// Every key `RunResult` serializes to (a superset of `RESULT_FIELDS`: `screen`,
/// `isomer_pathway_shares` and `pathway_routes` are not selectable through `cell_result_fields`,
/// but `run_result_field` still has to know them so a future field can't be
/// added to the struct without a matching accessor arm going unnoticed). Used
/// only by the accessor-completeness unit tests: `run_result_field`'s match
/// arms are checked against this list there, not read at runtime.
#[cfg(test)]
pub(super) const RUN_RESULT_ACCESSOR_FIELDS: &[&str] = &[
    "spec_title",
    "entry_point",
    "projectile",
    "mode",
    "pruned_states",
    "total_states",
    "steps",
    "pathways",
    "screen",
    "pathway_closure",
    "isomer_pathway_shares",
    "pathway_routes",
    "ledger",
    "certificate",
    "ms",
];

/// `RunResult` fields that are absent (key omitted) rather than serialized as
/// `null` when unset (`#[serde(skip_serializing_if = "Option::is_none")]`).
/// `run_result_field` reports these as `Value::Null` when unset; none of them
/// can otherwise ever serialize to a literal `null`, so the sentinel is
/// unambiguous for exactly this set.
pub(super) const RESULT_OPTIONAL_FIELDS: &[&str] = &[
    "projectile",
    "screen",
    "isomer_pathway_shares",
    "pathway_routes",
];

/// Every key `StepOut` serializes to. Used both to validate `steps.<field>`
/// selections and, together with `RUN_RESULT_ACCESSOR_FIELDS`, to check that
/// `step_field`/`run_result_field` have a match arm for every field a future
/// change might add.
pub(super) const STEP_FIELDS: &[&str] = &[
    "step",
    "t_s",
    "flux",
    "flux_weighted_time_s",
    "fluence_n_cm2",
    "fluence_particles_cm2",
    "inventory",
    "activity_Bq_per_g",
    "heat_W_per_g",
    "leakage_atoms_per_g",
    "removed_atoms_per_g",
    "negative_atoms_zeroed",
    "total_atoms_per_g",
    "n_states_populated",
    "numerical_floor_atoms_per_g",
    "n_states_below_floor",
    "atoms_below_floor",
    "heat_bound_from_below_floor_W_per_g",
    "photon_source",
    "uncertainty",
    "radiological",
    "damage",
    "gas",
    "summary",
    "fission",
    "kerma",
    "power",
];

/// `StepOut` fields that are absent (key omitted) rather than serialized as
/// `null` when unset. See `RESULT_OPTIONAL_FIELDS`: none of these can
/// otherwise serialize to a literal `null`, so `Value::Null` is an
/// unambiguous "unset" sentinel for exactly this set.
pub(super) const STEP_OPTIONAL_FIELDS: &[&str] = &[
    "fluence_n_cm2",
    "fluence_particles_cm2",
    "removed_atoms_per_g",
    "photon_source",
    "uncertainty",
    "radiological",
    "damage",
    "gas",
    "summary",
    "fission",
    "kerma",
    "power",
];

/// Selected `steps.<field>[.<key>...]` entries of `cell_result_fields`, split
/// on `.` past the `steps.` prefix. Empty when there are none (P90's
/// unchanged route then applies).
pub(super) fn dotted_step_paths(fields: &[String]) -> Vec<Vec<&str>> {
    fields
        .iter()
        .filter_map(|field| {
            field
                .strip_prefix("steps.")
                .map(|rest| rest.split('.').collect())
        })
        .collect()
}

/// Validate one `steps.<rest>` entry: `<rest>`'s first segment must be a
/// `StepOut` field, and every further segment must descend through a JSON
/// object (checked against `maximal_step_out`'s shape — a `StepOut` with
/// every optional field populated, so absence in a particular run's step
/// never makes a structurally valid path look invalid). A dynamic map
/// (`activity_Bq_per_g`, `uncertainty.responses`, `damage.elements`) is left
/// empty in that shape, so a path cannot go past it into a data-dependent
/// key; only the map itself is selectable.
pub(super) fn validate_step_path(rest: &str) -> Result<(), String> {
    let segments: Vec<&str> = rest.split('.').collect();
    if segments.iter().any(|segment| segment.is_empty()) {
        return Err(format!(
            "cell_result_fields entry 'steps.{rest}' has an empty path segment"
        ));
    }
    let (field, tail) = segments
        .split_first()
        .expect("split on a non-empty string yields at least one segment");
    if !STEP_FIELDS.contains(field) {
        return Err(format!(
            "cell_result_fields entry 'steps.{rest}': '{field}' is not a StepOut field"
        ));
    }
    let shape = serde_json::to_value(maximal_step_out())
        .expect("a fully populated StepOut always serializes");
    let mut node = &shape[*field];
    for segment in tail {
        let object = node.as_object().ok_or_else(|| {
            format!(
                "cell_result_fields entry 'steps.{rest}' reaches a non-object value \
                 with segments remaining"
            )
        })?;
        node = object.get(*segment).ok_or_else(|| {
            format!("cell_result_fields entry 'steps.{rest}': '{segment}' is not a key there")
        })?;
    }
    Ok(())
}

/// A `StepOut` with every optional field populated (and every
/// `skip_serializing_if`-when-empty `Vec` given one placeholder element), used
/// only to learn the static JSON shape `steps.<field>[.<key>...]` validation
/// checks against. Values are placeholders; only key presence and whether a
/// node is an object, array or scalar matter. Kept in sync with `StepOut` by
/// `step_field_names_cover_every_key_a_populated_step_out_serializes` (a new
/// field left out here fails that test, not silently falls through).
pub(super) fn maximal_step_out() -> StepOut {
    StepOut {
        step: 0,
        t_s: 0.0,
        flux: 0.0,
        flux_weighted_time_s: 0.0,
        fluence_n_cm2: Some(0.0),
        fluence_particles_cm2: Some(0.0),
        inventory: Vec::new(),
        activity_Bq_per_g: BTreeMap::new(),
        heat_W_per_g: Heat {
            total: 0.0,
            alpha: 0.0,
            beta: 0.0,
            gamma: 0.0,
        },
        leakage_atoms_per_g: 0.0,
        removed_atoms_per_g: Some(0.0),
        negative_atoms_zeroed: 0.0,
        total_atoms_per_g: 0.0,
        n_states_populated: 0,
        numerical_floor_atoms_per_g: 0.0,
        n_states_below_floor: 0,
        atoms_below_floor: 0.0,
        heat_bound_from_below_floor_W_per_g: 0.0,
        photon_source: Some(PhotonSourceOut {
            group_structure: String::new(),
            boundaries_eV: Vec::new(),
            lines: Vec::new(),
            groups: Vec::new(),
            by_nuclide: Vec::new(),
            grouped_photons_s_g: 0.0,
            grouped_photons_s: 0.0,
            total_photons_s_g: 0.0,
            total_photons_s: 0.0,
            source_power_W_g: 0.0,
            source_power_W: 0.0,
            ungrouped_power_W_g: 0.0,
            unrepresented_gamma_power_W_g: 0.0,
            represented_gamma_power_fraction: 0.0,
            contact_gamma_air_dose_proxy_Gy_h: None,
            dose_response_power_coverage: None,
            dose_response_subthreshold_power_W_g: 0.0,
            point_source_dose: None,
            bremsstrahlung: None,
            estimated_gamma_power_W_g: None,
            excluded_xray_power_W_g: None,
            estimated_spectra: None,
        }),
        uncertainty: Some(StepUncertainty {
            method: "shape",
            uncovered_library_rows: Vec::new(),
            absent_cross_parameter_pairs: 0,
            maximum_covariance_asymmetry_barn2: 0.0,
            excluded_blocks: Vec::new(),
            uncovered_decay_constants: vec!["shape".into()],
            uncovered_yield_products: vec!["shape".into()],
            responses: BTreeMap::new(),
        }),
        radiological: Some(RadiologicalStepOut {
            responses: Vec::new(),
        }),
        damage: Some(DamageStepOut {
            dpa_rate_per_s: 0.0,
            dpa: 0.0,
            damage_energy_eV_per_g_s: 0.0,
            covered_atom_fraction: 0.0,
            elements: BTreeMap::new(),
            recoil: None,
        }),
        gas: Some(GasOut {
            H1: placeholder_gas_species(),
            H2: placeholder_gas_species(),
            H3: placeholder_gas_species(),
            He3: placeholder_gas_species(),
            He4: placeholder_gas_species(),
            H_appm: 0.0,
            He_appm: 0.0,
            H_inventory_appm: 0.0,
            He_inventory_appm: 0.0,
            initial_atoms_per_g: 0.0,
        }),
        summary: Some(StepSummary::shape_placeholder()),
        fission: Some(FissionStepOut {
            count: Some(FissionCountOut {
                fissions_per_g: 0.0,
                neutron_induced_fissions_per_g: 0.0,
                spontaneous_fissions_per_g: 0.0,
                initial_heavy_metal_atoms_per_g: 0.0,
                burnup_percent: Some(0.0),
                energy_per_fission_MeV: 0.0,
                burnup_MWd_per_kg_hm: Some(0.0),
            }),
            spontaneous_neutron_source: Some(SfNeutronSourceOut {
                neutrons_per_s_per_g: 0.0,
                by_nuclide: BTreeMap::new(),
                uncovered_sf_decays_per_s_per_g: 0.0,
            }),
        }),
        kerma: Some(KermaStepOut {
            flux_multiplier: 0.0,
            heating_W_per_g: 0.0,
            heating_W_cm3: Some(0.0),
            damage_energy_eV_per_g_s: Some(0.0),
            n_contributing_nuclides: 0,
            top_contributors: Vec::new(),
            other_heating_W_per_g: 0.0,
            covered_atom_fraction: 0.0,
        }),
        power: Some(PowerStepOut {
            requested_W_per_g: 0.0,
            requested_W_cm3: Some(0.0),
            tolerance: 0.0,
            substeps: 0,
            max_substeps: 0,
            substep_duration_s: 0.0,
            max_power_drift: 0.0,
            converged: true,
            estimated_flux_multiplier: 0.0,
            mean_flux_multiplier: 0.0,
            flux_multiplier_per_substep: Vec::new(),
            flux_per_substep_cm2_s: Vec::new(),
            refinement: Vec::new(),
        }),
    }
}

pub(super) fn placeholder_gas_species() -> GasSpecies {
    GasSpecies {
        atoms_per_g: 0.0,
        produced_atoms_per_g: 0.0,
        appm: 0.0,
        inventory_appm: 0.0,
    }
}

/// Explicit accessor for one `RunResult` top-level field's `serde_json::Value`.
/// `None` for a name that is not a `RunResult` field at all;
/// `Some(Ok(Value::Null))` for a `RESULT_OPTIONAL_FIELDS` name whose `Option`
/// is unset (never otherwise reachable, since none of those fields serialize
/// to a literal `null` when set — see `RESULT_OPTIONAL_FIELDS`).
pub(super) fn run_result_field(
    result: &RunResult,
    name: &str,
) -> Option<Result<serde_json::Value, String>> {
    let value = match name {
        "spec_title" => serde_json::to_value(&result.spec_title),
        "entry_point" => serde_json::to_value(&result.entry_point),
        "projectile" => match &result.projectile {
            Some(projectile) => serde_json::to_value(projectile),
            None => Ok(serde_json::Value::Null),
        },
        "mode" => serde_json::to_value(&result.mode),
        "pruned_states" => serde_json::to_value(result.pruned_states),
        "total_states" => serde_json::to_value(result.total_states),
        "steps" => serde_json::to_value(&result.steps),
        "pathways" => serde_json::to_value(&result.pathways),
        "screen" => match &result.screen {
            Some(screen) => serde_json::to_value(screen),
            None => Ok(serde_json::Value::Null),
        },
        "pathway_closure" => serde_json::to_value(result.pathway_closure),
        "isomer_pathway_shares" => match &result.isomer_pathway_shares {
            Some(shares) => serde_json::to_value(shares),
            None => Ok(serde_json::Value::Null),
        },
        "pathway_routes" => match &result.pathway_routes {
            Some(routes) => serde_json::to_value(routes),
            None => Ok(serde_json::Value::Null),
        },
        "ledger" => serde_json::to_value(&result.ledger),
        "certificate" => serde_json::to_value(&result.certificate),
        "ms" => serde_json::to_value(result.ms),
        _ => return None,
    };
    Some(value.map_err(|error| error.to_string()))
}

/// Explicit accessor for one `StepOut` top-level field's `serde_json::Value`.
/// See `run_result_field`; `STEP_OPTIONAL_FIELDS` is the analogous unset-sentinel set here.
pub(super) fn step_field(step: &StepOut, name: &str) -> Option<Result<serde_json::Value, String>> {
    let value = match name {
        "step" => serde_json::to_value(step.step),
        "t_s" => serde_json::to_value(step.t_s),
        "flux" => serde_json::to_value(step.flux),
        "flux_weighted_time_s" => serde_json::to_value(step.flux_weighted_time_s),
        "fluence_n_cm2" => match step.fluence_n_cm2 {
            Some(value) => serde_json::to_value(value),
            None => Ok(serde_json::Value::Null),
        },
        "fluence_particles_cm2" => match step.fluence_particles_cm2 {
            Some(value) => serde_json::to_value(value),
            None => Ok(serde_json::Value::Null),
        },
        "inventory" => serde_json::to_value(&step.inventory),
        "activity_Bq_per_g" => serde_json::to_value(&step.activity_Bq_per_g),
        "heat_W_per_g" => serde_json::to_value(&step.heat_W_per_g),
        "leakage_atoms_per_g" => serde_json::to_value(step.leakage_atoms_per_g),
        "removed_atoms_per_g" => match step.removed_atoms_per_g {
            Some(value) => serde_json::to_value(value),
            None => Ok(serde_json::Value::Null),
        },
        "negative_atoms_zeroed" => serde_json::to_value(step.negative_atoms_zeroed),
        "total_atoms_per_g" => serde_json::to_value(step.total_atoms_per_g),
        "n_states_populated" => serde_json::to_value(step.n_states_populated),
        "numerical_floor_atoms_per_g" => serde_json::to_value(step.numerical_floor_atoms_per_g),
        "n_states_below_floor" => serde_json::to_value(step.n_states_below_floor),
        "atoms_below_floor" => serde_json::to_value(step.atoms_below_floor),
        "heat_bound_from_below_floor_W_per_g" => {
            serde_json::to_value(step.heat_bound_from_below_floor_W_per_g)
        }
        "photon_source" => match &step.photon_source {
            Some(photon_source) => serde_json::to_value(photon_source),
            None => Ok(serde_json::Value::Null),
        },
        "uncertainty" => match &step.uncertainty {
            Some(uncertainty) => serde_json::to_value(uncertainty),
            None => Ok(serde_json::Value::Null),
        },
        "radiological" => match &step.radiological {
            Some(radiological) => serde_json::to_value(radiological),
            None => Ok(serde_json::Value::Null),
        },
        "damage" => match &step.damage {
            Some(damage) => serde_json::to_value(damage),
            None => Ok(serde_json::Value::Null),
        },
        "gas" => match &step.gas {
            Some(gas) => serde_json::to_value(gas),
            None => Ok(serde_json::Value::Null),
        },
        "summary" => match &step.summary {
            Some(summary) => serde_json::to_value(summary),
            None => Ok(serde_json::Value::Null),
        },
        "fission" => match &step.fission {
            Some(fission) => serde_json::to_value(fission),
            None => Ok(serde_json::Value::Null),
        },
        "kerma" => match &step.kerma {
            Some(kerma) => serde_json::to_value(kerma),
            None => Ok(serde_json::Value::Null),
        },
        "power" => match &step.power {
            Some(power) => serde_json::to_value(power),
            None => Ok(serde_json::Value::Null),
        },
        _ => return None,
    };
    Some(value.map_err(|error| error.to_string()))
}

/// Prune `value` (a JSON object) to the keys named by `tails`' first segments;
/// a tail that ends there keeps that key's value whole, one that continues
/// recurses. Called only on paths `validate_step_path` already accepted, so
/// `value` is always an object here and every requested key is present.
pub(super) fn prune_object(
    value: &serde_json::Value,
    tails: &[&[&str]],
) -> Result<serde_json::Value, String> {
    let object = value
        .as_object()
        .ok_or("cell_result_fields: a dotted path reaches a non-object value")?;
    let mut grouped: BTreeMap<&str, Vec<&[&str]>> = BTreeMap::new();
    for tail in tails {
        let (head, rest) = tail
            .split_first()
            .expect("prune_object is never called with an empty tail");
        grouped.entry(*head).or_default().push(rest);
    }
    let mut out = serde_json::Map::new();
    for (key, rests) in grouped {
        let Some(child) = object.get(key) else {
            continue;
        };
        let value = if rests.iter().any(|rest| rest.is_empty()) {
            child.clone()
        } else {
            prune_object(child, &rests)?
        };
        out.insert(key.to_string(), value);
    }
    Ok(serde_json::Value::Object(out))
}

/// Build one step's lean object: `"step"` plus each selected `StepOut` field,
/// pruned to the selected keys. A selected field whose value is unset in this
/// step (`STEP_OPTIONAL_FIELDS`, e.g. `photon_source` without photon output)
/// is left out entirely, as in the full output.
pub(super) fn build_lean_step(
    step: &StepOut,
    step_paths: &[Vec<&str>],
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut grouped: BTreeMap<&str, Vec<&[&str]>> = BTreeMap::new();
    for path in step_paths {
        let (head, tail) = path
            .split_first()
            .expect("validate_step_path rejects an empty path");
        grouped.entry(*head).or_default().push(tail);
    }
    let mut out = serde_json::Map::new();
    out.insert("step".to_string(), serde_json::Value::from(step.step));
    for (field, tails) in grouped {
        if field == "step" {
            continue; // already emitted unconditionally
        }
        let whole = step_field(step, field)
            .ok_or_else(|| format!("internal: unvalidated step field '{field}'"))??;
        if STEP_OPTIONAL_FIELDS.contains(&field) && whole.is_null() {
            continue;
        }
        let value = if tails.iter().any(|tail| tail.is_empty()) {
            whole
        } else {
            prune_object(&whole, &tails)?
        };
        out.insert(field.to_string(), value);
    }
    Ok(out)
}

/// Build the lean cell text directly from `result`'s fields, never
/// serializing the whole `RunResult`. `top_fields` are the non-`steps.`
/// `cell_result_fields` entries; `"ms"` is always left out (it is removed
/// unconditionally in the unchanged route too, via `result_without_timing`).
pub(super) fn lean_cell_text(
    result: &RunResult,
    top_fields: &[&str],
    step_paths: &[Vec<&str>],
) -> Result<String, String> {
    let mut map: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    for &field in top_fields {
        if field == "steps" || field == "ms" {
            continue;
        }
        let value = run_result_field(result, field)
            .ok_or_else(|| format!("cell_result_fields entry '{field}' is not a run-result field"))?
            .map_err(|error| format!("field '{field}': {error}"))?;
        if RESULT_OPTIONAL_FIELDS.contains(&field) && value.is_null() {
            continue;
        }
        map.insert(field.to_string(), value);
    }
    if !step_paths.is_empty() {
        let mut steps = Vec::with_capacity(result.steps.len());
        for step in &result.steps {
            steps.push(serde_json::Value::Object(build_lean_step(
                step, step_paths,
            )?));
        }
        map.insert("steps".to_string(), serde_json::Value::Array(steps));
    }
    serde_json::to_string(&map).map_err(|error| error.to_string())
}

/// Empty each step's photon `lines` and `by_nuclide` lists unless a path selects them, so the lean
/// route does not serialize thousands of entries only to prune them away. `prune_object` keeps
/// just the selected keys, so the cell text is unchanged.
pub(super) fn drop_unselected_photon_lists(result: &mut RunResult, step_paths: &[Vec<&str>]) {
    let selected: Vec<&[&str]> = step_paths
        .iter()
        .filter(|path| path.first() == Some(&"photon_source"))
        .map(|path| &path[1..])
        .collect();
    if selected.iter().any(|tail| tail.is_empty()) {
        return;
    }
    let keeps = |key: &str| selected.iter().any(|tail| tail.first() == Some(&key));
    let (lines, by_nuclide) = (keeps("lines"), keeps("by_nuclide"));
    for step in &mut result.steps {
        if let Some(source) = step.photon_source.as_mut() {
            if !lines {
                source.lines = Vec::new();
            }
            if !by_nuclide {
                source.by_nuclide = Vec::new();
            }
        }
    }
}
