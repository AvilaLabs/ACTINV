//! Reaction-rate assembly over the activation library: collapsed rates, fission routing, gas ejectiles.
use super::*;
use crate::gas;
use crate::quantity::{CrossSectionBarns, ParticleFlux, RatePerBarnSecond};
use actinv_data::fission::EffectiveYields;
use actinv_data::library::ReactionLibrary;

/// Reaction rates per atom (1/s) for every library target under a group flux, as triplets over the chain's indices.
/// `lib_targets[i]` is the (ZA, LISO) of library target index i.
#[allow(clippy::too_many_arguments)]
pub fn reaction_rates<L: ReactionLibrary + ?Sized>(
    lib: &L,
    lib_targets: &[(i32, i32)],
    phi: &[f64],
    chain: &Chain,
    fission_yields: &HashMap<(i32, i32), EffectiveYields>,
    led: &mut RateLedger,
    shield: Option<&crate::shielding::ShieldPlan>,
    rate_scale: Option<&HashMap<usize, f64>>,
    gas: bool,
) -> Vec<(usize, usize, f64)> {
    assemble_reaction_rates(
        lib,
        lib_targets,
        phi,
        chain,
        fission_yields,
        led,
        false,
        shield,
        rate_scale,
        gas,
    )
    .triplets
}

/// Reaction-rate assembly plus the exact matrix contribution of every activation-library row.
#[allow(clippy::too_many_arguments)]
pub fn reaction_rates_with_derivatives<L: ReactionLibrary + ?Sized>(
    lib: &L,
    lib_targets: &[(i32, i32)],
    phi: &[f64],
    chain: &Chain,
    fission_yields: &HashMap<(i32, i32), EffectiveYields>,
    led: &mut RateLedger,
    shield: Option<&crate::shielding::ShieldPlan>,
    rate_scale: Option<&HashMap<usize, f64>>,
    gas: bool,
) -> ReactionAssembly {
    assemble_reaction_rates(
        lib,
        lib_targets,
        phi,
        chain,
        fission_yields,
        led,
        true,
        shield,
        rate_scale,
        gas,
    )
}

