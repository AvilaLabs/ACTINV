//! P58 per-step pathway shares by isomer product; None unless isomer shares were requested.
use super::*;

impl PreparedRun {
    /// P58 per-step pathway shares by isomer product; None unless isomer shares were requested.
    pub(super) fn isomer_pathway_shares(
        &self,
        steps: &[StepOut],
        pathways: &[BTreeMap<String, Vec<Pathway>>],
        mode: &str,
        has_step_library: bool,
        pathways_suppressed: bool,
        isomer_requested: bool,
    ) -> Option<Vec<IsomerPathwayShare>> {
        isomer_requested.then(|| {
            let reason = if mode != "trace" {
                "pathway attribution requires trace mode"
            } else if pathways_suppressed && has_step_library {
                "pathway attribution suppressed for schedules that switch activation library"
            } else if pathways_suppressed {
                "pathway attribution suppressed for feed/removal schedules"
            } else {
                "no pathway attribution emitted for this step"
            };
            steps
                .iter()
                .enumerate()
                .map(|(si, _)| match pathways.get(si) {
                    Some(per) if !per.is_empty() => {
                        let mut iso_total = 0.0;
                        let mut all_total = 0.0;
                        let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
                        for chains in per.values() {
                            for p in chains {
                                all_total += p.atoms_per_g;
                                if is_isomer_name(&p.first_product) {
                                    iso_total += p.atoms_per_g;
                                    *by_product.entry(p.first_product.clone()).or_default() +=
                                        p.atoms_per_g;
                                }
                            }
                        }
                        let mut top: Vec<(String, f64)> = by_product.into_iter().collect();
                        top.sort_by(|a, b| b.1.total_cmp(&a.1));
                        top.truncate(10);
                        IsomerPathwayShare {
                            status: "emitted",
                            reason: None,
                            atoms_through_isomer_products_per_g: Some(iso_total),
                            share: (all_total > 0.0).then_some(iso_total / all_total),
                            top_isomer_products: top
                                .into_iter()
                                .map(|(first_product, atoms_per_g)| IsomerPathwayProduct {
                                    first_product,
                                    atoms_per_g,
                                    share_of_isomer_flow: if iso_total > 0.0 {
                                        atoms_per_g / iso_total
                                    } else {
                                        0.0
                                    },
                                })
                                .collect(),
                        }
                    }
                    _ => IsomerPathwayShare {
                        status: "unavailable",
                        reason: Some(reason),
                        atoms_through_isomer_products_per_g: None,
                        share: None,
                        top_isomer_products: Vec::new(),
                    },
                })
                .collect::<Vec<_>>()
        })
    }
}
