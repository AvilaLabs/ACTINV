//! Items and units, the class limits, group averages and the BTP item tests.

use std::collections::BTreeMap;

use actinv_core::waste::{
    evaluate_component, normalize_nuclide_key, Evaluation, NuclideProperties, RulePack, WasteClass,
    WasteGeometry, WasteType,
};
use actinv_core::waste_btp::{BtpData, ALPHA_TRU_KEY};

use super::spec::{BtpType, CANDIDATES};

/// One discrete item at one target step: whole-item activity in Bq per canonical nuclide.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub(super) id: String,
    pub(super) btp_type: BtpType,
    pub(super) volume_cm3: f64,
    pub(super) mass_g: f64,
    pub(super) acts: BTreeMap<String, f64>,
    pub(super) section_of: Option<String>,
}

/// What the BTP tests treat as one item: an item, or the pieces of a sectioned component merged into it.
#[derive(Clone, Debug)]
pub(super) struct Unit {
    pub(super) id: String,
    pub(super) volume_cm3: f64,
    pub(super) mass_g: f64,
    pub(super) acts: BTreeMap<String, f64>,
    /// ids of the merged pieces; empty for an ordinary item
    pub(super) pieces: Vec<String>,
}

impl Item {
    pub(super) fn unit(&self) -> Unit {
        Unit {
            id: self.id.clone(),
            volume_cm3: self.volume_cm3,
            mass_g: self.mass_g,
            acts: self.acts.clone(),
            pieces: Vec::new(),
        }
    }
}

pub(super) struct Ctx<'a> {
    pub(super) rules: &'a RulePack,
    pub(super) btp: &'a BtpData,
    pub(super) raw_properties: &'a BTreeMap<String, NuclideProperties>,
    /// the properties under canonical nuclide keys
    pub(super) properties: BTreeMap<String, NuclideProperties>,
}

impl<'a> Ctx<'a> {
    pub(super) fn new(
        rules: &'a RulePack,
        btp: &'a BtpData,
        raw_properties: &'a BTreeMap<String, NuclideProperties>,
    ) -> Result<Self, String> {
        let mut properties = BTreeMap::new();
        for (raw, value) in raw_properties {
            properties.insert(normalize_nuclide_key(raw)?, *value);
        }
        Ok(Self {
            rules,
            btp,
            raw_properties,
            properties,
        })
    }

    pub(super) fn evaluate(
        &self,
        waste_type: WasteType,
        volume_cm3: f64,
        mass_g: f64,
        acts: &BTreeMap<String, f64>,
    ) -> Result<Evaluation, String> {
        evaluate_component(
            self.rules,
            waste_type,
            WasteGeometry {
                mass_g,
                displaced_volume_cm3: volume_cm3,
            },
            acts,
            self.raw_properties,
        )
    }

    /// Member of the BTP Table 3 transuranic group: alpha-emitting, half-life above 5 years, not Pu-241 or Cm-242.
    pub(super) fn is_tru(&self, nuclide: &str) -> bool {
        nuclide != "Pu241"
            && nuclide != "Cm242"
            && self.properties.get(nuclide).is_some_and(|p| {
                p.z > 92 && p.alpha_emitting && p.half_life_s / self.rules.year_s > 5.0
            })
    }
}

pub(super) fn rank(class: WasteClass) -> u8 {
    match class {
        WasteClass::A => 0,
        WasteClass::B => 1,
        WasteClass::C => 2,
        WasteClass::AboveClassC => 3,
        WasteClass::Unknown => 4,
    }
}

/// The higher of two classes; `unknown` outranks everything.
pub(super) fn worst(a: WasteClass, b: WasteClass) -> WasteClass {
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

pub(super) fn totals<'a>(
    units: impl IntoIterator<Item = &'a Unit>,
) -> (f64, f64, BTreeMap<String, f64>) {
    let mut volume = 0.0;
    let mut mass = 0.0;
    let mut acts = BTreeMap::new();
    for unit in units {
        volume += unit.volume_cm3;
        mass += unit.mass_g;
        for (nuclide, bq) in &unit.acts {
            *acts.entry(nuclide.clone()).or_insert(0.0) += bq;
        }
    }
    (volume, mass, acts)
}

