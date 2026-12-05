//! ENDF MF=2/MT=151 range parsers: legacy resolved, R-matrix limited, and unresolved records.

use super::*;

pub(super) fn integer(value: f64, label: &str) -> Result<i32, String> {
    if !value.is_finite() || value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
        return Err(format!("invalid {label} {value}"));
    }
    let rounded = value.round() as i32;
    if (value - f64::from(rounded)).abs() > 1e-7 {
        return Err(format!("nonintegral {label} {value}"));
    }
    Ok(rounded)
}

pub(super) fn nonnegative(values: &[f64], label: &str) -> Result<(), String> {
    if values.iter().any(|value| *value < 0.0) {
        Err(format!("negative {label}"))
    } else {
        Ok(())
    }
}

pub(super) fn table(record: crate::endf::CheckedTab1Record) -> Result<Tabulated, String> {
    Tabulated::try_from(record)
}

pub(super) fn parse_legacy_resolved(
    lines: &[&str],
    mut index: usize,
    lrf: i32,
) -> Result<(RangeData, usize), String> {
    let (control, next) = read_cont_checked(lines, index)?;
    index = next;
    let mut groups = Vec::with_capacity(bounded_capacity(control.n1));
    for _ in 0..control.n1 {
        let (record, next) = read_list_checked(lines, index)?;
        index = next;
        if record.head.n1 != 6 * record.head.n2 {
            return Err(format!(
                "LRF={lrf} resonance LIST has NPL={}, expected 6*NRS={}",
                record.head.n1,
                6 * record.head.n2
            ));
        }
        let mut resonances = Vec::with_capacity(bounded_capacity(record.head.n2));
        for values in record.values.as_chunks::<6>().0 {
            if lrf <= 2 {
                nonnegative(&values[2..], "Breit-Wigner width")?;
                // ENDF's eleven-column fields normally retain only seven significant digits.  The separately
                // rounded total and component widths can therefore differ by a few last-place units even when the
                // evaluator formed a consistent total (Ag-107 and Rb-94 both exercise this).  Amendment D also
                // recognizes only the exact TENDL-2025 pattern where GT omitted a positive fission component.
                let resonance = LegacyResonance {
                    energy: values[0],
                    spin: values[1],
                    total: values[2],
                    neutron: values[3],
                    capture: values[4],
                    fission_a: values[5],
                    fission_b: 0.0,
                };
                validate_breit_wigner_widths(record.head.l2, &resonance)?;
                resonances.push(resonance);
            } else {
                nonnegative(&values[2..4], "Reich-Moore neutron/capture width")?;
                resonances.push(LegacyResonance {
                    energy: values[0],
                    spin: values[1],
                    total: 0.0,
                    neutron: values[2],
                    capture: values[3],
                    fission_a: values[4],
                    fission_b: values[5],
                });
            }
        }
        groups.push(LegacyLGroup {
            awri: record.head.c1,
            apl: if lrf == 3 { record.head.c2 } else { 0.0 },
            qx: if lrf <= 2 { record.head.c2 } else { 0.0 },
            l: record.head.l1,
            lrx: if lrf <= 2 { record.head.l2 } else { 0 },
            resonances,
        });
    }
    let resolved = LegacyResolved {
        spin: control.c1,
        ap: control.c2,
        groups,
    };
    Ok((
        if lrf == 3 {
            RangeData::ReichMoore(resolved)
        } else {
            RangeData::BreitWigner(resolved)
        },
        index,
    ))
}

pub(super) fn parse_rml_extension(
    lines: &[&str],
    mut index: usize,
) -> Result<(RmlExtension, usize), String> {
    let (control, next) = read_cont_checked(lines, index)?;
    index = next;
    let channel = usize::try_from(control.l1)
        .map_err(|_| format!("negative RML extension channel {}", control.l1))?;
    let law = control.l2;
    let mut extension = RmlExtension {
        channel,
        law,
        real: None,
        imaginary: None,
        parameters: Vec::new(),
        energy_min: 0.0,
        energy_max: 0.0,
    };
    match law {
        0 => {}
        1 => {
            let (real, next) = read_tab1_checked(lines, index)?;
            let (imaginary, next2) = read_tab1_checked(lines, next)?;
            extension.real = Some(table(real)?);
            extension.imaginary = Some(table(imaginary)?);
            index = next2;
        }
        2 | 3 => {
            let (parameters, next) = read_list_checked(lines, index)?;
            extension.energy_min = parameters.head.c1;
            extension.energy_max = parameters.head.c2;
            extension.parameters = parameters.values;
            index = next;
        }
        _ => return Err(format!("unsupported RML extension law {law}")),
    }
    Ok((extension, index))
}

