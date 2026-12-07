//! Stage 17 of a run: the P23 damage plan: coverage fixed once the material and the damage table are both known; the per-step fold uses each step's target inventories (reservoir or evolved).
use super::*;

impl PreparedRun {
    /// Stage 17 of a run: the P23 damage plan: coverage fixed once the material and the damage table are both known; the per-step fold uses each step's target inventories (reservoir or evolved).
    pub(super) fn damage_plan(
        &self,
        lib: &ActivationLibrary,
        bulk_inv: &composition::IsotopeInventory,
        profiler: &mut RunProfiler,
    ) -> Result<Option<crate::damage::DamagePlan>, String> {
        let damage_plan = match &self.damage {
            Some(prepared) => {
                if prepared.table.boundaries_eV() != lib.boundaries_ev() {
                    return Err(
                        "damage table boundaries_eV do not match the activation library boundaries"
                            .into(),
                    );
                }
                Some(
                    prepared
                        .table
                        .plan_classified(
                            bulk_inv,
                            &prepared.options.displacement_energy_eV,
                            prepared.options.require_complete,
                        )
                        .map_err(|error| profiler.refuse(error))?,
                )
            }
            None => None,
        };
        Ok(damage_plan)
    }
}