pub(super) fn total_activity(acts: &BTreeMap<String, f64>) -> f64 {
    acts.values().fold(0.0, |sum, bq| sum + bq)
}

/// Sum of fractions of the primary gammas against BTP Table 2 for a class index; nuclides without a limit are
/// skipped.
pub(super) fn table2_sum(btp: &BtpData, acts: &BTreeMap<String, f64>, class: usize) -> f64 {
    btp.primary_gammas().iter().fold(0.0, |sum, nuclide| {
        match btp.table2_limit_bq(nuclide, class) {
            Some(limit) => sum + acts.get(nuclide).copied().unwrap_or(0.0) / limit,
            None => sum,
        }
    })
}

/// BTP Table 3 for a class index: no nuclide, and not the transuranic group, exceeds its activity.
pub(super) fn table3_ok(ctx: &Ctx, acts: &BTreeMap<String, f64>, class: usize) -> bool {
    for (nuclide, columns) in ctx.btp.table3_nuclides() {
        if let Some(limit) = columns[class] {
            if acts.get(nuclide).copied().unwrap_or(0.0) > limit {
                return false;
            }
        }
    }
    if let Some(limit) = ctx.btp.table3_tru_limit_bq(class) {
        let tru = acts
            .iter()
            .filter(|(nuclide, _)| ctx.is_tru(nuclide))
            .fold(0.0, |sum, (_, bq)| sum + bq);
        if tru > limit {
            return false;
        }
    }
    true
}

/// One evaluator row of a nuclide with its limit for each candidate class.
pub(super) struct RowLimit {
    pub(super) concentration: f64,
    /// class limit for Class A, B and C in the row's unit; `None` is no limit
    pub(super) limits: [Option<f64>; 3],
}

pub(super) type Rows = BTreeMap<String, Vec<RowLimit>>;

/// The evaluator's rows by nuclide: CFR Table 1 rows carry 0.1 times the table value for Class A and B and the
/// table value for Class C, CFR Table 2 rows their three columns.
pub(super) fn rows_of(evaluation: &Evaluation) -> Rows {
    let mut rows: Rows = BTreeMap::new();
    for row in &evaluation.row_fractions {
        let list = rows.entry(row.nuclide.clone()).or_default();
        match row.table {
            1 => {
                let limits = match row.limit {
                    Some(value) => [Some(0.1 * value), Some(0.1 * value), Some(value)],
                    None => [None; 3],
                };
                list.push(RowLimit {
                    concentration: row.concentration,
                    limits,
                });
            }
            _ => {
                let column = usize::from(row.column.unwrap_or(1)).saturating_sub(1);
                if column == 0 {
                    list.push(RowLimit {
                        concentration: row.concentration,
                        limits: [row.limit, None, None],
                    });
                } else if let Some(last) = list.last_mut() {
                    last.limits[column.min(2)] = row.limit;
                }
            }
        }
    }
    rows
}

// ---------------------------------------------------------------------------------------------------------------
// the group average and the controlling test (BTP p.25)

pub(super) struct Averaged {
    pub(super) evaluation: Evaluation,
    pub(super) restrictive_table: u8,
    pub(super) table1_sum: f64,
    pub(super) table2_sum: f64,
    pub(super) share: f64,
    pub(super) controlling: bool,
}

/// The class a CFR table alone gives: the lowest class whose constraint of that table passes.
pub(super) fn table_class(evaluation: &Evaluation, table: u8) -> WasteClass {
    for target in CANDIDATES {
        if evaluation
            .constraints
            .iter()
            .filter(|c| c.table == table && c.target_class == target)
            .all(|c| c.passes)
        {
            return target;
        }
    }
    WasteClass::AboveClassC
}

