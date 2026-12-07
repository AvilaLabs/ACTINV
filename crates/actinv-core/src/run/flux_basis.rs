//! Stage 19 of a run: the flux channel's input-group basis (P93), resolved once whatever else `uncertainty.channels` requests.
use super::*;

impl PreparedRun {
    /// Stage 19 of a run: the flux channel's input-group basis (P93), resolved once whatever else `uncertainty.channels` requests.
    pub(super) fn flux_basis(
        &self,
        spec: &Spec,
        lib: &ActivationLibrary,
        flux_origin: &Option<MeshFluxOrigin<'_>>,
    ) -> Result<FluxBasis, String> {
        // A mesh cell's pre-rebin source groups (`flux_origin`) take priority when present; a plain
        // spec's declared spectrum is the basis otherwise.
        let flux_channel_requested = spec
            .uncertainty
            .as_ref()
            .is_some_and(|options| options.channels.iter().any(|name| name == "flux"));
        let flux_group_weights: Option<Vec<Vec<(usize, f64)>>> =
            match (flux_channel_requested, flux_origin) {
                (true, Some(origin)) => Some(crate::flux::group_rebin_weights(
                    origin.source_boundaries_eV,
                    lib.boundaries_ev(),
                )?),
                _ => None,
            };
        let flux_relative_error: Option<Vec<f64>> = if flux_channel_requested {
            Some(resolve_flux_relative_error(
                &spec.spectrum,
                flux_origin.as_ref(),
            )?)
        } else {
            None
        };
        Ok(FluxBasis {
            flux_channel_requested,
            flux_group_weights,
            flux_relative_error,
        })
    }
}

/// What `flux_basis` hands to the rest of the run.
pub(super) struct FluxBasis {
    pub(super) flux_channel_requested: bool,
    pub(super) flux_group_weights: Option<Vec<Vec<(usize, f64)>>>,
    pub(super) flux_relative_error: Option<Vec<f64>>,
}