/// KPS phase-shift extension record: LIST head (0,0,0,0,LPS,1) with a
/// six-zero body, followed by two TAB1 records when LPS=1.
pub(super) fn parse_rml_phase_shift(
    lines: &[&str],
    mut index: usize,
    channel: usize,
) -> Result<(RmlExtension, usize), String> {
    let (record, next) = read_list_checked(lines, index)?;
    index = next;
    if record.head.n1 != 1 || record.head.n2 != 0 || record.values.iter().any(|value| *value != 0.0)
    {
        return Err("RML phase-shift record is not the declared six-zero LIST".into());
    }
    let mut extension = RmlExtension {
        channel,
        law: record.head.l2,
        real: None,
        imaginary: None,
        parameters: Vec::new(),
        energy_min: 0.0,
        energy_max: 0.0,
    };
    match extension.law {
        0 => {}
        1 => {
            let (real, next) = read_tab1_checked(lines, index)?;
            let (imaginary, next2) = read_tab1_checked(lines, next)?;
            extension.real = Some(table(real)?);
            extension.imaginary = Some(table(imaginary)?);
            index = next2;
        }
        law => return Err(format!("unsupported RML phase-shift law {law}")),
    }
    Ok((extension, index))
}

pub(super) fn parse_rmatrix_limited(
    lines: &[&str],
    mut index: usize,
) -> Result<(RangeData, usize), String> {
    let (control, next) = read_cont_checked(lines, index)?;
    index = next;
    if !matches!(control.l1, 0 | 1) {
        return Err(format!("invalid RML IFG={}", control.l1));
    }
    if control.l2 != 3 {
        return Err(format!(
            "unsupported RML KRM={}; only Reich-Moore KRM=3 is implemented",
            control.l2
        ));
    }
    let (pair_record, next) = read_list_checked(lines, index)?;
    index = next;
    let pair_count = usize::try_from(pair_record.head.l1)
        .map_err(|_| format!("negative RML NPP {}", pair_record.head.l1))?;
    if pair_record.head.n1 != 12 * pair_count || pair_record.head.n2 != 2 * pair_count {
        return Err(format!(
            "RML particle-pair LIST counts NPL={}/N2={} disagree with NPP={pair_count}",
            pair_record.head.n1, pair_record.head.n2
        ));
    }
    let mut particle_pairs = Vec::with_capacity(bounded_capacity(pair_count));
    for values in pair_record.values.as_chunks::<12>().0 {
        let pair = ParticlePair {
            mass_a: values[0],
            mass_b: values[1],
            za: integer(values[2], "RML particle ZA")?,
            zb: integer(values[3], "RML particle ZB")?,
            spin_a: values[4],
            spin_b: values[5],
            q_value: values[6],
            penetrability: integer(values[7], "RML PNT")?,
            shift: integer(values[8], "RML SHF")?,
            mt: integer(values[9], "RML MT")?,
            parity_a: integer(values[10], "RML parity A")?,
            parity_b: integer(values[11], "RML parity B")?,
        };
        // ENDF-6 encodes parity in the sign of the IA/IB spin fields, so
        // negative spins are legal and must not be rejected here; every
        // downstream consumer takes the magnitude (see the spin-statistical
        // factor below).
        if pair.mass_a < 0.0
            || pair.mass_b <= 0.0
            || !matches!(pair.penetrability, 0 | 1)
            || !matches!(pair.shift, 0 | 1)
            || pair.mt <= 0
        {
            return Err(format!("invalid RML particle pair for MT={}", pair.mt));
        }
        particle_pairs.push(pair);
    }

    let mut spin_groups = Vec::with_capacity(bounded_capacity(control.n1));
    for _ in 0..control.n1 {
        let (channel_record, next) = read_list_checked(lines, index)?;
        index = next;
        if channel_record.head.n1 != 6 * channel_record.head.n2 {
            return Err(format!(
                "RML channel LIST has NPL={}, expected {}",
                channel_record.head.n1,
                6 * channel_record.head.n2
            ));
        }
        let mut channels = Vec::with_capacity(bounded_capacity(channel_record.head.n2));
        for values in channel_record.values.as_chunks::<6>().0 {
            let pair = integer(values[0], "RML particle-pair index")?;
            let pair = usize::try_from(pair - 1)
                .map_err(|_| format!("RML particle-pair index {pair} is not one-based"))?;
            if pair >= particle_pairs.len() {
                return Err(format!(
                    "RML particle-pair index {} is out of range",
                    pair + 1
                ));
            }
            let l = integer(values[1], "RML channel L")?;
            if l < 0
                || values[4] < 0.0
                || values[5] < 0.0
                || !values[2..].iter().all(|value| value.is_finite())
            {
                return Err("invalid RML channel quantum number or radius".into());
            }
            channels.push(RmlChannel {
                pair,
                l,
                spin: values[2],
                boundary: values[3],
                effective_radius: values[4],
                true_radius: values[5],
            });
        }
        let (resonance_record, next) = read_list_checked(lines, index)?;
        index = next;
        let resonance_count = usize::try_from(resonance_record.head.l2)
            .map_err(|_| format!("negative RML NRS {}", resonance_record.head.l2))?;
        // SAMMY-written evaluations emit a 6-zero placeholder record for
        // zero-resonance spin groups (NRS=0 but one row present). Honor NRS
        // and consume the inert payload; the N2=NRS count check only binds
        // when resonances are actually declared.
        if resonance_count > 0 && resonance_record.head.n2 != resonance_count {
            return Err("RML resonance LIST N2 does not equal L2/NRS".into());
        }
        let values_per_resonance = 6 * (channels.len() + 1).div_ceil(6);
        let expected_values = values_per_resonance * resonance_count;
        if resonance_record.head.n1 != expected_values
            && !(resonance_count == 0
                && resonance_record.head.n1 % values_per_resonance == 0
                && resonance_record.values.iter().all(|value| *value == 0.0))
        {
            return Err(format!(
                "RML resonance LIST has NPL={}, expected {}",
                resonance_record.head.n1, expected_values
            ));
        }
        let mut resonances = Vec::with_capacity(bounded_capacity(resonance_count));
        for values in resonance_record
            .values
            .chunks_exact(values_per_resonance)
            .take(resonance_count)
        {
            resonances.push(RmlResonance {
                energy: values[0],
                widths: values[1..=channels.len()].to_vec(),
            });
        }
        let mut backgrounds = Vec::with_capacity(bounded_capacity(
            usize::try_from(channel_record.head.l1)
                .map_err(|_| format!("negative RML KBK {}", channel_record.head.l1))?,
        ));
        for _ in 0..channel_record.head.l1 {
            let (extension, next) = parse_rml_extension(lines, index)?;
            backgrounds.push(extension);
            index = next;
        }
        let mut phase_shifts = Vec::with_capacity(bounded_capacity(
            usize::try_from(channel_record.head.l2)
                .map_err(|_| format!("negative RML KPS {}", channel_record.head.l2))?,
        ));
        // ENDF-6 2.2.1.6: KPS>0 writes one LIST record per channel in order;
        // the channel index is positional, not a record field.
        for ordinal in 0..channel_record.head.l2 {
            let (extension, next) = parse_rml_phase_shift(lines, index, ordinal as usize + 1)?;
            phase_shifts.push(extension);
            index = next;
        }
        spin_groups.push(SpinGroup {
            spin: channel_record.head.c1,
            parity: channel_record.head.c2,
            channels,
            resonances,
            backgrounds,
            phase_shifts,
        });
    }
    Ok((
        RangeData::RMatrixLimited(RMatrixLimited {
            reduced_widths: control.l1 == 1,
            krm: control.l2,
            particle_pairs,
            spin_groups,
        }),
        index,
    ))
}

