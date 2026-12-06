//! The `spectrum` section: group fluxes, their structure, rebinning, and named overrides.
use super::*;

/// The `spectrum` section: group structure, flux per group, and an optional total flux.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spectrum {
    #[serde(default = "g709")]
    pub structure: String,
    pub flux_per_group: Vec<f64>,
    /// total projectile flux (particles cm^-2 s^-1); the group values are scaled to it when given
    #[serde(default)]
    pub total: Option<f64>,
    /// ascending group boundaries in eV; required only when `structure` is "custom"
    #[serde(default)]
    pub boundaries_eV: Option<Vec<f64>>,
    /// true when `flux_per_group` is listed highest-energy first, as FISPACT fluxes files are
    #[serde(default)]
    pub descending: bool,
    /// P93: relative statistical error of each group's transport tally, same
    /// length and order as `flux_per_group` (honouring `descending`). Used
    /// only when `uncertainty.channels` requests `"flux"`; accepted and
    /// unused otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_error: Option<Vec<f64>>,
    /// P124 (FISPACT-II `GRPCONVERT`): when present, `flux_per_group` and `boundaries_eV` describe
    /// the spectrum in its *own* groups and `structure` names the library structure it is
    /// converted to inside the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebin: Option<SpectrumRebin>,
    /// First-wall loading in MW m^-2 that the group fluxes correspond to, as recorded in a
    /// FISPACT-II fluxes file. A step's `wall_loading_MW_m2` is scaled against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_loading_MW_m2: Option<f64>,
}

/// Spectrum conversion options (FISPACT-II `GRPCONVERT`, `CNVTYPE`, `LIMGRP`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpectrumRebin {
    /// How flux is distributed inside a source group: `"equal_lethargy"` (default, `CNVTYPE 0`)
    /// or `"equal_energy"` (`CNVTYPE 1`).
    #[serde(default = "equal_lethargy")]
    pub convention: String,
    /// `LIMGRP` lower limit: source flux below it is folded into the first group above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emin_eV: Option<f64>,
    /// `LIMGRP` upper limit: source flux above it is folded into the last group below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emax_eV: Option<f64>,
}
fn equal_lethargy() -> String {
    "equal_lethargy".into()
}

/// One named data replacement (FISPACT-II `OVER`). `kind` selects the sub-keyword:
/// `cross_section` (`ACROSS`: the reaction's one-group collapsed cross section in barns),
/// `cross_section_scale` (a multiplier on that collapsed value), `half_life` (`ALAM`),
/// `cross_section_uncertainty` (`ADCROSS`) and `half_life_uncertainty` (`ADLAM`). The last two
/// take a relative standard uncertainty rather than FISPACT-II's error factor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedOverride {
    /// Explicit nuclide, e.g. `Pu239`; for the cross-section kinds the reaction's target.
    pub nuclide: String,
    pub kind: String,
    /// ENDF reaction number selecting the library rows; required by the cross-section kinds and
    /// forbidden for the half-life kinds. (FISPACT-II selects by daughter; a reaction's MT is the
    /// unambiguous equivalent, and MT 18 is its `Fission`.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mt: Option<i32>,
    pub value: f64,
    /// Time unit of a `half_life` value (`s` by default; any `schedule` duration unit, including
    /// FISPACT-II's `SECS`, `MINS`, `HOURS`, `DAYS`, `YEARS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
}

impl NamedOverride {
    /// The override kinds a spec accepts.
    pub const KINDS: [&'static str; 5] = [
        "cross_section",
        "cross_section_scale",
        "half_life",
        "cross_section_uncertainty",
        "half_life_uncertainty",
    ];

    pub(crate) fn is_cross_section_value(&self) -> bool {
        matches!(self.kind.as_str(), "cross_section" | "cross_section_scale")
    }

    /// The `half_life` value in seconds.
    pub fn half_life_seconds(&self) -> Result<f64, String> {
        let units = self.units.as_deref().unwrap_or("s");
        let seconds = self.value * parse_duration(&format!("1 {units}"))?;
        if !seconds.is_finite() || seconds <= 0.0 {
            return Err(format!(
                "override half_life for '{}' must be a finite positive time",
                self.nuclide
            ));
        }
        Ok(seconds)
    }
}