pub(super) fn constraint_sum(evaluation: &Evaluation, table: u8, target: WasteClass) -> f64 {
    evaluation
        .constraints
        .iter()
        .find(|c| c.table == table && c.target_class == target)
        .map_or(0.0, |c| c.source_sum_fraction)
}

/// Average the group over its summed volume and mass, and decide whether the primary gamma emitters are
/// classification-controlling: more than the controlling share of the more restrictive CFR table's sum of fractions.
/// The group average over its own volume and mass, or over `credit` (credited volume, credited mass) for an
/// encapsulated waste form, whose class is decided over the credited geometry.
pub(super) fn averaged(
    ctx: &Ctx,
    waste_type: WasteType,
    units: &[Unit],
    credit: Option<(f64, f64)>,
) -> Result<Averaged, String> {
    let (own_volume, own_mass, acts) = totals(units);
    let (volume, mass) = credit.unwrap_or((own_volume, own_mass));
    let evaluation = ctx.evaluate(waste_type, volume, mass, &acts)?;
    let t1_class = table_class(&evaluation, 1);
    let t2_class = table_class(&evaluation, 2);
    // CFR Table 2 is summed against the column of the averaged class
    let column = usize::from(rank(evaluation.class).min(2));
    let table1_sum = constraint_sum(&evaluation, 1, WasteClass::A);
    let table2_sum = constraint_sum(&evaluation, 2, CANDIDATES[column]);
    let restrictive_table = if rank(t1_class) != rank(t2_class) {
        if rank(t1_class) > rank(t2_class) {
            1
        } else {
            2
        }
    } else if table1_sum > table2_sum {
        1
    } else {
        2
    };
    let (sum, table_column) = if restrictive_table == 1 {
        (table1_sum, None)
    } else {
        (table2_sum, Some(column as u8 + 1))
    };
    let primary = ctx.btp.primary_gammas();
    let primary_fraction = evaluation
        .row_fractions
        .iter()
        .filter(|r| {
            r.table == restrictive_table
                && (restrictive_table == 1 || r.column == table_column)
                && primary.contains(&r.nuclide)
        })
        .filter_map(|r| r.fraction)
        .fold(0.0, |total, fraction| total + fraction);
    let share = if sum > 0.0 {
        primary_fraction / sum
    } else {
        0.0
    };
    Ok(Averaged {
        evaluation,
        restrictive_table,
        table1_sum,
        table2_sum,
        share,
        controlling: share > ctx.btp.thresholds.controlling_share,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// item tests (BTP 3.3.2.2)

pub(super) struct PrimaryTest {
    pub(super) limit_met: Option<String>,
    pub(super) table2_sum: f64,
    pub(super) factor: f64,
    /// primary gammas of concern at this class, which the factor test covered
    pub(super) tested: Vec<String>,
    pub(super) failing: Vec<String>,
}

pub(super) struct OtherTest {
    pub(super) nuclide: String,
    pub(super) limit_met: Option<String>,
}

pub(super) struct ItemTest {
    pub(super) passes: bool,
    pub(super) primary: PrimaryTest,
    pub(super) others: Vec<OtherTest>,
}

/// Test one item at candidate class index `x`. `table2_sum` is the item's own sum of fractions, or the small-item
/// pool's when the item is under the small-item size.
pub(super) fn test_unit(
    ctx: &Ctx,
    unit: &Unit,
    rows: &Rows,
    x: usize,
    controlling: bool,
    table2_sum: f64,
) -> ItemTest {
    let thresholds = &ctx.btp.thresholds;
    let factor = if controlling {
        thresholds.factor_controlling
    } else {
        thresholds.factor_other
    };
    let primary = ctx.btp.primary_gammas();

    let mut tested = Vec::new();
    let mut failing = Vec::new();
    for nuclide in primary {
        if unit.acts.get(nuclide).copied().unwrap_or(0.0) <= 0.0 {
            continue;
        }
        let mut concerned = false;
        let mut fails = false;
        for row in rows.get(nuclide).into_iter().flatten() {
            let Some(limit) = row.limits[x] else { continue };
            if row.concentration > thresholds.concern_fraction * limit {
                concerned = true;
                fails |= row.concentration >= factor * limit;
            }
        }
        if concerned {
            tested.push(nuclide.clone());
        }
        if fails {
            failing.push(nuclide.clone());
        }
    }
    let table2_ok = table2_sum <= 1.0;
    let factor_ok = failing.is_empty();
    let limit_met = if table2_ok {
        Some("table2".to_string())
    } else if factor_ok {
        Some(format!("factor{factor}"))
    } else {
        None
    };

    let mut others = Vec::new();
    for (nuclide, nuclide_rows) in rows {
        if primary.contains(nuclide) || ctx.is_tru(nuclide) {
            continue;
        }
        let limited: Vec<(&RowLimit, f64)> = nuclide_rows
            .iter()
            .filter_map(|row| row.limits[x].map(|limit| (row, limit)))
            .collect();
        if !limited
            .iter()
            .any(|(row, limit)| row.concentration > thresholds.concern_fraction * limit)
        {
            continue;
        }
        let activity = unit.acts.get(nuclide).copied().unwrap_or(0.0);
        // a nuclide outside BTP Table 3 has the factor only; "No limit" in Table 3 is met
        let table3_pass = match ctx.btp.table3_limit_bq(nuclide, x) {
            Some(Some(limit)) => activity <= limit,
            Some(None) => true,
            None => false,
        };
        let factor10_pass = limited
            .iter()
            .all(|(row, limit)| row.concentration < thresholds.factor_other * limit);
        others.push(OtherTest {
            nuclide: nuclide.clone(),
            limit_met: other_limit_met(table3_pass, factor10_pass, thresholds.factor_other),
        });
    }
    // the transuranic group is one BTP Table 3 entry and one CFR Table 1 row: its activity and its concentration are
    // the members' sums per item
    let members: Vec<&String> = rows.keys().filter(|n| ctx.is_tru(n)).collect();
    let member_rows: Vec<&RowLimit> = members.iter().filter_map(|n| rows[*n].first()).collect();
    let concentration: f64 = member_rows.iter().map(|row| row.concentration).sum();
    let group_limit = member_rows.first().and_then(|row| row.limits[x]);
    if let Some(limit) =
        group_limit.filter(|&limit| concentration > thresholds.concern_fraction * limit)
    {
        let activity = members.iter().fold(0.0, |sum, n| {
            sum + unit.acts.get(*n).copied().unwrap_or(0.0)
        });
        let table3_pass = ctx
            .btp
            .table3_tru_limit_bq(x)
            .is_none_or(|limit| activity <= limit);
        let factor10_pass = concentration < thresholds.factor_other * limit;
        others.push(OtherTest {
            nuclide: ALPHA_TRU_KEY.to_string(),
            limit_met: other_limit_met(table3_pass, factor10_pass, thresholds.factor_other),
        });
    }
    others.sort_by(|a, b| a.nuclide.cmp(&b.nuclide));

    let passes = limit_met.is_some() && others.iter().all(|o| o.limit_met.is_some());
    ItemTest {
        passes,
        primary: PrimaryTest {
            limit_met,
            table2_sum,
            factor,
            tested,
            failing,
        },
        others,
    }
}

pub(super) fn other_limit_met(table3_ok: bool, factor_ok: bool, factor: f64) -> Option<String> {
    if table3_ok {
        Some("table3".to_string())
    } else if factor_ok {
        Some(format!("factor{factor}"))
    } else {
        None
    }
}
