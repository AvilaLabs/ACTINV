//! Strict ENDF-6 MF=33 NI-sub-subsection parsing into covariance components.

use super::grid::{
    checked_block, checked_grid, checked_values, diagonal, interval, outer, pair_table, union_grid,
};
use super::*;

pub(super) fn parse_lb_0_to_4(
    mat: i32,
    mt: i32,
    mt1: i32,
    record: &crate::endf::CheckedListRecord,
    context: &str,
) -> Result<ParsedComponent, String> {
    let lb = record.head.l2;
    let lt = usize::try_from(record.head.l1)
        .map_err(|_| format!("{context}: negative LT={}", record.head.l1))?;
    let np = record.head.n2;
    if record.head.n1 != 2 * np || lt >= np {
        return Err(format!(
            "{context}: LB={lb} requires NT=2*NP and LT<NP; NT={}, NP={np}, LT={lt}",
            record.head.n1
        ));
    }
    if lb <= 2 && lt != 0 {
        return Err(format!("{context}: LB={lb} requires LT=0, got {lt}"));
    }
    if lb >= 3 && lt == 0 {
        return Err(format!("{context}: LB={lb} requires a second E-table"));
    }
    let first_pairs = np - lt;
    let split = 2 * first_pairs;
    let (first_grid, first_f) = pair_table(&record.values[..split], first_pairs, context)?;
    let (row_grid, column_grid, values) = match lb {
        0 | 1 => {
            checked_block(first_f.len(), first_f.len(), context)?;
            (first_grid.clone(), first_grid, diagonal(&first_f))
        }
        2 => {
            checked_block(first_f.len(), first_f.len(), context)?;
            (first_grid.clone(), first_grid, outer(&first_f, &first_f))
        }
        3 => {
            let (second_grid, second_f) = pair_table(&record.values[split..], lt, context)?;
            checked_block(first_f.len(), second_f.len(), context)?;
            (first_grid, second_grid, outer(&first_f, &second_f))
        }
        4 => {
            let (second_grid, second_f) = pair_table(&record.values[split..], lt, context)?;
            let grid = union_grid(&first_grid, &second_grid, context)?;
            let n = grid.len() - 1;
            checked_block(n, n, context)?;
            let mut matrix = vec![0.0; n * n];
            for row in 0..n {
                let row_energy = grid[row] + (grid[row + 1] - grid[row]) / 2.0;
                let coarse_row = interval(&first_grid, row_energy);
                let fine_row = interval(&second_grid, row_energy);
                for column in 0..n {
                    let column_energy = grid[column] + (grid[column + 1] - grid[column]) / 2.0;
                    let coarse_column = interval(&first_grid, column_energy);
                    let fine_column = interval(&second_grid, column_energy);
                    if let (Some(k), Some(l), Some(k1), Some(l1)) =
                        (coarse_row, fine_row, coarse_column, fine_column)
                    {
                        if k == k1 {
                            matrix[row * n + column] = first_f[k] * second_f[l] * second_f[l1];
                        }
                    }
                }
            }
            (grid.clone(), grid, matrix)
        }
        _ => unreachable!(),
    };
    let kind = if lb == 0 {
        ComponentKind::Absolute
    } else {
        ComponentKind::Relative
    };
    checked_values(&values, context)?;
    Ok(ParsedComponent {
        mat,
        mt,
        mt1,
        lb,
        kind,
        row_grid,
        column_grid,
        values,
    })
}

fn parse_lb_5_or_6(
    mat: i32,
    mt: i32,
    mt1: i32,
    record: &crate::endf::CheckedListRecord,
    context: &str,
) -> Result<ParsedComponent, String> {
    let lb = record.head.l2;
    let nt = record.head.n1;
    if record.values.len() != nt {
        return Err(format!(
            "{context}: LIST payload has {} values, expected NT={nt}",
            record.values.len()
        ));
    }
    let (row_grid, column_grid, values) = if lb == 5 {
        let ne = record.head.n2;
        let intervals = ne
            .checked_sub(1)
            .ok_or_else(|| format!("{context}: LB=5 NE must be positive"))?;
        let ls = record.head.l1;
        let expected_values = match ls {
            0 => intervals
                .checked_mul(intervals)
                .ok_or_else(|| format!("{context}: LB=5 dimensions overflow"))?,
            1 => ne
                .checked_mul(intervals)
                .and_then(|value| value.checked_div(2))
                .ok_or_else(|| format!("{context}: LB=5 dimensions overflow"))?,
            _ => return Err(format!("{context}: LB=5 LS must be 0 or 1, got {ls}")),
        };
        if nt != ne + expected_values {
            return Err(format!(
                "{context}: LB=5 NT={nt}, expected {} for NE={ne}, LS={ls}",
                ne + expected_values
            ));
        }
        let grid = checked_grid(record.values[..ne].to_vec(), context)?;
        let packed = &record.values[ne..];
        let matrix = if ls == 0 {
            packed.to_vec()
        } else {
            let mut matrix = vec![0.0; intervals * intervals];
            let mut next = 0;
            for row in 0..intervals {
                for column in row..intervals {
                    let value = packed[next];
                    next += 1;
                    matrix[row * intervals + column] = value;
                    matrix[column * intervals + row] = value;
                }
            }
            matrix
        };
        (grid.clone(), grid, matrix)
    } else {
        if record.head.l1 != 0 {
            return Err(format!(
                "{context}: LB=6 first integer field must be zero, got {}",
                record.head.l1
            ));
        }
        let ner = record.head.n2;
        if ner < 2 || !(nt - 1).is_multiple_of(ner) {
            return Err(format!(
                "{context}: LB=6 cannot derive NEC from NT={nt}, NER={ner}"
            ));
        }
        let nec = (nt - 1) / ner;
        if nec < 2 {
            return Err(format!("{context}: LB=6 NEC must be at least two"));
        }
        let matrix_len = (ner - 1)
            .checked_mul(nec - 1)
            .ok_or_else(|| format!("{context}: LB=6 dimensions overflow"))?;
        if ner + nec + matrix_len != nt {
            return Err(format!("{context}: inconsistent LB=6 dimensions"));
        }
        let row_grid = checked_grid(record.values[..ner].to_vec(), context)?;
        let column_grid = checked_grid(record.values[ner..ner + nec].to_vec(), context)?;
        (row_grid, column_grid, record.values[ner + nec..].to_vec())
    };
    checked_values(&values, context)?;
    Ok(ParsedComponent {
        mat,
        mt,
        mt1,
        lb,
        kind: ComponentKind::Relative,
        row_grid,
        column_grid,
        values,
    })
}