/// The zero-flux, single-group spectrum a decay-only spec may leave out.
pub(super) fn placeholder_spectrum() -> Spectrum {
    Spectrum {
        structure: "custom".into(),
        flux_per_group: vec![0.0],
        total: None,
        boundaries_eV: Some(vec![1.0, 2.0]),
        descending: false,
        relative_error: None,
        rebin: None,
        wall_loading_MW_m2: None,
    }
}

impl Spectrum {
    /// Whether this is the zero-flux stand-in an omitted `spectrum` deserializes to.
    pub(crate) fn is_placeholder(&self) -> bool {
        let stand_in = placeholder_spectrum();
        self.structure == stand_in.structure
            && self.flux_per_group == stand_in.flux_per_group
            && self.boundaries_eV == stand_in.boundaries_eV
            && self.total.is_none()
            && !self.descending
            && self.relative_error.is_none()
            && self.rebin.is_none()
            && self.wall_loading_MW_m2.is_none()
    }

    /// A positive declared `total` needs a group shape to scale; an all-zero shape
    /// would silently discard it and turn the run into pure decay.
    pub(super) fn check_total_has_shape(&self, label: &str) -> Result<(), String> {
        if self.total.is_some_and(|total| total > 0.0)
            && self.flux_per_group.iter().sum::<f64>() <= 0.0
        {
            return Err(format!(
                "{label}.total is positive but flux_per_group sums to zero: there is no shape to scale"
            ));
        }
        Ok(())
    }

    /// Structure check of a schedule-step spectrum against the projectile of the library the step runs on:
    /// the named structure must suit the projectile (the FISPACT-II standard structures such as fispact-709 are
    /// neutron grids, fispact-162 every other projectile's), the flux count must match it, and a custom
    /// structure needs matching ascending boundaries.
    pub(super) fn check_structure_for(
        &self,
        projectile: Projectile,
        label: &str,
    ) -> Result<(), String> {
        if self.structure == "custom" {
            let boundaries = self
                .boundaries_eV
                .as_ref()
                .ok_or_else(|| format!("{label} custom structure needs boundaries_eV"))?;
            if boundaries.len() != self.flux_per_group.len() + 1 {
                return Err(format!(
                    "{label} boundaries_eV has {} entries; {} groups need {}",
                    boundaries.len(),
                    self.flux_per_group.len(),
                    self.flux_per_group.len() + 1
                ));
            }
            if boundaries.iter().any(|value| !value.is_finite())
                || boundaries.windows(2).any(|w| w[1] <= w[0])
            {
                return Err(format!(
                    "{label} boundaries_eV must be finite and strictly ascending"
                ));
            }
            return Ok(());
        }
        let (base_name, refine) = match self.structure.rsplit_once('x') {
            Some((base, count)) => match count.parse::<usize>() {
                Ok(count) => (base, Some(count)),
                Err(_) => (self.structure.as_str(), None),
            },
            None => (self.structure.as_str(), None),
        };
        if let Some(count) = refine {
            if !(2..=64).contains(&count) {
                return Err(format!(
                    "{label} structure refinement must be in 2..=64, got {count}"
                ));
            }
        }
        let factor = refine.unwrap_or(1);
        // The same registry as the base spectrum: every FISPACT-II standard neutron structure, and the
        // CCFE-162 grid for the other projectiles.
        let (groups, neutron_grid) = match base_name {
            "fispact-162" => (162 * factor, false),
            value => match actinv_data::groups::GroupStructure::named(value)? {
                Some(base) if actinv_data::groups::GroupStructure::is_neutron_named(value) => {
                    (base.groups() * factor, true)
                }
                _ => return Err(format!("unknown {label} structure '{value}'")),
            },
        };
        if neutron_grid != projectile.is_neutron() {
            return Err(format!(
                "{label} structure '{}' does not suit the {} projectile of the step's library",
                self.structure,
                projectile.name()
            ));
        }
        if self.flux_per_group.len() != groups {
            return Err(format!(
                "{label} structure '{}' requires {groups} flux values, got {}",
                self.structure,
                self.flux_per_group.len()
            ));
        }
        Ok(())
    }