pub(super) fn validate_unresolved_point(point: &UnresolvedPoint) -> Result<(), String> {
    if point.energy.is_some_and(|energy| energy <= 0.0)
        || point.spacing <= 0.0
        || [
            point.competitive,
            point.neutron,
            point.capture,
            point.fission,
        ]
        .into_iter()
        .any(|value| value < 0.0)
    {
        return Err("invalid unresolved energy, spacing or width".into());
    }
    Ok(())
}

pub(super) const UNRESR_GRID_MANTISSAS: [f64; 13] = [
    1.0, 1.25, 1.5, 1.7, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 7.2, 8.5,
];
pub(super) const UNRESR_GRID_DECADES: [f64; 6] = [10.0, 100.0, 1e3, 1e4, 1e5, 1e6];

pub(super) fn unresolved_cross_section_mesh(
    energy_min: f64,
    energy_max: f64,
    case: UnresolvedCase,
    mut parameter_energies: Vec<f64>,
) -> Vec<f64> {
    parameter_energies.push(energy_min);
    parameter_energies.push(energy_max);
    parameter_energies.sort_by(f64::total_cmp);
    parameter_energies.dedup_by(|left, right| left.to_bits() == right.to_bits());

    let mut mesh = Vec::with_capacity(
        parameter_energies.len() + UNRESR_GRID_DECADES.len() * UNRESR_GRID_MANTISSAS.len(),
    );
    mesh.push(parameter_energies[0]);
    for &high in &parameter_energies[1..] {
        let low = *mesh.last().expect("unresolved mesh was seeded");
        if case == UnresolvedCase::A || high >= 1.26 * low {
            let mut cursor = low;
            for decade in UNRESR_GRID_DECADES {
                for mantissa in UNRESR_GRID_MANTISSAS {
                    let candidate = mantissa * decade;
                    if candidate > 1.01 * cursor && candidate < high {
                        mesh.push(candidate);
                        cursor = candidate;
                    }
                }
            }
        }
        mesh.push(high);
    }
    mesh
}

