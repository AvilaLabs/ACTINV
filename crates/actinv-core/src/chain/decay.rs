//! Building the decay network: RTYP digit steps, branching normalization and spontaneous-fission routing.
use super::*;
use actinv_data::decay::Nuclide;

/// Elementary decay steps by ENDF RTYP digit: (dZ, dA).
pub fn step_of(d: u32) -> Option<(i32, i32)> {
    match d {
        1 => Some((1, 0)),
        2 => Some((-1, 0)),
        3 => Some((0, 0)),
        4 => Some((-2, -4)),
        5 => Some((0, -1)),
        7 => Some((-1, -1)),
        _ => None,
    }
}

/// RTYP is a decimal chain of elementary modes: 1.5 means beta- then neutron emission.
pub fn rtyp_digits(rtyp: f64) -> Vec<u32> {
    let s = format!("{rtyp:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.chars()
        .filter(|c| c.is_ascii_digit())
        .map(|c| c.to_digit(10).unwrap())
        .collect()
}

/// Build the decay network. Index order is (ZA, LISO) ascending, matching controls/chain.py.
pub fn build(nuclides: &HashMap<(i32, i32), Nuclide>) -> Chain {
    build_with_spontaneous(nuclides, None)
}

/// `build` with optional spontaneous-fission yields. A state's spontaneous-fission branch
/// (RTYP digit 6) with yield data feeds its products at lambda * branching * yield; any other
/// spontaneous-fission branch is booked to leakage, as `build` always did. `None` is `build`.
pub fn build_with_spontaneous(
    nuclides: &HashMap<(i32, i32), Nuclide>,
    sf_yields: Option<&SpontaneousYields>,
) -> Chain {
    let mut keys: Vec<(i32, i32)> = nuclides.keys().copied().collect();
    keys.sort();
    let index: HashMap<(i32, i32), usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let n_nuc = keys.len();
    let (leak, unit) = (n_nuc, n_nuc + 1);
    let n = n_nuc + 2;
    let mut lambda = vec![0.0; n_nuc];
    let mut trip: Vec<(usize, usize, f64)> = Vec::with_capacity(4 * n_nuc);
    let mut led = ChainLedger::default();
    for (k, key) in keys.iter().enumerate() {
        let nu = &nuclides[key];
        let l = nu.lambda();
        lambda[k] = l;
        if l == 0.0 {
            continue;
        }
        trip.push((k, k, -l));
        // Branches must carry exactly the loss on the diagonal, or atoms silently vanish or appear.
        // Folded from +0.0: `sum` starts at -0.0, which a state with no modes would print as.
        let assigned = nu
            .modes
            .iter()
            .map(|md| md.br)
            .filter(|br| *br > 0.0)
            .fold(0.0, |sum, br| sum + br);
        let mut scale = 1.0;
        if (assigned - 1.0).abs() > BRANCHING_TOLERANCE {
            led.branching_sums.push((*key, assigned));
            if assigned < 1.0 {
                trip.push((leak, k, l * (1.0 - assigned)));
            } else {
                scale = 1.0 / assigned;
            }
        }
        let (z, a) = (nu.za / 1000, nu.za % 1000);
        for md in &nu.modes {
            if md.br <= 0.0 {
                continue;
            }
            let rate = l * md.br * scale;
            let digits = rtyp_digits(md.rtyp);
            // RTYP 6 alone is spontaneous fission; a 6 after another transition (2.6, beta-delayed fission)
            // fissions the daughter, not the parent, and is an unmodelled mode booked to leakage.
            let spontaneous = digits.as_slice() == [6];
            let (mut zz, mut aa) = (z, a);
            let mut bad = false;
            let mut sf_products: Option<&BTreeMap<(i32, i32), f64>> = None;
            for d in digits {
                if d == 6 && spontaneous {
                    // Spontaneous fission. Only a branch that is the whole mode has yields to route.
                    led.sf_decay.push((k, rate));
                    sf_products = sf_yields.and_then(|yields| yields.get(key));
                    if sf_products.is_none() {
                        led.sf_branches += 1;
                        if sf_yields.is_some() {
                            led.sf_uncovered.push(*key);
                        }
                    }
                    bad = true;
                    break;
                }
                match step_of(d) {
                    Some((dz, da)) => {
                        zz += dz;
                        aa += da;
                    }
                    None => {
                        led.unknown_modes += 1;
                        bad = true;
                        break;
                    }
                }
            }
            if let Some(products) = sf_products {
                led.sf_routed.push(*key);
                for (&product, &yield_value) in products {
                    let product_rate = rate * yield_value;
                    if product_rate == 0.0 {
                        continue;
                    }
                    match index.get(&product) {
                        Some(&row) => trip.push((row, k, product_rate)),
                        None => {
                            trip.push((leak, k, product_rate));
                            led.sf_product_leakage.push(SpontaneousProductLeakage {
                                parent: format!("{}_{}", key.0, key.1),
                                product: format!("{}_{}", product.0, product.1),
                                yield_value,
                                production_rate_per_parent_s: product_rate,
                            });
                        }
                    }
                }
                continue;
            }
            if bad {
                trip.push((leak, k, rate));
                continue;
            }
            let want = (zz * 1000 + aa, md.rfs.round() as i32);
            let j = index.get(&want).or_else(|| index.get(&(zz * 1000 + aa, 0)));
            match j {
                // An isomeric transition to an absent level falls back to the ground state; from the
                // ground state that is the parent itself, which is no decay at all.
                Some(&j) if j != k => trip.push((j, k, rate)),
                _ => {
                    led.daughters_missing.push((want.0, want.1, rate));
                    trip.push((leak, k, rate));
                }
            }
        }
    }
    Chain {
        index,
        keys,
        lambda,
        decay: trip,
        leak,
        unit,
        n,
        ledger: led,
    }
}
