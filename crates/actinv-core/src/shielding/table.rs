//! The Bondarenko table: wire format, parsing and the finite-dilution plan built from it.

use super::{name_of, GroupScales, PreparedNuclide, ShieldPlan, CHANNELS};
use crate::run::RunError;
use actinv_data::composition::{self, MaterialKey};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const TABLE_FORMAT: &str = "actinv-shield-table-1";

// The wire structs pin `actinv-shield-table-1` strictly; fields the runtime
// does not fold still must parse, so dead_code is allowed on them.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct WireGroup {
    group: usize,
    overlap_fraction: f64,
    /// D6e: resolved-range coverage inside `overlap_fraction`; informational.
    #[serde(default)]
    resolved_overlap_fraction: Option<f64>,
    sigma_p_b: f64,
    infinite_dilution_b: Vec<f64>,
    factors: BTreeMap<String, Vec<Vec<f64>>>,
    shielded_b: BTreeMap<String, Vec<Vec<f64>>>,
    #[serde(default)]
    background_b: Option<Vec<f64>>,
    #[serde(default)]
    weight_mean: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    group_unshielded_b: Option<Vec<f64>>,
    #[serde(default)]
    group_shielded_b: Option<BTreeMap<String, Vec<Vec<f64>>>>,
    /// Full-group Bondarenko factor per channel; when present it is the
    /// applied scale, superseding the flat `(1-c)+c*f` lethargy blend.
    #[serde(default)]
    group_factors: Option<BTreeMap<String, Vec<Vec<f64>>>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct WireNuclide {
    za: i32,
    liso: i32,
    unresolved_ranges_ev: Vec<Vec<f64>>,
    /// D6e: resolved-resonance ranges folded pointwise into group_factors.
    #[serde(default)]
    resolved_ranges_ev: Option<Vec<Vec<f64>>>,
    groups: Vec<WireGroup>,
    #[serde(default)]
    nodes: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct TableWire {
    format: String,
    generator: String,
    source: serde_json::Value,
    method: serde_json::Value,
    sigma0_b: Vec<f64>,
    temperatures_K: Vec<f64>,
    group_structure: serde_json::Value,
    files: Vec<serde_json::Value>,
    uncovered: Vec<String>,
    nuclides: BTreeMap<String, WireNuclide>,
}

/// A validated self-shielding table: sigma-0 and temperature grids, group boundaries in eV, files,
/// uncovered nuclides, and per-nuclide data.
#[derive(Debug)]
#[allow(dead_code)]
pub struct PreparedShieldTable {
    sigma0_b: Vec<f64>,
    temperatures_K: Vec<f64>,
    boundaries_eV: Vec<f64>,
    files: Vec<serde_json::Value>,
    uncovered_declared: Vec<String>,
    nuclides: BTreeMap<(i32, i32), WireNuclide>,
    /// nuclide -> overlap-weighted mean sigma_p over covered groups.
    sigma_p_mean: BTreeMap<(i32, i32), f64>,
}

/// Analytic potential-scattering estimate `4*pi*a^2 * ((A+1)/A)^2` in barns for a nuclide of atomic number `za`
/// (A from the ZA's last three digits), with `a = 0.123*A^(1/3) + 0.08` the ENDF channel radius PURR uses when
/// NAPS=0. That radius is in units of 1e-12 cm, so `a^2` is already in barns (about 4 b for Fe-56).
pub(super) fn analytic_sigma_p_b(za: i32) -> f64 {
    let a_mass = f64::from((za % 1000).max(1));
    let radius = 0.123 * a_mass.cbrt() + 0.08;
    let lab = (a_mass + 1.0) / a_mass;
    4.0 * std::f64::consts::PI * radius * radius * lab * lab
}

impl PreparedShieldTable {
    /// Parses a self-shielding table from JSON, returning the reason when the text breaks.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let table: TableWire =
            serde_json::from_str(text).map_err(|error| format!("shield table: {error}"))?;
        if table.format != TABLE_FORMAT {
            return Err(format!(
                "unsupported shield table format '{}'",
                table.format
            ));
        }
        if table.sigma0_b.len() < 2 || !table.sigma0_b.windows(2).all(|w| w[0] > w[1] && w[1] > 0.0)
        {
            return Err("shield table sigma0_b must be strictly descending positive".into());
        }
        if table.temperatures_K.len() < 2
            || !table
                .temperatures_K
                .windows(2)
                .all(|w| w[1] > w[0] && w[0] > 0.0)
        {
            return Err("shield table temperatures_K must be strictly ascending positive".into());
        }
        let boundaries_eV = table
            .group_structure
            .get("boundaries_eV")
            .and_then(|v| v.as_array())
            .ok_or("shield table group_structure lacks boundaries_eV")?
            .iter()
            .map(|v| {
                v.as_f64()
                    .ok_or("shield table group boundary is not numeric")
            })
            .collect::<Result<Vec<_>, _>>()?;
        if boundaries_eV.len() < 2
            || boundaries_eV.iter().any(|v| !v.is_finite() || *v <= 0.0)
            || boundaries_eV.windows(2).any(|w| w[1] <= w[0])
        {
            return Err(
                "shield table boundaries_eV must be positive and strictly ascending".into(),
            );
        }
        let nsig = table.sigma0_b.len();
        let ntemp = table.temperatures_K.len();
        let mut nuclides = BTreeMap::new();
        let mut sigma_p_mean = BTreeMap::new();
        for (raw, nuc) in &table.nuclides {
            let key = match composition::material_key(raw)
                .map_err(|error| format!("shield table nuclide '{raw}': {error}"))?
            {
                MaterialKey::Nuclide { za, liso, .. } => (za, liso),
                MaterialKey::Element(_) => {
                    return Err(format!(
                        "shield table nuclide '{raw}' is elemental; expected a nuclide"
                    ));
                }
            };
            if *raw != name_of(key.0, key.1) {
                return Err(format!(
                    "shield table nuclide '{raw}' is not canonical; use '{}'",
                    name_of(key.0, key.1)
                ));
            }
            if nuc.za != key.0 || nuc.liso != key.1 {
                return Err(format!("shield table nuclide '{raw}' za/liso mismatch"));
            }
            let mut sp_num = 0.0;
            let mut sp_den = 0.0;
            for g in &nuc.groups {
                if !(0.0..=1.0).contains(&g.overlap_fraction) {
                    return Err(format!(
                        "shield table nuclide '{raw}' group {} overlap_fraction out of [0,1]",
                        g.group
                    ));
                }
                if g.infinite_dilution_b.len() != 4 {
                    return Err(format!(
                        "shield table nuclide '{raw}' group {} needs 4 infinite_dilution_b",
                        g.group
                    ));
                }
                for channel in CHANNELS {
                    let rows = g.factors.get(channel).ok_or_else(|| {
                        format!(
                            "shield table nuclide '{raw}' group {gi} lacks '{channel}' factors",
                            gi = g.group
                        )
                    })?;
                    let mut grids = vec![rows];
                    if let Some(gf) = &g.group_factors {
                        if let Some(rows) = gf.get(channel) {
                            grids.push(rows);
                        }
                    }
                    for rows in grids {
                        if rows.len() != nsig
                            || rows.iter().any(|r| r.len() != ntemp)
                            || rows.iter().flatten().any(|v| !v.is_finite() || *v < 0.0)
                        {
                            return Err(format!(
                                "shield table nuclide '{raw}' group {gi} '{channel}' factors are not {nsig}x{ntemp} finite nonnegative",
                                gi = g.group
                            ));
                        }
                    }
                }
                if g.sigma_p_b.is_finite() && g.sigma_p_b > 0.0 {
                    sp_num += g.sigma_p_b * g.overlap_fraction;
                    sp_den += g.overlap_fraction;
                }
            }
            if sp_den > 0.0 {
                sigma_p_mean.insert(key, sp_num / sp_den);
            }
            nuclides.insert(key, nuc.clone());
        }
        Ok(Self {
            sigma0_b: table.sigma0_b,
            temperatures_K: table.temperatures_K,
            boundaries_eV,
            files: table.files,
            uncovered_declared: table.uncovered,
            nuclides,
            sigma_p_mean,
        })
    }

    /// The table's group boundaries in eV.
    pub fn boundaries_eV(&self) -> &[f64] {
        &self.boundaries_eV
    }

    /// Potential-scattering cross section for a composition nuclide: the
    /// table's overlap-weighted mean when covered, else the analytic estimate
    /// `4*pi*(0.123*A^(1/3)+0.08 fm)^2 * ((A+1)/A)^2` in barns — the same
    /// channel-radius formula PURR uses when NAPS=0. Returns (sigma_p,
    /// estimated).
    fn sigma_p(&self, za: i32, liso: i32) -> (f64, bool) {
        if let Some(&sp) = self.sigma_p_mean.get(&(za, liso)) {
            return (sp, false);
        }
        (analytic_sigma_p_b(za), true)
    }

    /// Bilinear interpolation in (ln sigma0, sqrt T), clamped at the grid
    /// ends. `values` is the [sigma0][temperature] factor matrix.
    fn factor_at(&self, values: &[Vec<f64>], sigma0: f64, temperature_K: f64) -> f64 {
        let ln0 = sigma0.ln();
        let lns: Vec<f64> = self.sigma0_b.iter().map(|s| s.ln()).collect();
        let (si_lo, si_hi, sw) = if ln0 >= lns[0] {
            (0, 0, 0.0)
        } else if ln0 <= *lns.last().unwrap() {
            let last = lns.len() - 1;
            (last, last, 0.0)
        } else {
            // sigma0_b is strictly descending: `hi` is the first (smaller-sigma0)
            // entry at or below the query and `lo = hi - 1` its larger neighbour.
            let hi = lns.iter().position(|&l| l <= ln0).unwrap();
            if lns[hi] == ln0 {
                (hi, hi, 0.0)
            } else {
                let lo = hi - 1;
                // Weight toward `hi`: 0 at lns[lo], 1 at lns[hi].
                let w = (lns[lo] - ln0) / (lns[lo] - lns[hi]);
                (lo, hi, w)
            }
        };
        let st = temperature_K.sqrt();
        let ts: Vec<f64> = self.temperatures_K.iter().map(|t| t.sqrt()).collect();
        let (ti_lo, ti_hi, tw) = if st <= ts[0] {
            (0, 0, 0.0)
        } else if st >= *ts.last().unwrap() {
            let last = ts.len() - 1;
            (last, last, 0.0)
        } else {
            let hi = ts.iter().position(|&t| t >= st).unwrap();
            let lo = hi - 1;
            let w = (st - ts[lo]) / (ts[hi] - ts[lo]);
            (lo, hi, w)
        };
        let a = values[si_lo][ti_lo] + tw * (values[si_lo][ti_hi] - values[si_lo][ti_lo]);
        let b = values[si_hi][ti_lo] + tw * (values[si_hi][ti_hi] - values[si_hi][ti_lo]);
        a + sw * (b - a)
    }

    /// Build the per-run plan: coverage against the material composition,
    /// effective dilution per covered nuclide, and per-group per-channel
    /// scales s_g = (1-c_g) + c_g*f(sigma0_eff, T).
    pub fn plan(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        dilution: &str,
        sigma0_fixed_b: Option<f64>,
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, String> {
        self.plan_with_overrides(
            composition_atoms,
            dilution,
            sigma0_fixed_b,
            &BTreeMap::new(),
            temperature_K,
            require_complete,
        )
    }

    /// [`Self::plan`] with user dilution cross sections (FISPACT-II
    /// SSFDILUTION): `dilution_overrides[nuclide][group]` replaces the
    /// nuclide's computed (or fixed) sigma0 in that group only. Every named
    /// nuclide must be a covered material nuclide with table data in every
    /// named group.
    pub fn plan_with_overrides(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        dilution: &str,
        sigma0_fixed_b: Option<f64>,
        dilution_overrides: &BTreeMap<String, BTreeMap<usize, f64>>,
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, String> {
        self.plan_with_overrides_classified(
            composition_atoms,
            dilution,
            sigma0_fixed_b,
            dilution_overrides,
            temperature_K,
            require_complete,
        )
        .map_err(String::from)
    }

    /// [`Self::plan_with_overrides`] with the kind of a refusal kept: the `require_complete` coverage
    /// check is a `ContractGap`, every other error `Failed`.
    pub(crate) fn plan_with_overrides_classified(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        dilution: &str,
        sigma0_fixed_b: Option<f64>,
        dilution_overrides: &BTreeMap<String, BTreeMap<usize, f64>>,
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, RunError> {
        let mut covered = BTreeMap::new();
        let mut uncovered = Vec::new();
        let mut estimated = Vec::new();
        let mut sigma0_eff = BTreeMap::new();
        let mut applied: BTreeMap<String, BTreeMap<usize, [f64; 4]>> = BTreeMap::new();
        // sigma_p for every composition member (table mean or estimate).
        let mut estimated_set = BTreeSet::new();
        let sigma_p: BTreeMap<(i32, i32), f64> = composition_atoms
            .keys()
            .map(|&key| {
                let (sp, est) = self.sigma_p(key.0, key.1);
                if est {
                    estimated_set.insert(key);
                }
                (key, sp)
            })
            .collect();
        for key in estimated_set {
            estimated.push(name_of(key.0, key.1));
        }
        let grid_floor = *self.sigma0_b.last().unwrap();
        for &(za, liso) in composition_atoms.keys() {
            let Some(nuc) = self.nuclides.get(&(za, liso)) else {
                uncovered.push(name_of(za, liso));
                continue;
            };
            let ni = composition_atoms[&(za, liso)];
            let sigma0 = match dilution {
                "fixed" => sigma0_fixed_b.expect("fixed dilution is validated at spec parse"),
                _ => {
                    if ni <= 0.0 {
                        0.0
                    } else {
                        (composition_atoms
                            .iter()
                            .filter(|(&k, _)| k != (za, liso))
                            .map(|(k, &n)| n * sigma_p[k])
                            .sum::<f64>()
                            / ni)
                            .max(0.0)
                    }
                }
            };
            let name = name_of(za, liso);
            let nuclide_overrides = dilution_overrides.get(&name);
            let mut scales: [GroupScales; 4] = Default::default();
            let mut rows = BTreeMap::new();
            for g in &nuc.groups {
                let mut row = [0.0f64; 4];
                // SSFDILUTION: a user dilution for this group replaces the
                // nuclide's computed one.
                let group_sigma0 = nuclide_overrides
                    .and_then(|groups| groups.get(&g.group))
                    .copied()
                    .unwrap_or(sigma0);
                for (c, channel) in CHANNELS.iter().enumerate() {
                    let s0 = group_sigma0.clamp(grid_floor, f64::INFINITY);
                    // Prefer the full-group Bondarenko factor (probability-
                    // table weight over the covered segments plus the smooth
                    // background's own suppression); the flat lethargy blend
                    // remains the fallback for tables predating it.
                    let (f, scale) = if let Some(gf) =
                        g.group_factors.as_ref().and_then(|gf| gf.get(*channel))
                    {
                        let gfac = self.factor_at(gf, s0, temperature_K);
                        let seg = self.factor_at(&g.factors[*channel], s0, temperature_K);
                        (seg, gfac)
                    } else {
                        let f = self.factor_at(&g.factors[*channel], s0, temperature_K);
                        (f, (1.0 - g.overlap_fraction) + g.overlap_fraction * f)
                    };
                    row[c] = f;
                    scales[c].insert(g.group, scale);
                }
                rows.insert(g.group, row);
            }
            sigma0_eff.insert(name.clone(), sigma0);
            applied.insert(name, rows);
            covered.insert(
                (za, liso),
                PreparedNuclide {
                    sigma_p_b: sigma_p[&(za, liso)],
                    sigma0_eff_b: sigma0,
                    scales,
                },
            );
        }
        for (name, groups) in dilution_overrides {
            let Some(rows) = applied.get(name) else {
                return Err(format!(
                    "self_shielding.dilution_overrides names '{name}', which is not a table-covered material nuclide"
                )
                .into());
            };
            if let Some(group) = groups.keys().find(|group| !rows.contains_key(*group)) {
                return Err(format!(
                    "self_shielding.dilution_overrides for '{name}' names group {group}, which the table does not carry for that nuclide"
                )
                .into());
            }
        }
        if require_complete && !uncovered.is_empty() {
            return Err(RunError::ContractGap(format!(
                "self_shielding: material nuclides lack table coverage: {}",
                uncovered.join(", ")
            )));
        }
        Ok(ShieldPlan {
            covered,
            uncovered_targets: uncovered,
            sigma_p_estimated: estimated,
            dilution: dilution.into(),
            sigma0_fixed_b,
            sigma0_eff_b: sigma0_eff,
            applied,
            dilution_overrides: dilution_overrides.clone(),
            geometry: None,
            mixture: None,
        })
    }
}
