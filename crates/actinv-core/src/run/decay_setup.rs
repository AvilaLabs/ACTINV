//! Stage 1 of a run: the P43 option perturbations and P124 half-life overrides applied to a scaled view of the decay data, giving the decay edges and effective decay constants the solve uses.
use super::*;

impl PreparedRun {
    /// Stage 1 of a run: the P43 option perturbations and P124 half-life overrides applied to a scaled view of the decay data, giving the decay edges and effective decay constants the solve uses.
    pub(super) fn decay_setup(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
        lib: &ActivationLibrary,
        ch: &chain::Chain,
        decay_only: bool,
    ) -> Result<DecaySetup, String> {
        // ---- P43 option perturbations (nonlinear sampling). These are
        // ordinary spec options, so perturbed samples share one prepared
        // run: the maps are applied to a scaled view of the decay data
        // and to the effective yields, never to the prepared inputs.
        let mut decay_factors: BTreeMap<(i32, i32), f64> = spec
            .options
            .decay_scale
            .iter()
            .flatten()
            .map(|(name, factor)| {
                let key = match actinv_data::composition::material_key(name) {
                    Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => {
                        (za, liso)
                    }
                    _ => {
                        return Err(format!(
                            "decay_scale key '{name}' must be an explicit nuclide"
                        ))
                    }
                };
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!("decay_scale['{name}'] must be finite and positive"));
                }
                Ok((key, *factor))
            })
            .collect::<Result<_, String>>()?;
        // ---- named half-life overrides (P124, OVER ALAM/ADLAM). A new half-life replaces the
        // datum exactly as a decay_scale factor of (datum / new) would, so it rides the same
        // scaled decay view; `half_life_uncertainty` replaces the decay channel's relative sigma.
        let mut override_ledger: Vec<serde_json::Value> = Vec::new();
        let mut decay_relative_overrides: BTreeMap<(i32, i32), f64> = BTreeMap::new();
        for item in &spec.overrides {
            let key = match item.kind.as_str() {
                "half_life" | "half_life_uncertainty" => {
                    crate::overrides::nuclide_key(&item.nuclide)?
                }
                _ => continue,
            };
            let datum = self.nuclides.get(&key).ok_or_else(|| {
                format!(
                    "override {} '{}' names a nuclide absent from the decay data",
                    item.kind, item.nuclide
                )
            })?;
            if datum.lambda() <= 0.0 {
                return Err(format!(
                    "override {} '{}' names a stable nuclide",
                    item.kind, item.nuclide
                ));
            }
            if item.kind == "half_life" {
                let seconds = item.half_life_seconds()?;
                *decay_factors.entry(key).or_insert(1.0) *= datum.half_life / seconds;
                override_ledger.push(serde_json::json!({
                    "nuclide": item.nuclide,
                    "kind": item.kind,
                    "value": item.value,
                    "units": item.units,
                    "half_life_s": seconds,
                    "library_half_life_s": datum.half_life,
                }));
            } else {
                decay_relative_overrides.insert(key, item.value);
                override_ledger.push(serde_json::json!({
                    "nuclide": item.nuclide,
                    "kind": item.kind,
                    "relative_standard_uncertainty": item.value,
                }));
            }
        }
        let yield_factors: BTreeMap<(i32, i32, i32, i32), f64> = spec
            .options
            .yield_scale
            .iter()
            .flatten()
            .map(|(name, factor)| {
                let (parent_raw, product_raw) = name.split_once(':').ok_or_else(|| {
                    format!("yield_scale key '{name}' must be '<parent>:<product>' nuclide names")
                })?;
                let parse = |raw: &str| match actinv_data::composition::material_key(raw) {
                    Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => {
                        Ok((za, liso))
                    }
                    _ => Err(format!(
                        "yield_scale key '{raw}' must be an explicit nuclide"
                    )),
                };
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!("yield_scale['{name}'] must be finite and positive"));
                }
                let (pza, pliso) = parse(parent_raw)?;
                let (dza, dliso) = parse(product_raw)?;
                Ok(((pza, pliso, dza, dliso), *factor))
            })
            .collect::<Result<_, String>>()?;
        // Without decay_scale the prepared table is used as is; cloning it cost ~10 ms per mesh
        // cell (P81).
        let mut nuclides_scaled = (!decay_factors.is_empty()).then(|| self.nuclides.clone());
        for (key, factor) in &decay_factors {
            match ch.index.get(key) {
                None => {
                    return Err(format!(
                        "decay_scale nuclide '{}' is not in the decay chain",
                        name_of(key.0, key.1)
                    ))
                }
                Some(&i) if ch.lambda[i] <= 0.0 => {
                    return Err(format!(
                        "decay_scale nuclide '{}' is stable",
                        name_of(key.0, key.1)
                    ))
                }
                _ => {}
            }
            if let Some(nu) = nuclides_scaled
                .as_mut()
                .and_then(|table| table.get_mut(key))
            {
                nu.half_life /= *factor;
            }
        }
        let decay_edges: Vec<(usize, usize, f64)> = if decay_factors.is_empty() {
            ch.decay.clone()
        } else {
            let col_factors: HashMap<usize, f64> = decay_factors
                .iter()
                .filter_map(|(key, factor)| ch.index.get(key).map(|&i| (i, *factor)))
                .collect();
            ch.decay
                .iter()
                .map(|&(r, c, v)| (r, c, v * col_factors.get(&c).copied().unwrap_or(1.0)))
                .collect()
        };
        // Effective per-state decay constants. Derivative directions are
        // stored as edge_value / lambda_parent: with scaled edges
        // (v_eff = f * v_nom) the scaled lambda keeps the entries exact
        // branching weights (v_eff / lambda_eff = v_nom / lambda_nom).
        let lambda_eff: Vec<f64> = if decay_factors.is_empty() {
            ch.lambda.clone()
        } else {
            let mut l = ch.lambda.clone();
            for (key, factor) in &decay_factors {
                if let Some(&i) = ch.index.get(key) {
                    l[i] *= *factor;
                }
            }
            l
        };
        // A decay-only run (P124) has no library groups to agree with.
        if !decay_only {
            // the solver's flux: the supplied groups, or `spectrum.rebin`'s conversion onto the
            // library's structure
            let spectrum_groups = physical.flux.values().len();
            if lib.group_count() != spectrum_groups {
                if spec.spectrum.is_placeholder() {
                    return Err(format!(
                        "spectrum is required when a library is given: the spec declares no \
                         spectrum, and activation library '{}' has {} groups",
                        self.library_path,
                        lib.group_count()
                    ));
                }
                return Err(format!(
                    "spectrum has {} groups but activation library has {}",
                    spectrum_groups,
                    lib.group_count()
                ));
            }
            let declared_boundaries = match &spec.spectrum.rebin {
                // the conversion's destination is the named structure
                Some(_) => GroupStructure::resolve_named(&spec.spectrum.structure)?
                    .map(|destination| destination.boundaries_ev),
                None => spec.spectrum.boundaries_eV.clone(),
            };
            if let Some(boundaries) = &declared_boundaries {
                if boundaries.len() != lib.boundaries_ev().len()
                    || boundaries
                        .iter()
                        .zip(lib.boundaries_ev())
                        .any(|(declared, stored)| {
                            (declared - stored).abs()
                                > 1e-12 * declared.abs().max(stored.abs()).max(1.0)
                        })
                {
                    return Err(
                        "custom spectrum boundaries do not match the activation library boundaries"
                            .into(),
                    );
                }
            }
        }
        Ok(DecaySetup {
            decay_factors,
            decay_relative_overrides,
            override_ledger,
            yield_factors,
            nuclides_scaled,
            decay_edges,
            lambda_eff,
        })
    }
}

/// What `decay_setup` hands to the rest of the run.
pub(super) struct DecaySetup {
    pub(super) decay_factors: BTreeMap<(i32, i32), f64>,
    pub(super) decay_relative_overrides: BTreeMap<(i32, i32), f64>,
    pub(super) override_ledger: Vec<serde_json::Value>,
    pub(super) yield_factors: BTreeMap<(i32, i32, i32, i32), f64>,
    pub(super) nuclides_scaled: Option<HashMap<(i32, i32), decay::Nuclide>>,
    pub(super) decay_edges: Vec<(usize, usize, f64)>,
    pub(super) lambda_eff: Vec<f64>,
}
