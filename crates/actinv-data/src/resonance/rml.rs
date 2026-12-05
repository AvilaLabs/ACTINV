//! R-matrix limited validation, channel setup and cross-section reconstruction.

use super::*;

pub(crate) fn channel_radius(awri: f64) -> f64 {
    0.123 * (awri * NEUTRON_MASS_AMU).cbrt() + 0.08
}

pub(crate) fn scattering_radius(
    range: &ResonanceRange,
    fallback: f64,
    energy: f64,
) -> Result<f64, String> {
    match &range.scattering_radius {
        Some(table) => table.evaluate(energy),
        None => Ok(fallback),
    }
}

pub(super) fn solve_complex_matrix(
    mut matrix: Vec<Vec<Complex64>>,
    mut right: Vec<Vec<Complex64>>,
) -> Result<Vec<Vec<Complex64>>, String> {
    let size = matrix.len();
    if size == 0
        || matrix.iter().any(|row| row.len() != size)
        || right.len() != size
        || right.iter().any(|row| row.len() != size)
    {
        return Err("RML matrix operands must be equally sized nonempty squares".into());
    }
    for column in 0..size {
        let pivot = (column..size)
            .max_by(|&left, &right| {
                matrix[left][column]
                    .norm_sqr()
                    .total_cmp(&matrix[right][column].norm_sqr())
            })
            .expect("nonempty pivot range");
        let pivot_norm = matrix[pivot][column].norm_sqr();
        if !pivot_norm.is_finite() || pivot_norm <= f64::MIN_POSITIVE {
            return Err("singular or nonfinite RML collision matrix".into());
        }
        matrix.swap(column, pivot);
        right.swap(column, pivot);
        let diagonal = matrix[column][column];
        for item in &mut matrix[column][column..] {
            *item /= diagonal;
        }
        for item in &mut right[column] {
            *item /= diagonal;
        }
        let pivot_matrix = matrix[column].clone();
        let pivot_right = right[column].clone();
        for row in 0..size {
            if row == column {
                continue;
            }
            let factor = matrix[row][column];
            if factor == Complex64::new(0.0, 0.0) {
                continue;
            }
            for item in column..size {
                matrix[row][item] -= factor * pivot_matrix[item];
            }
            for item in 0..size {
                right[row][item] -= factor * pivot_right[item];
            }
        }
    }
    if right
        .iter()
        .flatten()
        .any(|value| !value.re.is_finite() || !value.im.is_finite())
    {
        return Err("RML collision-matrix solution is nonfinite".into());
    }
    Ok(right)
}

#[derive(Clone, Copy)]
pub(super) struct OpenRmlChannel {
    declared: usize,
    pair: usize,
    wave: f64,
    penetrability: f64,
    shift_minus_boundary: f64,
    phase: f64,
    /// Imaginary part of a tabulated phase shift (LPS=1); zero otherwise.
    absorption: f64,
}

pub(super) fn rml_threshold(pair: &ParticlePair, entrance_lab_to_cm: f64) -> f64 {
    -pair.q_value / entrance_lab_to_cm
}