    /// Group fluxes in ascending-energy order, scaled to `total` when given.
    pub fn ascending_flux(&self) -> Vec<f64> {
        let mut f = self.flux_per_group.clone();
        if self.descending {
            f.reverse();
        }
        if let Some(t) = self.total {
            let s: f64 = f.iter().sum();
            if s > 0.0 {
                let k = t / s;
                // Keep ordinary spectra bit-compatible. Finite shape values
                // can nevertheless overflow their sum, or overflow/underflow
                // the multiplier even when every desired group is finite.
                let ordinary = s.is_finite()
                    && k.is_finite()
                    && (k.is_normal() || t == 0.0)
                    && f.iter().all(|value| (value * k).is_finite());
                if ordinary {
                    for v in &mut f {
                        *v *= k;
                    }
                } else {
                    let largest = f.iter().copied().fold(0.0, f64::max);
                    let scaled_sum: f64 = f.iter().map(|value| value / largest).sum();
                    let scaled_total = t / scaled_sum;
                    let multiplier = scaled_total / largest;
                    for value in &mut f {
                        // A representable common multiplier retains tiny
                        // components that value/largest could underflow away.
                        let multiplied = *value * multiplier;
                        *value = if multiplier.is_normal() && multiplied.is_finite() {
                            multiplied
                        } else {
                            (*value / largest) * scaled_total
                        };
                    }
                }
            }
        }
        f
    }

    /// P93: `relative_error` in ascending-energy order (honouring
    /// `descending`, like `ascending_flux`). `total` scaling never touches a
    /// *relative* error, so it is not rescaled here.
    pub fn ascending_relative_error(&self) -> Option<Vec<f64>> {
        self.relative_error.as_ref().map(|errors| {
            let mut e = errors.clone();
            if self.descending {
                e.reverse();
            }
            e
        })
    }

    /// The flux the solver uses, in ascending library-group order. Without `rebin` this is
    /// `ascending_flux()`; with it, the supplied spectrum is first clipped to the `LIMGRP`
    /// limits, then distributed onto the named destination structure under the declared
    /// convention. The second element is the conversion record the ledger carries.
    pub fn resolved_flux(
        &self,
        scope: &str,
    ) -> Result<(Vec<f64>, Option<serde_json::Value>), String> {
        let Some(rebin) = &self.rebin else {
            return Ok((self.ascending_flux(), None));
        };
        let destination = actinv_data::groups::GroupStructure::resolve_named(&self.structure)?
            .ok_or_else(|| {
                format!(
                    "{scope}.rebin needs a named library structure in {scope}.structure, got '{}'",
                    self.structure
                )
            })?;
        let source_boundaries = self.boundaries_eV.as_ref().ok_or_else(|| {
            format!("{scope}.rebin needs the source groups in {scope}.boundaries_eV")
        })?;
        let clipped = crate::flux::clip_spectrum_range(
            source_boundaries,
            &self.ascending_flux(),
            rebin.emin_eV,
            rebin.emax_eV,
        )
        .map_err(|error| format!("{scope}.rebin: {error}"))?;
        let converted = match rebin.convention.as_str() {
            "equal_lethargy" => crate::flux::rebin_equal_lethargy(
                &clipped.boundaries,
                &clipped.flux_per_group,
                &destination.boundaries_ev,
            ),
            "equal_energy" => crate::flux::rebin_equal_energy(
                &clipped.boundaries,
                &clipped.flux_per_group,
                &destination.boundaries_ev,
            ),
            other => return Err(format!("unknown {scope}.rebin.convention '{other}'")),
        }
        .map_err(|error| format!("{scope}.rebin: {error}"))?;
        if converted.source_total > 0.0 && converted.destination_total <= 0.0 {
            return Err(format!(
                "{scope}.rebin: none of the supplied flux lands in the destination structure '{}' \
                 ({} below it, {} above it); the run would be pure decay",
                self.structure, converted.underflow, converted.overflow
            ));
        }
        let record = serde_json::json!({
            "scope": scope,
            "convention": rebin.convention,
            "cnvtype": if rebin.convention == "equal_energy" { 1 } else { 0 },
            "destination_structure": self.structure,
            "source_groups": self.flux_per_group.len(),
            "destination_groups": converted.flux_per_group.len(),
            "emin_eV": rebin.emin_eV,
            "emax_eV": rebin.emax_eV,
            "limit_flux_moved_from_below": clipped.moved_from_below,
            "limit_flux_moved_from_above": clipped.moved_from_above,
            "source_total": converted.source_total,
            "destination_total": converted.destination_total,
            "outside_destination_below": converted.underflow,
            "outside_destination_above": converted.overflow,
            "flux_conservation_residual": converted.relative_closure,
            "exact_grid": converted.exact_grid,
        });
        Ok((converted.flux_per_group, Some(record)))
    }

