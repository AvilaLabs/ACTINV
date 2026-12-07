//! Stage 12 of a run: the named cross-section overrides (P124, OVER ACROSS) resolved and checked against the rest of the spec, and the view over the library that substitutes their collapsed values, so rates, optical depth and mode selection all see the same number.
use super::*;

impl PreparedRun {
    /// Stage 12 of a run: the named cross-section overrides (P124, OVER ACROSS) resolved and checked against the rest of the spec, and the view over the library that substitutes their collapsed values, so rates, optical depth and mode selection all see the same number.
    pub(super) fn cross_section_overrides(
        &self,
        spec: &Spec,
        lib: &ActivationLibrary,
        lib_targets: &[(i32, i32)],
        shield_plan: &Option<crate::shielding::ShieldPlan>,
    ) -> Result<crate::overrides::CrossSectionOverrides, String> {
        let cross_overrides =
            crate::overrides::resolve_cross_sections(&spec.overrides, lib.rows(), lib_targets)?;
        if !cross_overrides.is_empty() {
            if spec.uncertainty.is_some() {
                return Err("cross-section overrides cannot be combined with uncertainty".into());
            }
            if shield_plan.is_some() && cross_overrides.has_absolute() {
                return Err(
                    "override cross_section cannot be combined with self_shielding; \
                     use cross_section_scale"
                        .into(),
                );
            }
        }
        Ok(cross_overrides)
    }

    /// The ledger entries of the override view: each overridden row's base-spectrum collapse before and after.
    pub(super) fn record_cross_section_overrides(
        &self,
        override_view: &Option<crate::overrides::OverriddenLibrary<'_>>,
        cross_overrides: &crate::overrides::CrossSectionOverrides,
        phi: &[f64],
        override_ledger: &mut Vec<serde_json::Value>,
    ) {
        if let Some(view) = override_view {
            // the base spectrum is checked below, once it is known that a step irradiates with it
            for entry in &cross_overrides.entries {
                let (before, after) = view.before_after(entry, phi);
                override_ledger.push(serde_json::json!({
                    "nuclide": entry.nuclide,
                    "kind": entry.kind,
                    "mt": entry.mt,
                    "value": entry.value,
                    "library_rows": entry.rows,
                    "base_spectrum_collapsed_barns_before": before,
                    "base_spectrum_collapsed_barns_after": after,
                }));
            }
        }
    }
}