/// Every channel threshold strictly inside the range: a channel toggling on
/// (its cross-section contribution may not vanish at threshold — e.g. a
/// penetrability-flag-0 pair forced to P=1) makes the evaluated sigma
/// discontinuous there, so the caller must seed the edge as a boundary.
pub fn rml_channel_thresholds(range: &ResonanceRange) -> Vec<f64> {
    let RangeData::RMatrixLimited(rml) = &range.data else {
        return Vec::new();
    };
    let Some(entrance_pair) = rml.particle_pairs.iter().find(|pair| pair.mt == 2) else {
        return Vec::new();
    };
    let entrance_lab_to_cm = entrance_pair.mass_b / (entrance_pair.mass_a + entrance_pair.mass_b);
    let mut out = Vec::new();
    for spin_group in &rml.spin_groups {
        for channel in &spin_group.channels {
            let threshold = rml_threshold(&rml.particle_pairs[channel.pair], entrance_lab_to_cm);
            if threshold > range.energy_min && threshold < range.energy_max {
                out.push(threshold);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|left, right| left.to_bits() == right.to_bits());
    out
}

pub(super) fn rml_wave_coefficient(
    pair: &ParticlePair,
    entrance_mass: f64,
    entrance_lab_to_cm: f64,
) -> Result<f64, String> {
    if pair.mass_a <= 0.0 || pair.mass_b <= 0.0 || entrance_mass <= 0.0 {
        return Err(format!(
            "RML MT={} has invalid particle-pair masses",
            pair.mt
        ));
    }
    let pair_lab_to_cm = pair.mass_b / (pair.mass_a + pair.mass_b);
    let reduced_mass = pair_lab_to_cm * pair.mass_a;
    Ok(K_WAVE * (reduced_mass * entrance_lab_to_cm / entrance_mass).sqrt())
}

/// Sommerfeld parameter for a charged particle pair at channel wave number k.
pub(super) fn coulomb_eta(pair: &ParticlePair, wave: f64) -> Result<f64, String> {
    if pair.mass_a <= 0.0 || pair.mass_b <= 0.0 || wave <= 0.0 {
        return Err(format!(
            "RML MT={} has invalid charged-pair kinematics",
            pair.mt
        ));
    }
    let reduced = pair.mass_a * pair.mass_b / (pair.mass_a + pair.mass_b);
    Ok(COULOMB_ETA * f64::from(pair.za) * f64::from(pair.zb) * reduced / wave)
}

pub(super) fn rml_channel_at(
    rml: &RMatrixLimited,
    channel: &RmlChannel,
    declared: usize,
    energy: f64,
    entrance_mass: f64,
    entrance_lab_to_cm: f64,
    phase_shifts: &[RmlExtension],
) -> Result<Option<OpenRmlChannel>, String> {
    let pair = &rml.particle_pairs[channel.pair];
    let threshold = rml_threshold(pair, entrance_lab_to_cm);
    if energy <= threshold {
        return Ok(None);
    }
    let charged = pair.za != 0 && pair.zb != 0;
    let (wave, penetrability, shift, phase) = if pair.penetrability == 0 {
        (1.0, 1.0, 0.0, 0.0)
    } else {
        if channel.true_radius <= 0.0 || channel.effective_radius <= 0.0 {
            return Err(format!(
                "RML MT={} needs positive true/effective radii",
                pair.mt
            ));
        }
        let coefficient = rml_wave_coefficient(pair, entrance_mass, entrance_lab_to_cm)?;
        let wave = coefficient * (energy - threshold).sqrt();
        let (penetrability, shift, phase) = if charged {
            let eta = coulomb_eta(pair, wave)?;
            let (p, s) = coulomb_penetration_shift(channel.l, eta, wave * channel.true_radius)?;
            // ENDF-6 D.84/D.85: φ_l = atan2(F, G) at the effective radius and
            // Ω_c = exp(i(w_c − φ_c)) with w_c = Σ_{n=1..l} atan(η/n).
            let phase = if p == 0.0 {
                0.0
            } else {
                let (f, _fp, g, _gp) = coulomb_fg(channel.l, eta, wave * channel.effective_radius)?;
                f.atan2(g) - (coulomb_phase(channel.l, eta) - coulomb_phase(0, eta))
            };
            (p, s, phase)
        } else {
            let (p, s) = penetration_shift(channel.l, wave * channel.true_radius)?;
            let phase = phase_shift(channel.l, wave * channel.effective_radius)?;
            (p, s, phase)
        };
        (wave, penetrability, shift, phase)
    };
    // LPS=1 replaces the hard-sphere/Coulomb phase with a tabulated complex
    // phase shift for this channel (PSR+i·PSI).
    let (phase, absorption) = match phase_shifts
        .iter()
        .find(|extension| extension.channel == declared + 1)
    {
        Some(extension) if extension.law == 1 => {
            let real = extension
                .real
                .as_ref()
                .ok_or("RML LPS=1 record is missing the real table")?
                .evaluate(energy)?;
            let imaginary = extension
                .imaginary
                .as_ref()
                .ok_or("RML LPS=1 record is missing the imaginary table")?
                .evaluate(energy)?;
            (real, imaginary)
        }
        _ => (phase, 0.0),
    };
    if penetrability < RML_MIN_PENETRABILITY {
        // Transmission is bounded by ~4P, so a channel with vanishing
        // penetrability contributes nothing physically — but its row/column
        // still enters the collision solve, where the |U|² < P-scale
        // answer is destroyed by conditioning noise from the huge dynamic
        // range. Drop it like a closed channel.
        return Ok(None);
    }
    if penetrability <= 0.0 || !penetrability.is_finite() {
        return Err(format!(
            "RML MT={} has nonpositive channel penetrability",
            pair.mt
        ));
    }
    Ok(Some(OpenRmlChannel {
        declared,
        pair: channel.pair,
        wave,
        penetrability,
        shift_minus_boundary: if pair.shift == 0 {
            0.0
        } else {
            shift - channel.boundary
        },
        phase,
        absorption,
    }))
}

/// Channel background R-matrix element at `energy` for a KBK extension
/// (ENDF-6 2.2.1.6 / D.1.7.5). Law 0 contributes nothing; law 1 is a
/// tabulated complex function; law 2 is SAMMY's logarithmic
/// parameterization (D.77). Law 3 (Fröhner) is not implemented.
pub(super) fn rml_background(extension: &RmlExtension, energy: f64) -> Result<Complex64, String> {
    match extension.law {
        0 => Ok(Complex64::new(0.0, 0.0)),
        1 => {
            let real = extension
                .real
                .as_ref()
                .ok_or("RML LBK=1 record is missing the real table")?
                .evaluate(energy)?;
            let imaginary = extension
                .imaginary
                .as_ref()
                .ok_or("RML LBK=1 record is missing the imaginary table")?
                .evaluate(energy)?;
            Ok(Complex64::new(real, imaginary))
        }
        2 => {
            if extension.parameters.len() != 5 {
                return Err(format!(
                    "RML LBK=2 expects 5 parameters, found {}",
                    extension.parameters.len()
                ));
            }
            let (e_down, e_up) = (extension.energy_min, extension.energy_max);
            if !(e_down < energy && energy < e_up) || e_down >= e_up {
                return Err(format!(
                    "RML LBK=2 energy {energy} is outside ({e_down} , {e_up})"
                ));
            }
            let [r0, r1, r2, s0, s1]: [f64; 5] = extension.parameters[..5]
                .try_into()
                .map_err(|_| "RML LBK=2 parameter list is truncated".to_owned())?;
            // D.77: Rcon + Rlin E + Rq E² − slin(Eup−Edown)
            //       − (scon + slin E) ln[(Eup−E)/(E−Edown)]
            let value = r0 + r1 * energy + r2 * energy * energy
                - s1 * (e_up - e_down)
                - (s0 + s1 * energy) * ((e_up - energy) / (energy - e_down)).ln();
            if !value.is_finite() {
                return Err("RML LBK=2 background is nonfinite".into());
            }
            Ok(Complex64::new(value, 0.0))
        }
        law => Err(format!("RML background law {law} is not implemented")),
    }
}

/// Penetrability of a channel at a resonance energy, the factor that converts
/// between a listed width and its reduced-width amplitude (ENDF-6
/// Γ = 2 P γ²): 1 for a penetrability-flag-0 pair, otherwise the neutral or
/// Coulomb penetrability at the true radius with the channel wave number taken
/// at |E_r − threshold|.
pub(super) fn rml_resonance_penetrability(
    rml: &RMatrixLimited,
    channel: &RmlChannel,
    resonance_energy: f64,
    entrance_mass: f64,
    entrance_lab_to_cm: f64,
) -> Result<f64, String> {
    let pair = &rml.particle_pairs[channel.pair];
    if pair.penetrability == 0 {
        return Ok(1.0);
    }
    if channel.true_radius <= 0.0 {
        return Err(format!("RML MT={} needs a positive true radius", pair.mt));
    }
    let threshold = rml_threshold(pair, entrance_lab_to_cm);
    let coefficient = rml_wave_coefficient(pair, entrance_mass, entrance_lab_to_cm)?;
    let wave = coefficient * (resonance_energy - threshold).abs().sqrt();
    let rho = wave * channel.true_radius;
    let penetrability = if pair.za != 0 && pair.zb != 0 {
        coulomb_penetration_shift(channel.l, coulomb_eta(pair, wave)?, rho)?.0
    } else {
        penetration_shift(channel.l, rho)?.0
    };
    Ok(penetrability)
}

pub(super) fn rml_reduced_amplitude(
    rml: &RMatrixLimited,
    channel: &RmlChannel,
    width: f64,
    resonance_energy: f64,
    entrance_mass: f64,
    entrance_lab_to_cm: f64,
) -> Result<f64, String> {
    if width == 0.0 {
        return Ok(0.0);
    }
    let pair = &rml.particle_pairs[channel.pair];
    let penetrability = rml_resonance_penetrability(
        rml,
        channel,
        resonance_energy,
        entrance_mass,
        entrance_lab_to_cm,
    )?;
    if penetrability <= 0.0 || !penetrability.is_finite() {
        return Err(format!(
            "RML MT={} resonance has nonpositive penetrability",
            pair.mt
        ));
    }
    Ok(width.signum() * (0.5 * width.abs() / penetrability).sqrt())
}

/// One R-matrix-limited resonance reduced to the single-level quantities the
/// geometry self-shielding model needs.
#[derive(Clone, Debug, PartialEq)]
pub struct RmlResonanceWidths {
    pub energy: f64,
    /// |J| of the spin group.
    pub spin: f64,
    /// |I| of the target in the neutron entrance pair.
    pub target_spin: f64,
    /// Target mass in neutron masses, from the entrance pair.
    pub awri: f64,
    /// Sum over the neutron (MT=2) channels.
    pub neutron: f64,
    /// Sum over the capture (MT=102, eliminated photon) channels.
    pub capture: f64,
    /// Sum over every channel, fission and charged-particle ones included.
    pub total: f64,
}

/// Neutron, capture and total widths of every positive-energy resonance of an
/// R-matrix-limited range, classifying channels by their particle pair.
///
/// IFG=0 widths are taken as listed, in magnitude. IFG=1 amplitudes become
/// widths Γ = 2 P γ² with the penetrability, radius and wave-number convention
/// of the reconstruction (eliminated photon channels have P = 1). Under either,
/// a channel closed at the resonance energy contributes nothing. Backgrounds and phase
/// shifts do not enter: the model is a single-level approximation.
pub fn rml_resonance_widths(rml: &RMatrixLimited) -> Result<Vec<RmlResonanceWidths>, String> {
    if rml.krm != 3 {
        return Err(format!("unsupported RML KRM={}", rml.krm));
    }
    let entrance_pair = rml
        .particle_pairs
        .iter()
        .find(|pair| pair.mt == 2)
        .ok_or("RML evaluation has no neutron entrance particle pair")?;
    if entrance_pair.mass_a <= 0.0 || entrance_pair.mass_b <= 0.0 {
        return Err("RML neutron entrance pair has invalid masses".into());
    }
    let entrance_lab_to_cm = entrance_pair.mass_b / (entrance_pair.mass_a + entrance_pair.mass_b);
    let awri = entrance_pair.mass_b / entrance_pair.mass_a;
    let target_spin = entrance_pair.spin_b.abs();
    let mut out = Vec::new();
    for (group_index, spin_group) in rml.spin_groups.iter().enumerate() {
        if let Some(channel) = spin_group
            .channels
            .iter()
            .find(|channel| channel.pair >= rml.particle_pairs.len())
        {
            return Err(format!(
                "RML spin group {} has a channel in particle pair {}, but only {} pairs are declared",
                group_index + 1,
                channel.pair + 1,
                rml.particle_pairs.len()
            ));
        }
        for resonance in &spin_group.resonances {
            if resonance.widths.len() != spin_group.channels.len() {
                return Err("RML resonance width count disagrees with its channels".into());
            }
            // Bound levels are not usable lines; skip them before any
            // penetrability is evaluated.
            if resonance.energy <= 0.0 {
                continue;
            }
            let (mut neutron, mut capture, mut total) = (0.0, 0.0, 0.0);
            for (channel, &listed) in spin_group.channels.iter().zip(&resonance.widths) {
                let pair = &rml.particle_pairs[channel.pair];
                // A channel closed at the resonance energy carries no outgoing
                // flux, whether its width or its amplitude is listed.
                let width = if pair.mt != 102
                    && resonance.energy <= rml_threshold(pair, entrance_lab_to_cm)
                {
                    0.0
                } else if !rml.reduced_widths {
                    listed.abs()
                } else if pair.mt == 102 {
                    2.0 * listed * listed
                } else {
                    let penetrability = rml_resonance_penetrability(
                        rml,
                        channel,
                        resonance.energy,
                        entrance_pair.mass_a,
                        entrance_lab_to_cm,
                    )?;
                    if penetrability < 0.0 || !penetrability.is_finite() {
                        return Err(format!(
                            "RML MT={} resonance has an invalid penetrability",
                            pair.mt
                        ));
                    }
                    2.0 * penetrability * listed * listed
                };
                match pair.mt {
                    2 => neutron += width,
                    102 => capture += width,
                    _ => {}
                }
                total += width;
            }
            out.push(RmlResonanceWidths {
                energy: resonance.energy,
                spin: spin_group.spin.abs(),
                target_spin,
                awri,
                neutron,
                capture,
                total,
            });
        }
    }
    Ok(out)
}

/// Validate that an R-matrix-limited range uses only the subset implemented by this crate.
///
/// This check is intentionally independent of energy and reaction selection. Callers that might otherwise use an
/// MF=3 background must not silently skip an unsupported MF=2 representation merely because its malformed channel
/// declarations make the resonance contribution appear to be absent.
pub fn validate_rmatrix_limited(range: &ResonanceRange) -> Result<(), String> {
    let RangeData::RMatrixLimited(rml) = &range.data else {
        return Err("range is not R-matrix-limited".into());
    };
    if rml.krm != 3 {
        return Err(format!("unsupported RML KRM={}", rml.krm));
    }
    if rml.reduced_widths {
        return Err("RML reduced-width amplitudes (IFG=1) are not implemented".into());
    }
    let entrance_pair = rml
        .particle_pairs
        .iter()
        .find(|pair| pair.mt == 2)
        .ok_or("RML evaluation has no neutron entrance particle pair")?;
    if entrance_pair.mass_a <= 0.0 || entrance_pair.mass_b <= 0.0 {
        return Err("RML neutron entrance pair has invalid masses".into());
    }

    for pair in &rml.particle_pairs {
        if pair.za < 0 || pair.zb < 0 {
            return Err(format!(
                "RML particle pair for MT={} has negative charge",
                pair.mt
            ));
        }
    }
    for spin_group in &rml.spin_groups {
        for extension in &spin_group.backgrounds {
            if !matches!(extension.law, 0..=2) {
                return Err(format!(
                    "RML background law {} is not implemented",
                    extension.law
                ));
            }
            if extension.channel == 0 || extension.channel > spin_group.channels.len() {
                return Err(format!(
                    "RML background channel {} is out of range",
                    extension.channel
                ));
            }
        }
        for extension in &spin_group.phase_shifts {
            if !matches!(extension.law, 0 | 1) {
                return Err(format!(
                    "RML phase-shift law {} is not implemented",
                    extension.law
                ));
            }
            if extension.channel == 0 || extension.channel > spin_group.channels.len() {
                return Err(format!(
                    "RML phase-shift channel {} is out of range",
                    extension.channel
                ));
            }
        }
        let mut gamma_channels = 0usize;
        for channel in &spin_group.channels {
            let pair = rml.particle_pairs.get(channel.pair).ok_or_else(|| {
                format!(
                    "RML particle-pair index {} is out of range",
                    channel.pair + 1
                )
            })?;
            if pair.mt == 102 {
                gamma_channels += 1;
            }
            if pair.penetrability != 0 {
                if channel.l > 30 {
                    return Err(format!(
                        "unsupported orbital angular momentum L={}",
                        channel.l
                    ));
                }
                if channel.true_radius <= 0.0 || channel.effective_radius <= 0.0 {
                    return Err(format!(
                        "RML MT={} needs positive true/effective radii",
                        pair.mt
                    ));
                }
                if pair.mass_a <= 0.0 || pair.mass_b <= 0.0 {
                    return Err(format!(
                        "RML MT={} has invalid particle-pair masses",
                        pair.mt
                    ));
                }
            }
        }
        if gamma_channels != 1 {
            return Err(format!(
                "Reich-Moore RML spin group needs exactly one eliminated MT=102 channel, found {gamma_channels}"
            ));
        }
        if spin_group
            .resonances
            .iter()
            .any(|resonance| resonance.widths.len() != spin_group.channels.len())
        {
            return Err("RML resonance width count disagrees with its channels".into());
        }
    }
    Ok(())
}

/// Reconstruct one Reich-Moore R-matrix-limited range at zero Kelvin.
///
/// The returned capture term is the unitarity defect from the eliminated photon channel. Explicit fission and
/// other non-neutron particle pairs are accumulated separately. Coulomb channels, reduced-width input and RML
/// extensions fail closed until their declared physics is implemented.
pub fn reconstruct_rmatrix_limited(
    range: &ResonanceRange,
    energy: f64,
) -> Result<CrossSections, String> {
    if energy <= 0.0 || energy < range.energy_min || energy > range.energy_max {
        return Ok(CrossSections::default());
    }
    let RangeData::RMatrixLimited(rml) = &range.data else {
        return Err("range is not R-matrix-limited".into());
    };
    validate_rmatrix_limited(range)?;
    let entrance_pair = rml
        .particle_pairs
        .iter()
        .find(|pair| pair.mt == 2)
        .expect("validated RML neutron entrance pair");
    let entrance_lab_to_cm = entrance_pair.mass_b / (entrance_pair.mass_a + entrance_pair.mass_b);
    let mut result = CrossSections::default();

    for spin_group in &rml.spin_groups {
        let gamma_channels: Vec<usize> = spin_group
            .channels
            .iter()
            .enumerate()
            .filter_map(|(index, channel)| {
                (rml.particle_pairs[channel.pair].mt == 102).then_some(index)
            })
            .collect();
        let gamma_channel = gamma_channels[0];
        let mut open = Vec::new();
        for (declared, channel) in spin_group.channels.iter().enumerate() {
            if declared != gamma_channel {
                if let Some(channel) = rml_channel_at(
                    rml,
                    channel,
                    declared,
                    energy,
                    entrance_pair.mass_a,
                    entrance_lab_to_cm,
                    &spin_group.phase_shifts,
                )? {
                    open.push(channel);
                }
            }
        }
        let entrance: Vec<usize> = open
            .iter()
            .enumerate()
            .filter_map(|(index, channel)| {
                (rml.particle_pairs[channel.pair].mt == 2).then_some(index)
            })
            .collect();
        if entrance.is_empty() {
            continue;
        }
        let size = open.len();
        let mut r_matrix = vec![vec![Complex64::new(0.0, 0.0); size]; size];
        // Channel background R-matrix elements (KBK/LBK extensions, ENDF-6
        // D.77 family) contribute diagonally.
        for extension in &spin_group.backgrounds {
            if let Some(row) = open
                .iter()
                .position(|channel| channel.declared == extension.channel - 1)
            {
                r_matrix[row][row] += rml_background(extension, energy)?;
            }
        }
        let mut level_alphas = Vec::with_capacity(spin_group.resonances.len());
        let mut level_gammas = Vec::with_capacity(spin_group.resonances.len());
        let mut gamma_amplitudes = Vec::with_capacity(spin_group.resonances.len());
        for resonance in &spin_group.resonances {
            let half_capture = 0.5 * resonance.widths[gamma_channel].abs();
            let alpha = Complex64::new(resonance.energy - energy, -half_capture).inv();
            let mut amplitudes = Vec::with_capacity(size);
            for channel in &open {
                amplitudes.push(rml_reduced_amplitude(
                    rml,
                    &spin_group.channels[channel.declared],
                    resonance.widths[channel.declared],
                    resonance.energy,
                    entrance_pair.mass_a,
                    entrance_lab_to_cm,
                )?);
            }
            for row in 0..size {
                for column in 0..size {
                    r_matrix[row][column] += alpha * amplitudes[row] * amplitudes[column];
                }
            }
            level_alphas.push(alpha);
            level_gammas.push(amplitudes);
            gamma_amplitudes.push(
                resonance.widths[gamma_channel].signum()
                    * (0.5 * resonance.widths[gamma_channel].abs()).sqrt(),
            );
        }

        // X = sqrt(P) (I - R L)^-1 R sqrt(P), W = I + 2iX, U = Omega W Omega.
        let mut system = vec![vec![Complex64::new(0.0, 0.0); size]; size];
        for row in 0..size {
            for column in 0..size {
                let channel_log_derivative = Complex64::new(
                    open[column].shift_minus_boundary,
                    open[column].penetrability,
                );
                system[row][column] = -r_matrix[row][column] * channel_log_derivative;
            }
            system[row][row] += Complex64::new(1.0, 0.0);
        }
        let reduced = solve_complex_matrix(system, r_matrix)?;
        // The eliminated-capture probability 1 - Σ|U|² sits ~1e-13 below 1
        // near threshold — catastrophic cancellation leaves sigma_capture at
        // the f64 noise floor (~1e-3 relative jitter). Recover the level
        // matrix A = (D - ΓᵀLΓ)⁻¹ by Woodbury from the channel solve:
        //   K = (L⁻¹ - R)⁻¹ = L(I - LR)⁻¹ = L + L·reduced·L,
        //   Aγ_c = D⁻¹γ_c + D⁻¹Γᵀ K (ΓD⁻¹γ_c),
        //   1 - Σ|U_c·|² = 4 P_c Σ_λ (γ^γ_λ)² |(Aγ_c)_λ|²
        // — a direct, non-canceling expression for the eliminated capture.
        // The sum over levels is incoherent: Reich-Moore eliminates many
        // photon channels whose amplitudes have random signs, so it is the
        // anti-Hermitian part of A⁻¹ (diagonal, Γγ_λ/2), not one coherent
        // photon amplitude Σ_λ γ^γ_λ (Aγ_c)_λ. The coherent form agreed for a
        // single level but put level-level interference into capture (Cu-63
        // thermal 2.44 b against NJOY's 4.48 b).
        // Only valid when R = ΓαΓᵀ exactly; diagonal channel backgrounds
        // (LBK/KBK) break the factorization, so fall back to the residual.
        let direct_capture = spin_group.backgrounds.is_empty();
        let channel_l: Vec<Complex64> = open
            .iter()
            .map(|channel| Complex64::new(channel.shift_minus_boundary, channel.penetrability))
            .collect();
        let mut kappa = vec![vec![Complex64::new(0.0, 0.0); size]; size];
        for row in 0..size {
            for column in 0..size {
                kappa[row][column] = channel_l[row] * reduced[row][column] * channel_l[column];
            }
            kappa[row][row] += channel_l[row];
        }
        let mut collision = vec![vec![Complex64::new(0.0, 0.0); size]; size];
        for row in 0..size {
            for column in 0..size {
                let x = reduced[row][column]
                    * (open[row].penetrability * open[column].penetrability).sqrt();
                let w = if row == column {
                    Complex64::new(1.0, 0.0) + 2.0 * Complex64::i() * x
                } else {
                    2.0 * Complex64::i() * x
                };
                collision[row][column] = Complex64::from_polar(
                    (open[row].absorption + open[column].absorption).exp(),
                    -(open[row].phase + open[column].phase),
                ) * w;
            }
        }

        let statistical = (2.0 * spin_group.spin.abs() + 1.0)
            / ((2.0 * entrance_pair.spin_a.abs() + 1.0) * (2.0 * entrance_pair.spin_b.abs() + 1.0));
        if !statistical.is_finite() || statistical <= 0.0 {
            return Err("RML spin group has an invalid statistical factor".into());
        }
        for &incoming in &entrance {
            let wave = open[incoming].wave;
            if wave <= 0.0 {
                return Err("RML neutron entrance channel has a nonpositive wave number".into());
            }
            let scale = std::f64::consts::PI / (wave * wave) * statistical;
            let mut explicit_probability = 0.0;
            for outgoing in 0..size {
                let probability = collision[outgoing][incoming].norm_sqr();
                explicit_probability += probability;
                let mt = rml.particle_pairs[open[outgoing].pair].mt;
                if mt == 2 {
                    let delta = if outgoing == incoming { 1.0 } else { 0.0 };
                    result.elastic += scale
                        * (Complex64::new(delta, 0.0) - collision[outgoing][incoming]).norm_sqr();
                } else if mt == 18 {
                    result.fission += scale * probability;
                } else {
                    result.competitive += scale * probability;
                }
            }
            if !explicit_probability.is_finite() || explicit_probability > 1.0 + 5e-9 {
                return Err(format!(
                    "RML collision matrix violates unitarity with explicit probability {explicit_probability}"
                ));
            }
            if direct_capture {
                // t[o] = (Γ D⁻¹ γ_c)_o; s = K t;
                // (Aγ_c)_λ = α_λ (γ_λc + Σ_o γ_λo s_o).
                let mut t = vec![Complex64::new(0.0, 0.0); size];
                for (level, alpha) in level_alphas.iter().enumerate() {
                    let source = level_gammas[level][incoming] * alpha;
                    for (o, item) in t.iter_mut().enumerate() {
                        *item += level_gammas[level][o] * source;
                    }
                }
                let s: Vec<Complex64> = kappa
                    .iter()
                    .map(|row| row.iter().zip(&t).map(|(k, t)| k * t).sum())
                    .collect();
                let mut eliminated = 0.0;
                for (level, alpha) in level_alphas.iter().enumerate() {
                    let mut coupling = Complex64::new(level_gammas[level][incoming], 0.0);
                    for (o, item) in s.iter().enumerate() {
                        coupling += level_gammas[level][o] * item;
                    }
                    eliminated += gamma_amplitudes[level].powi(2) * (alpha * coupling).norm_sqr();
                }
                result.capture += scale
                    * 4.0
                    * open[incoming].penetrability
                    * eliminated
                    * (2.0 * open[incoming].absorption).exp();
            } else {
                result.capture += scale * (1.0 - explicit_probability).max(0.0);
            }
        }
    }
    result.checked("R-matrix-limited reconstruction")
}
