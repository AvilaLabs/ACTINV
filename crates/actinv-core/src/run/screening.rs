//! The P65 certified screening block: each screened quantity bounded from the solved inventory, or None when the spec asks for no screening.
use super::*;

impl PreparedRun {
    /// The P65 certified screening block: each screened quantity bounded from the solved inventory, or None when the spec asks for no screening.
    #[allow(
        clippy::too_many_arguments,
        reason = "the block reads that many of the run's values; each is one argument"
    )]
    pub(super) fn screening_block(
        &self,
        spec: &Spec,
        steps: &[StepOut],
        pruned: &crate::prune::PruneOutcome,
        keep: &[usize],
        activity_bound_Bq_per_g: f64,
        heat_bound_W_per_g: f64,
        activity_bound_by_nuclide: &BTreeMap<String, f64>,
    ) -> Option<serde_json::Value> {
        if let Some(screen) = spec.options.screen.as_ref() {
            let bound_for = |response: &str| -> Option<(f64, f64)> {
                // (lower-bound widening, upper-bound widening); heat's upper
                // also absorbs the below-floor bound at emit time.
                if response.starts_with("heat.") {
                    Some((heat_bound_W_per_g, heat_bound_W_per_g))
                } else if response == "activity.total" {
                    Some((activity_bound_Bq_per_g, activity_bound_Bq_per_g))
                } else if let Some(name) = response.strip_prefix("activity:") {
                    let b = activity_bound_by_nuclide.get(name).copied().unwrap_or(0.0);
                    Some((b, b))
                } else {
                    None
                }
            };
            let mut names: Vec<String> = spec
                .uncertainty
                .as_ref()
                .map(|u| u.responses.clone())
                .unwrap_or_default();
            for base in ["heat.total", "activity.total"] {
                if !names.iter().any(|n| n == base) {
                    names.push(base.into());
                }
            }
            let mut certified: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
            for (si, step) in steps.iter().enumerate() {
                let mut per_resp = serde_json::Map::new();
                for response in &names {
                    let Some((blo, mut bhi)) = bound_for(response) else {
                        continue;
                    };
                    if response.starts_with("heat.") {
                        bhi += step.heat_bound_from_below_floor_W_per_g;
                    }
                    // Prefer the band's conservative edge; an unbanded run
                    // certifies the nominal — labelled honestly.
                    let (lo, hi, edge) = step
                        .uncertainty
                        .as_ref()
                        .and_then(|u| u.responses.get(response))
                        .map(|r| {
                            (
                                r.conservative_interval[0],
                                r.conservative_interval[1],
                                "conservative",
                            )
                        })
                        .unwrap_or_else(|| {
                            let n = nominal_response(step, response);
                            (n, n, "nominal")
                        });
                    per_resp.insert(
                        response.clone(),
                        serde_json::json!({
                            "edge": edge,
                            "lower": lo - blo,
                            "upper": hi + bhi,
                            "bound_lower": blo,
                            "bound_upper": bhi,
                        }),
                    );
                }
                certified.insert(si.to_string(), serde_json::Value::Object(per_resp));
            }
            Some(serde_json::json!({
                "bmin_atoms_per_g": screen.bmin_atoms_per_g,
                "kept_states": keep.len(),
                "dropped_states": pruned.dropped.len(),
                "heat_W_per_g_bound": heat_bound_W_per_g,
                "activity_Bq_per_g_bound": activity_bound_Bq_per_g,
                "certified": serde_json::Value::Object(certified),
            }))
        } else {
            None
        }
    }
}