/// P92 gas: for a product row's own rate, either add `mult * rate` triplets (and matching
/// derivatives) into the light-nuclide rows the row's MT emits, or — if the MT has no
/// ejectile-table entry — book the rate to the ledger's `gas.uncovered`, keyed by MT. Called
/// once per product row (the loss row and, within the fission branch, the fission row itself
/// are not product rows and never reach this function), so a reaction sharing several product
/// rows (isomer branches) is still counted once per row, exactly as its own rate already is.
#[allow(clippy::too_many_arguments)]
fn add_gas_ejectiles(
    chain: &Chain,
    mt: i32,
    col: usize,
    rate: f64,
    rate_per_barn_s: f64,
    library_row: usize,
    trip: &mut Vec<(usize, usize, f64)>,
    derivatives: &mut Option<Vec<ReactionDerivative>>,
    led: &mut RateLedger,
) {
    if rate == 0.0 {
        return;
    }
    match gas::table(mt) {
        Some(ejectiles) => {
            for (za, mult) in ejectiles.gas_products() {
                if mult == 0 {
                    continue;
                }
                if let Some(&row) = chain.index.get(&za) {
                    let value = f64::from(mult) * rate;
                    if value != 0.0 {
                        trip.push((row, col, value));
                    }
                    if let Some(derivatives) = derivatives.as_mut() {
                        derivatives.push(ReactionDerivative {
                            library_row,
                            row,
                            column: col,
                            per_barn_s: f64::from(mult) * rate_per_barn_s,
                        });
                    }
                }
            }
        }
        None => {
            *led.gas_uncovered.entry(mt.to_string()).or_insert(0.0) += rate;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn assemble_reaction_rates<L: ReactionLibrary + ?Sized>(
    lib: &L,
    lib_targets: &[(i32, i32)],
    phi: &[f64],
    chain: &Chain,
    fission_yields: &HashMap<(i32, i32), EffectiveYields>,
    led: &mut RateLedger,
    include_derivatives: bool,
    shield: Option<&crate::shielding::ShieldPlan>,
    rate_scale: Option<&HashMap<usize, f64>>,
    gas: bool,
) -> ReactionAssembly {
    let mut trip: Vec<(usize, usize, f64)> = Vec::new();
    let mut derivatives = include_derivatives.then(Vec::new);
    let mut yield_derivatives = include_derivatives.then(Vec::new);
    let mut seen_absent: std::collections::HashSet<(i32, i32)> = Default::default();
    let rate_per_barn = RatePerBarnSecond::from_particle_flux(ParticleFlux::sum_groups(phi));
    let rate_per_barn_s = rate_per_barn.get();
    let (flux_denominator, first_flux_group, last_flux_group) =
        actinv_data::library::flux_window(phi, lib.group_count());
    for (i, r) in lib.rows().iter().enumerate() {
        let shielded_target = lib_targets.get(r.target).copied();
        let scale = shield.and_then(|plan| {
            shielded_target.and_then(|(za, liso)| plan.row_scales(za, liso, r.mt))
        });
        let collapsed = match scale {
            Some(scales) => lib.collapse_row_scaled(
                i,
                phi,
                flux_denominator,
                first_flux_group,
                last_flux_group,
                &|group| scales.get(&group).copied().unwrap_or(1.0),
            ),
            None => lib.collapse_row(i, phi, flux_denominator, first_flux_group, last_flux_group),
        };
        let mut rate = (CrossSectionBarns::from_collapsed_kernel(collapsed) * rate_per_barn).get();
        if let Some(factor) = rate_scale.and_then(|m| m.get(&i)) {
            rate *= factor;
        }
        if rate == 0.0 && rate_per_barn_s == 0.0 {
            continue;
        }
        let tgt = match lib_targets.get(r.target) {
            Some(t) => *t,
            None => continue,
        };
        let col = match chain.index.get(&tgt) {
            Some(&c) => c,
            None => {
                if seen_absent.insert(tgt) {
                    led.targets_absent_from_decay_lib.push(tgt);
                }
                continue;
            }
        };
        if r.zap == -1 {
            if rate != 0.0 {
                trip.push((col, col, -rate));
                if led
                    .record_loss_columns
                    .as_ref()
                    .is_some_and(|columns| columns.contains(&col))
                {
                    led.loss_rates.push(LossRate {
                        column: col,
                        library_row: i,
                        mt: r.mt,
                        rate_per_s: rate,
                    });
                }
            }
            if let Some(derivatives) = derivatives.as_mut() {
                derivatives.push(ReactionDerivative {
                    library_row: i,
                    row: col,
                    column: col,
                    per_barn_s: -rate_per_barn_s,
                });
            }
            continue;
        } // loss term
        if r.mt == 18 && r.zap == 0 {
            if rate != 0.0 {
                *led.fission_rate_per_atom.entry(col).or_insert(0.0) += rate;
            }
            // Ternary-fission gas is not modelled: fission is always uncovered.
            if gas {
                add_gas_ejectiles(
                    chain,
                    r.mt,
                    col,
                    rate,
                    rate_per_barn_s,
                    i,
                    &mut trip,
                    &mut derivatives,
                    led,
                );
            }
            let parent = format!("{}_{}", tgt.0, tgt.1);
            if let Some(yields) = fission_yields.get(&tgt) {
                let mut mapped_yield_sum = 0.0;
                let mut leakage_yield_sum = 0.0;
                for (&product, &yield_value) in &yields.products {
                    if yield_value == 0.0 {
                        continue;
                    }
                    let product_rate = yield_value * rate;
                    match chain.index.get(&product) {
                        Some(&row) => {
                            mapped_yield_sum += yield_value;
                            if product_rate != 0.0 {
                                trip.push((row, col, product_rate));
                            }
                            if let Some(derivatives) = derivatives.as_mut() {
                                derivatives.push(ReactionDerivative {
                                    library_row: i,
                                    row,
                                    column: col,
                                    per_barn_s: yield_value * rate_per_barn_s,
                                });
                            }
                            if let Some(yield_derivatives) = yield_derivatives.as_mut() {
                                if product_rate != 0.0 {
                                    yield_derivatives.push(YieldDerivative {
                                        parent: tgt,
                                        product,
                                        row,
                                        column: col,
                                        per_yield_s: rate,
                                    });
                                }
                            }
                        }
                        None => {
                            leakage_yield_sum += yield_value;
                            if product_rate != 0.0 {
                                trip.push((chain.leak, col, product_rate));
                                led.fission_product_leakage.push(FissionProductLeakage {
                                    parent: parent.clone(),
                                    product: format!("{}_{}", product.0, product.1),
                                    yield_value,
                                    production_rate_per_parent_s: product_rate,
                                });
                            }
                            if let Some(derivatives) = derivatives.as_mut() {
                                derivatives.push(ReactionDerivative {
                                    library_row: i,
                                    row: chain.leak,
                                    column: col,
                                    per_barn_s: yield_value * rate_per_barn_s,
                                });
                            }
                            if let Some(yield_derivatives) = yield_derivatives.as_mut() {
                                if product_rate != 0.0 {
                                    yield_derivatives.push(YieldDerivative {
                                        parent: tgt,
                                        product,
                                        row: chain.leak,
                                        column: col,
                                        per_yield_s: rate,
                                    });
                                }
                            }
                        }
                    }
                }
                if rate != 0.0 {
                    led.fission_balance.insert(
                        parent,
                        FissionBalance {
                            fission_rate_per_parent_s: rate,
                            raw_yield_sum: yields.sum,
                            mapped_yield_sum,
                            leakage_yield_sum,
                        },
                    );
                }
            } else {
                if rate != 0.0 {
                    if led.fission_unselected_parents.contains(&tgt) {
                        *led.fission_unselected.entry(parent).or_insert(0.0) += rate;
                    } else {
                        *led.fission_no_yields.entry(parent).or_insert(0.0) += rate;
                    }
                    trip.push((chain.leak, col, rate));
                }
                if let Some(derivatives) = derivatives.as_mut() {
                    derivatives.push(ReactionDerivative {
                        library_row: i,
                        row: chain.leak,
                        column: col,
                        per_barn_s: rate_per_barn_s,
                    });
                }
            }
            continue;
        }
        if r.lmf == -2 {
            // builder could not map the product; the reaction still happened, so gas ejectiles
            // (if the MT is covered) are still added even though the residual itself leaks.
            if rate != 0.0 {
                *led.products_unmapped
                    .entry(format!("{}_{}_MT{}", tgt.0, tgt.1, r.mt))
                    .or_insert(0.0) += rate;
                trip.push((chain.leak, col, rate));
            }
            if let Some(derivatives) = derivatives.as_mut() {
                derivatives.push(ReactionDerivative {
                    library_row: i,
                    row: chain.leak,
                    column: col,
                    per_barn_s: rate_per_barn_s,
                });
            }
            if gas {
                add_gas_ejectiles(
                    chain,
                    r.mt,
                    col,
                    rate,
                    rate_per_barn_s,
                    i,
                    &mut trip,
                    &mut derivatives,
                    led,
                );
            }
            continue;
        }
        let row = match chain.index.get(&(r.zap, r.lfs)) {
            Some(&j) => j,
            None => match chain.index.get(&(r.zap, 0)) {
                Some(&j) => {
                    if r.lfs != 0 && rate != 0.0 {
                        *led.isomer_fell_back_to_ground
                            .entry(format!("{}_m{}", r.zap, r.lfs))
                            .or_insert(0.0) += rate;
                    }
                    j
                }
                None => {
                    if rate != 0.0 {
                        *led.products_no_decay_data
                            .entry(format!("{}_{}", r.zap, r.lfs))
                            .or_insert(0.0) += rate;
                    }
                    chain.leak
                }
            },
        };
        if rate != 0.0 {
            trip.push((row, col, rate));
        }
        if let Some(derivatives) = derivatives.as_mut() {
            derivatives.push(ReactionDerivative {
                library_row: i,
                row,
                column: col,
                per_barn_s: rate_per_barn_s,
            });
        }
        // A normal product row, including one whose product fell back to chain.leak above,
        // still adds gas ejectiles: the reaction happened regardless of where its residual went.
        if gas {
            add_gas_ejectiles(
                chain,
                r.mt,
                col,
                rate,
                rate_per_barn_s,
                i,
                &mut trip,
                &mut derivatives,
                led,
            );
        }
    }
    ReactionAssembly {
        triplets: trip,
        derivatives: derivatives.unwrap_or_default(),
        yield_derivatives: yield_derivatives.unwrap_or_default(),
    }
}