    /// Structural checks of the P124 spectrum fields (`wall_loading_MW_m2`, `rebin`) that do not
    /// need the destination's flux values.
    pub(super) fn check_rebin(&self, label: &str) -> Result<(), String> {
        if self
            .wall_loading_MW_m2
            .is_some_and(|wall| !wall.is_finite() || wall <= 0.0)
        {
            return Err(format!(
                "{label}.wall_loading_MW_m2 must be finite and positive"
            ));
        }
        let Some(rebin) = &self.rebin else {
            return Ok(());
        };
        match rebin.convention.as_str() {
            "equal_lethargy" | "equal_energy" => {}
            other => return Err(format!("unknown {label}.rebin.convention '{other}'")),
        }
        for (name, limit) in [("emin_eV", rebin.emin_eV), ("emax_eV", rebin.emax_eV)] {
            if limit.is_some_and(|value| !value.is_finite() || value <= 0.0) {
                return Err(format!("{label}.rebin.{name} must be finite and positive"));
            }
        }
        if let (Some(low), Some(high)) = (rebin.emin_eV, rebin.emax_eV) {
            if low >= high {
                return Err(format!("{label}.rebin.emin_eV must be below emax_eV"));
            }
        }
        if self.structure == "custom" {
            return Err(format!(
                "{label}.rebin converts to a library structure: {label}.structure must name one, not 'custom'"
            ));
        }
        if self.relative_error.is_some() {
            return Err(format!(
                "{label}.relative_error cannot accompany {label}.rebin: it is indexed by the \
                 supplied groups, not the library's"
            ));
        }
        let boundaries = self.boundaries_eV.as_ref().ok_or_else(|| {
            format!("{label}.rebin needs the source groups in {label}.boundaries_eV")
        })?;
        if boundaries.len() != self.flux_per_group.len() + 1 {
            return Err(format!(
                "{label}.boundaries_eV has {} entries; {} source groups need {}",
                boundaries.len(),
                self.flux_per_group.len(),
                self.flux_per_group.len() + 1
            ));
        }
        if boundaries
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
            || boundaries.windows(2).any(|pair| pair[1] <= pair[0])
        {
            return Err(format!(
                "{label}.boundaries_eV must be finite, positive and strictly ascending"
            ));
        }
        // the limits are a pure function of the declared source groups: a limit that lies at or
        // beyond the whole spectrum is known now, not at run time
        crate::flux::clip_spectrum_range(
            boundaries,
            &self.flux_per_group,
            rebin.emin_eV,
            rebin.emax_eV,
        )
        .map_err(|error| format!("{label}.rebin: {error}"))?;
        Ok(())
    }
}
fn g709() -> String {
    "fispact-709".into()
}

