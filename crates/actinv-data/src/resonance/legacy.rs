//! Legacy LRF=1/2/3 (Breit-Wigner and Reich-Moore) reconstruction.

use super::*;

/// Reconstruct one legacy LRF=1/2/3 range at zero Kelvin.
pub fn reconstruct_legacy(range: &ResonanceRange, energy: f64) -> Result<CrossSections, String> {
    if energy <= 0.0 || energy < range.energy_min || energy > range.energy_max {
        return Ok(CrossSections::default());
    }
    let (resolved, reich_moore) = match &range.data {
        RangeData::BreitWigner(value) => (value, false),
        RangeData::ReichMoore(value) => (value, true),
        _ => return Err("range is not a legacy resolved formalism".into()),
    };
    let mut result = CrossSections::default();
    for group in &resolved.groups {
        if group.awri <= 0.0 || group.l < 0 {
            return Err("invalid legacy resolved AWRI or L".into());
        }
        let wave = K_WAVE * group.awri / (group.awri + 1.0) * energy.sqrt();
        let calculated = channel_radius(group.awri);
        let apl = if group.apl == 0.0 {
            resolved.ap
        } else {
            group.apl
        };
        let tabulated_radius = if reich_moore { apl } else { resolved.ap };
        let penetration_radius = match range.naps {
            0 => calculated,
            1 => tabulated_radius,
            // NAPS=2 is defined only with an energy-dependent radius (NRO=1): the
            // constant CONT radius drives penetrability and shift while AP(E) drives
            // the phase shift — the choice the unresolved shielding path makes.
            2 if range.scattering_radius.is_some() => tabulated_radius,
            naps => {
                return Err(format!(
                    "unsupported resolved NAPS={naps}{}",
                    if naps == 2 {
                        " without an energy-dependent scattering radius (NRO=1)"
                    } else {
                        ""
                    }
                ))
            }
        };
        let phase_radius = scattering_radius(range, apl, energy)?;
        let (penetrability, shift) = penetration_shift(group.l, wave * penetration_radius)?;
        let phase = phase_shift(group.l, wave * phase_radius)?;
        let pi_over_k2 = std::f64::consts::PI / (wave * wave);
        // Reich-Moore: the sign of AJ selects the channel spin, and each (J, channel spin) is its own channel with the
        // full g_J, as NJOY RECONR csrmat (kchanl) treats it; AJ >= 0 is one channel, AJ < 0 the other.
        let mut by_spin: BTreeMap<(u64, bool), Vec<&LegacyResonance>> = BTreeMap::new();
        for resonance in &group.resonances {
            by_spin
                .entry((
                    resonance.spin.abs().to_bits(),
                    reich_moore && resonance.spin < 0.0,
                ))
                .or_default()
                .push(resonance);
        }
        for resonances in by_spin.values() {
            let spin = resonances[0].spin.abs();
            let statistical = (2.0 * spin + 1.0) / (2.0 * (2.0 * resolved.spin + 1.0));
            if reich_moore {
                let mut has_fission = false;
                for resonance in resonances {
                    has_fission |= resonance.fission_a != 0.0 || resonance.fission_b != 0.0;
                }
                if has_fission {
                    let mut k_matrix = vec![vec![Complex64::new(0.0, 0.0); 3]; 3];
                    for resonance in resonances {
                        let resonance_wave = K_WAVE * group.awri / (group.awri + 1.0)
                            * resonance.energy.abs().sqrt();
                        let (resonance_penetrability, _) =
                            penetration_shift(group.l, resonance_wave * penetration_radius)?;
                        if resonance_penetrability <= 0.0 {
                            return Err("zero resonance penetrability".into());
                        }
                        let neutron = resonance.neutron * penetrability / resonance_penetrability;
                        let amplitudes = [
                            neutron.sqrt(),
                            resonance.fission_a.signum() * resonance.fission_a.abs().sqrt(),
                            resonance.fission_b.signum() * resonance.fission_b.abs().sqrt(),
                        ];
                        let inverse =
                            Complex64::new(resonance.energy - energy, -0.5 * resonance.capture)
                                .inv();
                        for row in 0..3 {
                            for column in 0..3 {
                                k_matrix[row][column] +=
                                    0.5 * amplitudes[row] * amplitudes[column] * inverse;
                            }
                        }
                    }
                    let mut system = vec![vec![Complex64::new(0.0, 0.0); 3]; 3];
                    let identity = (0..3)
                        .map(|row| {
                            (0..3)
                                .map(|column| {
                                    if row == column {
                                        Complex64::new(1.0, 0.0)
                                    } else {
                                        Complex64::new(0.0, 0.0)
                                    }
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>();
                    for row in 0..3 {
                        for column in 0..3 {
                            system[row][column] =
                                identity[row][column] - Complex64::i() * k_matrix[row][column];
                        }
                    }
                    let w = solve_complex_matrix(system, identity)?;
                    let phase_factor = Complex64::from_polar(1.0, -phase);
                    let collision_00 =
                        phase_factor * (2.0 * w[0][0] - Complex64::new(1.0, 0.0)) * phase_factor;
                    let collision_01 = phase_factor * (2.0 * w[0][1]);
                    let collision_02 = phase_factor * (2.0 * w[0][2]);
                    let total = 2.0 * pi_over_k2 * statistical * (1.0 - collision_00.re);
                    let elastic = pi_over_k2
                        * statistical
                        * (Complex64::new(1.0, 0.0) - collision_00).norm_sqr();
                    let fission = pi_over_k2
                        * statistical
                        * (collision_01.norm_sqr() + collision_02.norm_sqr());
                    let capture = total - elastic - fission;
                    if capture < -1e-9 * total.abs().max(1.0) {
                        return Err("Reich-Moore collision matrix produced negative capture".into());
                    }
                    result.elastic +=
                        elastic - 4.0 * pi_over_k2 * statistical * phase.sin().powi(2);
                    result.fission += fission;
                    result.capture += capture.max(0.0);
                } else {
                    let mut k_matrix = Complex64::new(0.0, 0.0);
                    for resonance in resonances {
                        let resonance_wave = K_WAVE * group.awri / (group.awri + 1.0)
                            * resonance.energy.abs().sqrt();
                        let (resonance_penetrability, _) =
                            penetration_shift(group.l, resonance_wave * penetration_radius)?;
                        if resonance_penetrability <= 0.0 {
                            return Err("zero resonance penetrability".into());
                        }
                        let neutron = resonance.neutron * penetrability / resonance_penetrability;
                        let denominator =
                            Complex64::new(resonance.energy - energy, -0.5 * resonance.capture);
                        k_matrix += 0.5 * neutron / denominator;
                    }
                    let collision_denominator =
                        Complex64::new(1.0, 0.0) - Complex64::i() * k_matrix;
                    let w = Complex64::new(1.0, 0.0) / collision_denominator;
                    let collision = Complex64::from_polar(1.0, -2.0 * phase)
                        * (2.0 * w - Complex64::new(1.0, 0.0));
                    let elastic = pi_over_k2
                        * statistical
                        * (Complex64::new(1.0, 0.0) - collision).norm_sqr();
                    // P10 Amendment E: this is algebraically total-elastic, but it evaluates the small absorption
                    // term directly instead of cancelling two potential-scattering-dominated cross sections.
                    let capture = 4.0 * pi_over_k2 * statistical * k_matrix.im
                        / collision_denominator.norm_sqr();
                    if !capture.is_finite() || capture < 0.0 {
                        return Err(
                            "Reich-Moore scalar collision matrix produced invalid capture".into(),
                        );
                    }
                    result.elastic +=
                        elastic - 4.0 * pi_over_k2 * statistical * phase.sin().powi(2);
                    result.capture += capture;
                }
            } else {
                let mut amplitude = Complex64::new(0.0, 0.0);
                for resonance in resonances {
                    let resonance_wave =
                        K_WAVE * group.awri / (group.awri + 1.0) * resonance.energy.abs().sqrt();
                    let (resonance_penetrability, resonance_shift) =
                        penetration_shift(group.l, resonance_wave * penetration_radius)?;
                    if resonance_penetrability <= 0.0 {
                        return Err("zero resonance penetrability".into());
                    }
                    let neutron = resonance.neutron * penetrability / resonance_penetrability;
                    // GT exceeding the listed components is the competitive
                    // width, whether declared (LRX) or not (the TENDL-2017-era
                    // LRX=0 convention validated above). Field-level rounding
                    // is not a competitive width.
                    let competitive = (resonance.total
                        - resonance.neutron
                        - resonance.capture
                        - resonance.fission_a
                        - width_rounding_tolerance(
                            resonance.total,
                            resonance.neutron + resonance.capture + resonance.fission_a,
                        ))
                    .max(0.0);
                    let total = neutron + resonance.capture + resonance.fission_a + competitive;
                    let shifted_energy = resonance.energy
                        + resonance.neutron * (resonance_shift - shift)
                            / (2.0 * resonance_penetrability);
                    let denominator = (energy - shifted_energy).powi(2) + 0.25 * total * total;
                    result.capture +=
                        pi_over_k2 * statistical * neutron * resonance.capture / denominator;
                    result.fission +=
                        pi_over_k2 * statistical * neutron * resonance.fission_a / denominator;
                    result.competitive +=
                        pi_over_k2 * statistical * neutron * competitive / denominator;
                    if range.lrf == 1 {
                        result.elastic += pi_over_k2
                            * statistical
                            * (neutron * neutron - 2.0 * neutron * total * phase.sin().powi(2)
                                + 2.0 * (energy - shifted_energy) * neutron * (2.0 * phase).sin())
                            / denominator;
                    } else {
                        amplitude +=
                            neutron / Complex64::new(shifted_energy - energy, -0.5 * total);
                    }
                }
                if range.lrf == 2 {
                    let collision = Complex64::from_polar(1.0, -2.0 * phase)
                        * (Complex64::new(1.0, 0.0) + Complex64::i() * amplitude);
                    result.elastic += pi_over_k2
                        * statistical
                        * ((Complex64::new(1.0, 0.0) - collision).norm_sqr()
                            - 4.0 * phase.sin().powi(2));
                }
            }
        }
        result.elastic += pi_over_k2 * f64::from(2 * group.l + 1) * 4.0 * phase.sin().powi(2);
    }
    result.checked("legacy resonance reconstruction")
}