fn parse_short_range(
    mat: i32,
    mt: i32,
    mt1: i32,
    record: &crate::endf::CheckedListRecord,
    context: &str,
) -> Result<ParsedComponent, String> {
    let lb = record.head.l2;
    if record.head.l1 != 0 || record.head.n1 != 2 * record.head.n2 {
        return Err(format!("{context}: LB={lb} requires LT=0 and NT=2*NP"));
    }
    if mt != mt1 {
        return Err(format!(
            "{context}: short-range LB={lb} is only valid for self-covariance"
        ));
    }
    let (grid, values) = pair_table(&record.values, record.head.n2, context)?;
    checked_values(&values, context)?;
    Ok(ParsedComponent {
        mat,
        mt,
        mt1,
        lb,
        kind: if lb == 8 {
            ComponentKind::ShortRange8
        } else {
            ComponentKind::ShortRange9
        },
        row_grid: grid.clone(),
        column_grid: grid,
        values,
    })
}

fn parse_ni(
    mat: i32,
    mt: i32,
    mt1: i32,
    record: &crate::endf::CheckedListRecord,
) -> Result<ParsedComponent, String> {
    let context = format!("MAT={mat}/MF=33/MT={mt}/MT1={mt1}/LB={}", record.head.l2);
    match record.head.l2 {
        0..=4 => parse_lb_0_to_4(mat, mt, mt1, record, &context),
        5 | 6 => parse_lb_5_or_6(mat, mt, mt1, record, &context),
        8 | 9 => parse_short_range(mat, mt, mt1, record, &context),
        lb => Err(format!("{context}: unsupported MF=33 LB={lb}")),
    }
}

/// Parse every supported MF=33 NI component in an ENDF tape. NC/lumped/foreign references fail closed.
pub fn parse_mf33(text: &str) -> Result<Vec<ParsedComponent>, String> {
    let sections = parse_sections(text)?;
    let mut components = Vec::new();
    for section in sections.iter().filter(|section| section.mf == 33) {
        let context = format!("MAT={}/MF=33/MT={}", section.mat, section.mt);
        let head = ContRecord::parse(
            section
                .lines
                .first()
                .ok_or_else(|| format!("{context}: empty section"))?,
        )?;
        if head.l1 != 0 || head.n1 != 0 {
            return Err(format!("{context}: invalid MF=33 HEAD reserved fields"));
        }
        if head.l2 != 0 {
            return Err(format!(
                "{context}: lumped MTL={} covariance is unsupported",
                head.l2
            ));
        }
        let mut next = 1;
        for subsection in 0..head.n2 {
            let (subhead, after_head) = read_cont_checked(&section.lines, next)
                .map_err(|error| format!("{context}/subsection={}: {error}", subsection + 1))?;
            next = after_head;
            if subhead.c1 != 0.0 || subhead.c2 != 0.0 {
                return Err(format!(
                    "{context}/subsection={}: only File-3 references with XLFS1=0 are supported",
                    subsection + 1
                ));
            }
            if subhead.l1 != 0 && subhead.l1 != section.mat {
                return Err(format!(
                    "{context}/subsection={}: foreign MAT1={} is unsupported",
                    subsection + 1,
                    subhead.l1
                ));
            }
            if subhead.l2 <= 0 {
                return Err(format!(
                    "{context}/subsection={}: MT1 must be positive",
                    subsection + 1
                ));
            }
            if subhead.n1 != 0 {
                return Err(format!(
                    "{context}/subsection={}: NC={} is unsupported",
                    subsection + 1,
                    subhead.n1
                ));
            }
            for ni in 0..subhead.n2 {
                let (record, after) = read_list_checked(&section.lines, next).map_err(|error| {
                    format!("{context}/MT1={}/NI={}: {error}", subhead.l2, ni + 1)
                })?;
                next = after;
                components.push(parse_ni(section.mat, section.mt, subhead.l2, &record)?);
            }
        }
        if next != section.lines.len() {
            return Err(format!(
                "{context}: {} unconsumed record(s)",
                section.lines.len() - next
            ));
        }
    }
    Ok(components)
}