pub(super) fn parse_unresolved(
    lines: &[&str],
    index: usize,
    lrf: i32,
    fission_widths: bool,
    energy_min: f64,
    energy_max: f64,
) -> Result<(RangeData, usize), String> {
    let case = if lrf == 2 {
        UnresolvedCase::C
    } else if fission_widths {
        UnresolvedCase::B
    } else {
        UnresolvedCase::A
    };
    let (control, mut index) = if case == UnresolvedCase::B {
        let (record, next) = read_list_checked(lines, index)?;
        (record, next)
    } else {
        let (head, next) = read_cont_checked(lines, index)?;
        (
            crate::endf::CheckedListRecord {
                head,
                values: Vec::new(),
            },
            next,
        )
    };
    let spin = control.head.c1;
    let ap = control.head.c2;
    let add_to_background = control.head.l1 == 0;
    if !matches!(control.head.l1, 0 | 1) {
        return Err(format!("invalid unresolved LSSF={}", control.head.l1));
    }
    let mut sequences = Vec::new();
    match case {
        UnresolvedCase::A => {
            for _ in 0..control.head.n1 {
                let (record, next) = read_list_checked(lines, index)?;
                index = next;
                if record.head.n1 != 6 * record.head.n2 {
                    return Err("case-A unresolved LIST count mismatch".into());
                }
                for values in record.values.as_chunks::<6>().0 {
                    let point = UnresolvedPoint {
                        energy: None,
                        spacing: values[0],
                        competitive: 0.0,
                        neutron: values[3],
                        capture: values[4],
                        fission: 0.0,
                    };
                    validate_unresolved_point(&point)?;
                    sequences.push(UnresolvedSequence {
                        awri: record.head.c1,
                        l: record.head.l1,
                        spin: values[1],
                        interpolation: 2,
                        competitive_dof: 0,
                        neutron_dof: integer(values[2], "unresolved AMUN")?,
                        fission_dof: 0,
                        points: vec![point],
                    });
                }
            }
        }
        UnresolvedCase::B => {
            let energies = control.values;
            if energies.len() != control.head.n1
                || energies.windows(2).any(|pair| pair[1] <= pair[0])
            {
                return Err("case-B unresolved energy grid is not strictly increasing".into());
            }
            for _ in 0..control.head.n2 {
                let (l_record, next) = read_cont_checked(lines, index)?;
                index = next;
                for _ in 0..l_record.n1 {
                    let (record, next) = read_list_checked(lines, index)?;
                    index = next;
                    if record.head.n1 != 6 + energies.len() || record.values.len() != record.head.n1
                    {
                        return Err("case-B unresolved fission-width LIST count mismatch".into());
                    }
                    let mut points = Vec::with_capacity(energies.len());
                    for (&energy, &fission) in energies.iter().zip(&record.values[6..]) {
                        let point = UnresolvedPoint {
                            energy: Some(energy),
                            spacing: record.values[1],
                            competitive: 0.0,
                            neutron: record.values[4],
                            capture: record.values[5],
                            fission,
                        };
                        validate_unresolved_point(&point)?;
                        points.push(point);
                    }
                    sequences.push(UnresolvedSequence {
                        awri: l_record.c1,
                        l: l_record.l1,
                        spin: record.values[2],
                        interpolation: 2,
                        competitive_dof: 0,
                        neutron_dof: integer(record.values[3], "unresolved AMUN")?,
                        fission_dof: integer(record.values[0], "unresolved AMUF")?,
                        points,
                    });
                }
            }
        }
        UnresolvedCase::C => {
            for _ in 0..control.head.n1 {
                let (l_record, next) = read_cont_checked(lines, index)?;
                index = next;
                for _ in 0..l_record.n1 {
                    let (record, next) = read_list_checked(lines, index)?;
                    index = next;
                    if record.head.n1 != 6 * (record.head.n2 + 1) {
                        return Err(format!(
                            "case-C unresolved LIST has NPL={}, expected {}",
                            record.head.n1,
                            6 * (record.head.n2 + 1)
                        ));
                    }
                    if !(1..=5).contains(&record.head.l1) {
                        return Err(format!(
                            "unsupported unresolved interpolation INT={}",
                            record.head.l1
                        ));
                    }
                    let dof = &record.values[..6];
                    let mut points = Vec::with_capacity(bounded_capacity(record.head.n2));
                    for values in record.values[6..].as_chunks::<6>().0 {
                        let point = UnresolvedPoint {
                            energy: Some(values[0]),
                            spacing: values[1],
                            competitive: values[2],
                            neutron: values[3],
                            capture: values[4],
                            fission: values[5],
                        };
                        validate_unresolved_point(&point)?;
                        points.push(point);
                    }
                    if points
                        .windows(2)
                        .any(|pair| pair[1].energy <= pair[0].energy)
                    {
                        return Err(
                            "case-C unresolved energy grid is not strictly increasing".into()
                        );
                    }
                    sequences.push(UnresolvedSequence {
                        awri: l_record.c1,
                        l: l_record.l1,
                        spin: record.head.c1,
                        interpolation: record.head.l1,
                        competitive_dof: integer(dof[2], "unresolved AMUX")?,
                        neutron_dof: integer(dof[3], "unresolved AMUN")?,
                        fission_dof: integer(dof[5], "unresolved AMUF")?,
                        points,
                    });
                }
            }
        }
    }
    let interpolation_energies: Vec<f64> = sequences
        .iter()
        .flat_map(|sequence| sequence.points.iter().filter_map(|point| point.energy))
        .collect();
    let interpolation_energies =
        unresolved_cross_section_mesh(energy_min, energy_max, case, interpolation_energies);
    Ok((
        RangeData::Unresolved(Unresolved {
            spin,
            ap,
            add_to_background,
            case,
            sequences,
            interpolation_energies,
        }),
        index,
    ))
}
