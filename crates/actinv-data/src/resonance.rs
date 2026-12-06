//! Strict ENDF-6 MF=2/MT=151 resonance parameters and reconstruction primitives.
//!
//! Parsing and physics live together here so a raw neutron evaluation cannot accidentally be treated as an already
//! processed MF=3 file. Every declared record is consumed. Optional R-matrix backgrounds and tabulated phase shifts
//! are retained explicitly; reconstruction rejects an unsupported extension instead of silently omitting it.

use crate::endf::{
    bounded_capacity, read_cont_checked, read_list_checked, read_tab1_checked, ContRecord, Section,
};
use crate::groups::Tabulated;
use num_complex::Complex64;
use std::collections::{BTreeMap, BTreeSet};

mod legacy;
mod model;
mod parse;
mod rml;
mod special_functions;
#[cfg(test)]
mod tests;
mod unresolved;

pub use self::legacy::*;
pub use self::model::*;
use self::parse::*;
pub use self::rml::*;
use self::special_functions::*;
pub use self::unresolved::*;

/// Parses an MF=2/MT=151 section into its resonance evaluation.
pub fn parse_mf2(section: &Section<'_>) -> Result<ResonanceEvaluation, String> {
    if section.mf != 2 || section.mt != 151 {
        return Err(format!(
            "expected MF=2/MT=151, got MF={}/MT={}",
            section.mf, section.mt
        ));
    }
    let lines = section.lines.as_slice();
    let (head, mut index) = read_cont_checked(lines, 0)?;
    let za = integer(head.c1, "MF=2 ZA")?;
    if head.awr_invalid() {
        return Err(format!("invalid MF=2 AWR {}", head.c2));
    }
    let mut isotopes = Vec::with_capacity(bounded_capacity(head.n1));
    for _ in 0..head.n1 {
        let (isotope, next) = read_cont_checked(lines, index)?;
        index = next;
        let zai = integer(isotope.c1, "MF=2 ZAI")?;
        if isotope.c2 < 0.0 || !matches!(isotope.l2, 0 | 1) {
            return Err("invalid MF=2 isotope abundance or LFW".into());
        }
        let mut ranges = Vec::with_capacity(bounded_capacity(isotope.n1));
        for _ in 0..isotope.n1 {
            let (range, next) = read_cont_checked(lines, index)?;
            index = next;
            if range.c1 <= 0.0 || range.c2 <= range.c1 || !matches!(range.n1, 0 | 1) {
                return Err("invalid MF=2 energy range or NRO".into());
            }
            let scattering_radius = if range.n1 == 1 {
                let (record, next) = read_tab1_checked(lines, index)?;
                index = next;
                Some(table(record)?)
            } else {
                None
            };
            let (data, next) = match (range.l1, range.l2) {
                (0, 0) => {
                    let (control, next) = read_cont_checked(lines, index)?;
                    (
                        RangeData::ScatteringOnly {
                            spin: control.c1,
                            ap: control.c2,
                        },
                        next,
                    )
                }
                (1, 1..=3) => parse_legacy_resolved(lines, index, range.l2)?,
                (1, 7) => parse_rmatrix_limited(lines, index)?,
                (2, 1 | 2) => {
                    parse_unresolved(lines, index, range.l2, isotope.l2 == 1, range.c1, range.c2)?
                }
                (lru, lrf) => {
                    return Err(format!("unsupported MF=2 LRU={lru}/LRF={lrf}"));
                }
            };
            index = next;
            ranges.push(ResonanceRange {
                energy_min: range.c1,
                energy_max: range.c2,
                lru: range.l1,
                lrf: range.l2,
                naps: range.n2 as i32,
                scattering_radius,
                data,
            });
        }
        isotopes.push(ResonanceIsotope {
            zai,
            abundance: isotope.c2,
            fission_widths: isotope.l2 == 1,
            ranges,
        });
    }
    if index != lines.len() {
        return Err(format!(
            "MF=2/MT=151 has {} unconsumed record(s)",
            lines.len() - index
        ));
    }
    Ok(ResonanceEvaluation {
        za,
        awr: head.c2,
        isotopes,
    })
}

trait AwrRecord {
    fn awr_invalid(&self) -> bool;
}

impl AwrRecord for ContRecord {
    fn awr_invalid(&self) -> bool {
        !self.c2.is_finite() || self.c2 <= 0.0
    }
}
