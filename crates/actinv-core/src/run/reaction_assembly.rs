//! Stage 3 of a run: the base spectrum's reaction triplets collapsed through the library (or its override view), with rate derivatives when uncertainty is requested; batched when the mesh supplies a cell collapse.
use super::*;

impl PreparedRun {
    /// Stage 3 of a run: the base spectrum's reaction triplets collapsed through the library (or its override view), with rate derivatives when uncertainty is requested; batched when the mesh supplies a cell collapse.
    pub(super) fn reaction_assembly(
        &self,
        collapse: &super::collapse_context::CollapseContext<'_>,
        phi: &[f64],
        cell_collapse: Option<CellCollapse<'_>>,
        led: &mut RateLedger,
    ) -> chain::ReactionAssembly {
        let super::collapse_context::CollapseContext {
            spec,
            lib,
            lib_targets,
            ch,
            override_view,
            shield_plan,
            effective_fission_yields,
            rate_scales,
            ..
        } = *collapse;
        let reaction_assembly = if spec.uncertainty.is_some() {
            chain::reaction_rates_with_derivatives(
                lib,
                lib_targets,
                phi,
                ch,
                effective_fission_yields,
                led,
                shield_plan.as_ref(),
                rate_scales.as_ref(),
                spec.options.gas,
            )
        } else {
            let batched = cell_collapse
                .filter(|cell| {
                    cell.phi.len() == phi.len()
                        && cell
                            .phi
                            .iter()
                            .zip(phi)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                })
                .map(|cell| BatchedView {
                    base: lib,
                    phi,
                    cell,
                });
            let triplets = match (&override_view, &batched) {
                (Some(view), _) => chain::reaction_rates(
                    view,
                    lib_targets,
                    phi,
                    ch,
                    effective_fission_yields,
                    led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
                (None, Some(view)) => chain::reaction_rates(
                    view,
                    lib_targets,
                    phi,
                    ch,
                    effective_fission_yields,
                    led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
                (None, None) => chain::reaction_rates(
                    lib,
                    lib_targets,
                    phi,
                    ch,
                    effective_fission_yields,
                    led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
            };
            chain::ReactionAssembly {
                yield_derivatives: Vec::new(),
                triplets,
                derivatives: Vec::new(),
            }
        };
        reaction_assembly
    }
}