impl Spec {
    /// Group fluxes in ascending-energy order, scaled to `total` when given: the spectrum as
    /// supplied, before any `rebin` conversion onto the library's groups.
    pub fn flux_ascending(&self) -> Vec<f64> {
        self.spectrum.ascending_flux()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spectrum(structure: &str, flux: Vec<f64>) -> Spectrum {
        Spectrum {
            structure: structure.into(),
            flux_per_group: flux,
            total: None,
            boundaries_eV: None,
            descending: false,
            relative_error: None,
            rebin: None,
            wall_loading_MW_m2: None,
        }
    }

    fn custom(flux: Vec<f64>, boundaries: Vec<f64>) -> Spectrum {
        Spectrum {
            boundaries_eV: Some(boundaries),
            ..spectrum("custom", flux)
        }
    }

    fn rebinned(flux: Vec<f64>, boundaries: Vec<f64>) -> Spectrum {
        Spectrum {
            boundaries_eV: Some(boundaries),
            rebin: Some(SpectrumRebin {
                convention: "equal_lethargy".into(),
                emin_eV: None,
                emax_eV: None,
            }),
            ..spectrum("fispact-709", flux)
        }
    }

    fn half_life(value: f64, units: Option<&str>) -> NamedOverride {
        NamedOverride {
            nuclide: "Fe55".into(),
            kind: "half_life".into(),
            mt: None,
            value,
            units: units.map(str::to_owned),
        }
    }

    #[test]
    fn omitted_structure_defaults_to_the_709_group_grid() {
        let parsed: Spectrum = serde_json::from_str(r#"{"flux_per_group": [1.0]}"#).unwrap();
        assert_eq!(parsed.structure, "fispact-709");
    }

    #[test]
    fn half_life_converts_units_and_rejects_nonfinite_or_nonpositive_times() {
        assert_eq!(half_life(2.0, Some("d")).half_life_seconds(), Ok(172_800.0));
        assert_eq!(half_life(5.0, None).half_life_seconds(), Ok(5.0));
        for bad in [f64::INFINITY, f64::NAN, 0.0, -3.0] {
            let error = half_life(bad, None).half_life_seconds().unwrap_err();
            assert!(error.contains("finite positive time"), "{bad}: {error}");
        }
        assert!(half_life(1.0, Some("fortnight"))
            .half_life_seconds()
            .unwrap_err()
            .contains("unknown time unit"));
    }

    #[test]
    fn positive_total_needs_a_nonzero_shape_but_zero_total_does_not() {
        let mut flat = spectrum("custom", vec![0.0]);
        flat.total = Some(0.0);
        flat.check_total_has_shape("spectrum").unwrap();
        flat.total = Some(1.0e10);
        let error = flat.check_total_has_shape("spectrum").unwrap_err();
        assert!(error.contains("spectrum.total is positive"), "{error}");
        assert!(error.contains("no shape to scale"), "{error}");
        flat.flux_per_group = vec![0.5];
        flat.check_total_has_shape("spectrum").unwrap();
    }

    #[test]
    fn custom_structure_needs_finite_strictly_ascending_boundaries() {
        let good = custom(vec![1.0, 1.0], vec![1.0, 2.0, 3.0]);
        good.check_structure_for(Projectile::Neutron, "step")
            .unwrap();
        // a non-finite boundary alone is refused (NaN and descending comparisons are false)
        let error = custom(vec![1.0, 1.0], vec![1.0, f64::NAN, 3.0])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(error.contains("finite and strictly ascending"), "{error}");
        let error = custom(vec![1.0, 1.0], vec![1.0, f64::INFINITY, f64::INFINITY])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(error.contains("finite and strictly ascending"), "{error}");
        // a finite but non-ascending list alone is refused
        let error = custom(vec![1.0, 1.0], vec![1.0, 3.0, 2.0])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(error.contains("finite and strictly ascending"), "{error}");
        // the count rule
        let error = custom(vec![1.0, 1.0], vec![1.0, 2.0])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(error.contains("2 groups need 3"), "{error}");
        assert!(spectrum("custom", vec![1.0])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err()
            .contains("needs boundaries_eV"));
    }

    #[test]
    fn refined_162_structure_counts_162_times_the_refinement_groups() {
        let ok = spectrum("fispact-162x2", vec![1.0; 324]);
        ok.check_structure_for(Projectile::Proton, "step").unwrap();
        let error = spectrum("fispact-162x2", vec![1.0; 162])
            .check_structure_for(Projectile::Proton, "step")
            .unwrap_err();
        assert!(
            error.contains("requires 324 flux values, got 162"),
            "{error}"
        );
        // the unrefined grid is 162 groups, and a neutron projectile does not suit it
        spectrum("fispact-162", vec![1.0; 162])
            .check_structure_for(Projectile::Proton, "step")
            .unwrap();
        let error = spectrum("fispact-162", vec![1.0; 162])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(error.contains("does not suit"), "{error}");
        // the 709 grid is a neutron structure
        spectrum("fispact-709", vec![1.0; 709])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap();
        let error = spectrum("not-a-grid", vec![1.0])
            .check_structure_for(Projectile::Neutron, "step")
            .unwrap_err();
        assert!(
            error.contains("unknown step structure 'not-a-grid'"),
            "{error}"
        );
    }

    #[test]
    fn ascending_flux_reverses_descending_input_and_scales_to_total() {
        let mut shaped = custom(vec![1.0, 3.0], vec![1.0, 2.0, 3.0]);
        shaped.descending = true;
        shaped.total = Some(8.0);
        // reversed to [3, 1], sum 4, factor 2
        assert_eq!(shaped.ascending_flux(), vec![6.0, 2.0]);
        // an all-zero shape cannot be scaled and stays zero
        let mut empty = custom(vec![0.0, 0.0], vec![1.0, 2.0, 3.0]);
        empty.total = Some(5.0);
        assert_eq!(empty.ascending_flux(), vec![0.0, 0.0]);
    }

    #[test]
    fn ascending_flux_falls_back_when_the_scaled_group_overflows() {
        // The shape sums to 1e300, so the factor to 1e308 is 1e8, but 2e300 * 1e8 overflows: the
        // ordinary scaling is refused and the normalised fallback runs, which carries the
        // overflow through as signed infinities instead of returning a half-scaled vector.
        let mut overflowing = custom(vec![2.0e300, -1.0e300], vec![1.0, 2.0, 3.0]);
        overflowing.total = Some(1.0e308);
        assert_eq!(
            overflowing.ascending_flux(),
            vec![f64::INFINITY, f64::NEG_INFINITY]
        );
    }

    #[test]
    fn rebin_with_no_source_flux_is_not_an_error() {
        let silent = rebinned(vec![0.0, 0.0, 0.0], vec![1.0, 10.0, 100.0, 1000.0]);
        let (flux, record) = silent.resolved_flux("spectrum").unwrap();
        assert_eq!(flux.len(), 709);
        assert!(flux.iter().all(|value| *value == 0.0));
        assert!(record.is_some());
        // flux that lands outside the destination grid is an error
        let lost = rebinned(vec![1.0, 1.0, 1.0], vec![1.0e-12, 1.0e-11, 1.0e-10, 1.0e-9]);
        let error = lost.resolved_flux("spectrum").unwrap_err();
        assert!(error.contains("none of the supplied flux lands"), "{error}");
    }

    #[test]
    fn rebin_checks_name_the_offending_field() {
        let mut wall = rebinned(vec![1.0, 1.0, 1.0], vec![1.0, 10.0, 100.0, 1000.0]);
        wall.check_rebin("spectrum").unwrap();
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            wall.wall_loading_MW_m2 = Some(bad);
            let error = wall.check_rebin("spectrum").unwrap_err();
            assert!(
                error.contains("spectrum.wall_loading_MW_m2 must be finite and positive"),
                "{bad}: {error}"
            );
        }
        let mut limits = rebinned(vec![1.0, 1.0, 1.0], vec![1.0, 10.0, 100.0, 1000.0]);
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            limits.rebin.as_mut().unwrap().emin_eV = Some(bad);
            let error = limits.check_rebin("spectrum").unwrap_err();
            assert!(
                error.contains("spectrum.rebin.emin_eV must be finite and positive"),
                "{bad}: {error}"
            );
        }
        limits.rebin.as_mut().unwrap().emin_eV = None;
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            limits.rebin.as_mut().unwrap().emax_eV = Some(bad);
            let error = limits.check_rebin("spectrum").unwrap_err();
            assert!(
                error.contains("spectrum.rebin.emax_eV must be finite and positive"),
                "{bad}: {error}"
            );
        }
    }

    #[test]
    fn rebin_source_boundaries_must_be_finite_positive_and_ascending() {
        for boundaries in [
            vec![1.0, f64::INFINITY],
            vec![f64::NAN, 10.0],
            vec![-1.0, 10.0],
            vec![10.0, 1.0],
        ] {
            let error = rebinned(vec![1.0], boundaries)
                .check_rebin("spectrum")
                .unwrap_err();
            assert!(
                error.contains(
                    "spectrum.boundaries_eV must be finite, positive and strictly ascending"
                ),
                "{error}"
            );
        }
    }

    #[test]
    fn flux_ascending_of_a_spec_uses_the_spectrum_order_and_total() {
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "spec": "actinv-spec-1",
            "decay": {"primary": "decay.endf"},
            "material": {"composition": {"FE": 100.0}},
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 2.0, 3.0],
                "flux_per_group": [1.0, 3.0],
                "descending": true,
                "total": 8.0,
            },
            "schedule": [{"dt": "1 s", "flux": 1.0}],
        }))
        .unwrap();
        assert_eq!(spec.flux_ascending(), vec![6.0, 2.0]);
    }
}
