//! Gas support in the decay network: light-state stand-ins and alpha/proton decay edges into He4 and H1.
use super::*;
use crate::gas;
use actinv_data::decay::Nuclide;

/// P92 gas: ensures the chain contains the five light ground states (H1, H2, H3, He3, He4),
/// appending a stable stand-in (lambda = 0, no decay modes) for any absent from the decay
/// library used to build `chain`. A state already present (real decay data) is untouched.
/// No-op, byte-for-byte, when all five are already present (the common case for real decay
/// libraries). Returns the (possibly augmented) chain and the ZA of any stand-ins inserted.
///
/// New states are appended after the existing nuclide rows, and `leak`/`unit` are renumbered
/// to stay last; every existing triplet referencing the old `leak`/`unit` index is remapped to
/// the new one. This never reorders or renumbers an existing nuclide row, so callers that do
/// not enable gas never call this and see byte-identical chains (G3).
pub fn ensure_light_states(chain: Chain) -> (Chain, Vec<(i32, i32)>) {
    let missing: Vec<(i32, i32)> = gas::LIGHT_STATES
        .iter()
        .copied()
        .filter(|za| !chain.index.contains_key(za))
        .collect();
    if missing.is_empty() {
        return (chain, missing);
    }
    let Chain {
        mut index,
        mut keys,
        mut lambda,
        mut decay,
        leak: old_leak,
        unit: old_unit,
        ledger,
        ..
    } = chain;
    let old_n_nuc = keys.len();
    let new_leak = old_n_nuc + missing.len();
    let new_unit = new_leak + 1;
    let remap = |i: usize| -> usize {
        if i == old_leak {
            new_leak
        } else if i == old_unit {
            new_unit
        } else {
            i
        }
    };
    for t in decay.iter_mut() {
        t.0 = remap(t.0);
        t.1 = remap(t.1);
    }
    for (offset, za) in missing.iter().enumerate() {
        let idx = old_n_nuc + offset;
        index.insert(*za, idx);
        keys.push(*za);
        lambda.push(0.0); // stable stand-in: no decay library entry for this ZA
    }
    let n = new_unit + 1;
    (
        Chain {
            index,
            keys,
            lambda,
            decay,
            leak: new_leak,
            unit: new_unit,
            n,
            ledger,
        },
        missing,
    )
}

/// P92 gas: for every decaying nuclide's mode, adds `branching * lambda` into He4 for each RTYP
/// digit 4 (alpha emission) and into H1 for each digit 7 (proton emission), mirroring the same
/// per-mode branching normalization `build` applies to its own daughter edges (excess branching
/// sums are rescaled to 1; a shortfall is left as-is — its remainder already leaks in `build`'s
/// own edges). Multi-digit RTYP contributes once per matching digit (e.g. 4.4 gives two alphas).
/// No-op if He4 or H1 is absent from `chain.index` (gas is disabled, or `ensure_light_states`
/// was not called first).
pub fn add_gas_decay_edges(nuclides: &HashMap<(i32, i32), Nuclide>, chain: &mut Chain) {
    let (Some(&he4), Some(&h1)) = (chain.index.get(&gas::HE4), chain.index.get(&gas::H1)) else {
        return;
    };
    let mut extra: Vec<(usize, usize, f64)> = Vec::new();
    for (k, key) in chain.keys.iter().enumerate() {
        let nu = match nuclides.get(key) {
            Some(nu) => nu,
            None => continue,
        };
        let l = nu.lambda();
        if l == 0.0 {
            continue;
        }
        let assigned = nu
            .modes
            .iter()
            .map(|md| md.br)
            .filter(|br| *br > 0.0)
            .fold(0.0, |sum, br| sum + br);
        let scale = if (assigned - 1.0).abs() > BRANCHING_TOLERANCE && assigned > 1.0 {
            1.0 / assigned
        } else {
            1.0
        };
        for md in &nu.modes {
            if md.br <= 0.0 {
                continue;
            }
            let rate = l * md.br * scale;
            if rate == 0.0 {
                continue;
            }
            for d in rtyp_digits(md.rtyp) {
                match d {
                    4 => extra.push((he4, k, rate)),
                    7 => extra.push((h1, k, rate)),
                    _ => {}
                }
            }
        }
    }
    chain.decay.extend(extra);
}
