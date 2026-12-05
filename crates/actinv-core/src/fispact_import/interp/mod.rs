//! The interpreter: runs the parsed commands in order, builds the spec and the per-keyword report.
//!
//! The state and the dispatcher live here; keyword handlers, the end-of-deck settling and `finish`
//! are `impl Interp` blocks in the submodules.

mod finish;
mod handlers_data;
mod handlers_inventory;
mod handlers_output;
mod settle;

use super::*;
#[derive(Debug, Clone)]
struct Entry {
    keyword: String,
    line: usize,
    phase: Phase,
    status: Status,
    detail: String,
    args: String,
}

#[derive(Clone)]
enum MaterialDef {
    Mass {
        total_g: f64,
        elements: BTreeMap<String, f64>,
    },
    Fuel {
        total_g: f64,
        atoms_per_g: BTreeMap<String, f64>,
    },
}

#[derive(Clone)]
struct Pending {
    value: f64,
    unit: &'static str,
    line: usize,
    /// what fixed the irradiation level when the TIME was read
    drive: Drive,
    /// the TIME's report entry, which says so when the interval never runs
    entry: Option<usize>,
}

/// What fixes the irradiation level while a step runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drive {
    /// FLUX: projectiles cm^-2 s^-1; 0 is cooling
    Flux(f64),
    /// POWER: kerma heating power density, W cm^-3
    Power(f64),
    /// WALL: first-wall loading, MW m^-2
    Wall(f64),
}

impl Drive {
    pub(super) fn irradiates(self) -> bool {
        match self {
            Drive::Flux(value) | Drive::Power(value) | Drive::Wall(value) => value > 0.0,
        }
    }
}

#[derive(Clone)]
struct StepRec {
    dt: String,
    drive: Drive,
    line: usize,
    flag: &'static str,
    /// element -> fraction of its atoms kept at the start of the step (PARTITION)
    partition: Option<BTreeMap<String, f64>>,
}

/// One OVER replacement, in the spec `overrides` vocabulary.
#[derive(Debug, Clone, PartialEq)]
struct OverrideRec {
    nuclide: String,
    kind: &'static str,
    mt: Option<i32>,
    value: f64,
    units: Option<&'static str>,
}

/// The deck's photon-side keywords, assembled into spec `photon` in `finish`.
#[derive(Default, Clone)]
struct PhotonRec {
    group_structure: Option<&'static str>,
    point_source_m: Option<f64>,
    bremsstrahlung: Vec<String>,
    /// the GROUP entry, superseded when READGG gives its own boundaries
    group_entry: Option<usize>,
    noxray: Seen,
    spek: Seen,
    readgg: Seen,
    /// settled in `finish`: READGG's boundaries (ascending eV), SPEK and NOXRAY
    boundaries: Option<Vec<f64>>,
    estimate_missing: bool,
    exclude_xrays: bool,
}

/// ALLDISPEN and ATDISPEN, settled in `finish` against `--damage` and the deck's elements.
#[derive(Default, Clone)]
struct DamageRec {
    /// the last ALLDISPEN energy
    all: Option<f64>,
    /// ATDISPEN energies by element; a later value replaces an earlier one
    atoms: BTreeMap<String, f64>,
    entries: Vec<usize>,
}

/// GRPCONVERT, CNVTYPE and LIMGRP, each with the report entry that `finish` settles.
#[derive(Default, Clone)]
struct RebinRec {
    grpconvert: Option<(Vec<f64>, Option<usize>)>,
    cnvtype: Option<(u8, Option<usize>)>,
    limgrp: Option<(f64, f64, Option<usize>)>,
}

/// The report entries of a keyword that `finish` settles once the whole deck is known; `None` until
/// the keyword is read. A repeat adds its entry to the list (a loop body logs only once).
type Seen = Option<Vec<usize>>;

fn mark_seen(slot: &mut Seen, entry: Option<usize>) {
    slot.get_or_insert_with(Vec::new).extend(entry);
}

/// A FISYIELD or FISCHOOSE nuclide list: the declared count and the nuclides as `(name, ZA, LISO)`.
pub(super) type NuclideList = (i64, Vec<(String, i32, i32)>);

/// The deck's fission keywords, settled in `finish` against the `--fission-yields` files.
#[derive(Default, Clone)]
struct FissionRec {
    use_fission: Seen,
    nofiss: Seen,
    cumulative: Seen,
    /// FISYIELD: the last list read, with its entries
    yield_parents: Option<(NuclideList, Vec<usize>)>,
    /// FISCHOOSE: the last list read, with its entries
    choose: Option<(Vec<String>, Vec<usize>)>,
}

/// SSFGEOMETRY's target: shape name, length and cylinder height in cm.
#[derive(Clone)]
struct GeometryRec {
    shape: &'static str,
    length_cm: f64,
    height_cm: Option<f64>,
}

/// The deck's self-shielding keywords, settled in `finish` against `--resonance` and
/// `--self-shielding-table`.
#[derive(Default, Clone)]
struct ShieldRec {
    geometry: Option<(GeometryRec, Vec<usize>)>,
    probtable: Seen,
    /// SSFCHOOSE: element or nuclide names
    choose: Option<(Vec<String>, Vec<usize>)>,
    mass: Seen,
    fuel: Seen,
    /// SSFDILUTION: nuclide -> FISPACT-II group number (1 = highest energy) -> dilution in barns
    dilution: Option<(DilutionRows, Vec<usize>)>,
}

/// SSFDILUTION rows: nuclide -> FISPACT-II group number -> dilution in barns.
type DilutionRows = BTreeMap<String, BTreeMap<u64, f64>>;

/// The deck's uncertainty-side keywords, settled in `finish` once the uncertainty block is known.
#[derive(Default, Clone)]
struct UncertaintyRec {
    /// UNCTYPE: 1 cross sections, 2 half-lives, 3 both; the last one read applies
    unctype: Option<(i64, Vec<usize>)>,
    /// SENSITIVITY SIGMA
    sensitivity: Seen,
    /// MCSAMPLE and MCSEED
    sampling: Vec<usize>,
    /// ERROR entries and the cross-section uncertainty overrides they ask for
    error_entries: Vec<usize>,
    error_overrides: Vec<OverrideRec>,
}

#[derive(Clone)]
pub(super) struct Interp<'a> {
    ctx: &'a ImportContext,
    entries: Vec<Entry>,
    recording: bool,
    title: String,
    material: Option<MaterialDef>,
    density: Option<f64>,
    projectile: Projectile,
    ebins: Option<usize>,
    current: Drive,
    total_flux: Option<f64>,
    pending: Option<Pending>,
    steps: Vec<StepRec>,
    pending_partition: BTreeMap<String, f64>,
    partition_entries: Vec<usize>,
    wall_entries: Vec<usize>,
    power_line: Option<usize>,
    overrides: Vec<OverrideRec>,
    photon: PhotonRec,
    damage: DamageRec,
    /// the report entry of the DOSE 2 that set `photon.point_source_m`
    dose_entry: Option<usize>,
    rebin: RebinRec,
    fission: FissionRec,
    shield: ShieldRec,
    unc: UncertaintyRec,
    pathway_targets: Vec<String>,
    pathway_entries: Vec<usize>,
    a2_line: Option<usize>,
    zero_line: Option<usize>,
    iuncer: i64,
    uncert_entry: Option<usize>,
    noerror: bool,
    min_atoms: Option<f64>,
    include_stable: Option<bool>,
    dominant_top: Option<u64>,
    ended: bool,
}

fn drive_text(drive: Drive) -> String {
    match drive {
        Drive::Flux(value) => format!("flux {value:e} cm^-2 s^-1"),
        Drive::Power(value) => format!("power {value:e} W cm^-3"),
        Drive::Wall(value) => format!("wall loading {value:e} MW m^-2"),
    }
}

/// The report text of a TIME that no output keyword ran: it is not in the schedule.
fn lost_time_detail(lost: &Pending, replaced_on: Option<usize>) -> String {
    let cause = match replaced_on {
        Some(line) => {
            format!("the TIME on line {line} replaced it before an ATOMS, STEP or SPECTRUM ran it")
        }
        None => "no ATOMS, STEP or SPECTRUM follows it".to_string(),
    };
    format!(
        "this interval never ran ({cause}) and is missing from the schedule: {} {} at {}. A TIME runs at the next ATOMS, STEP or SPECTRUM; put one after it if the interval should run",
        lost.value,
        lost.unit,
        drive_text(lost.drive)
    )
}

impl<'a> Interp<'a> {
    pub(super) fn new(ctx: &'a ImportContext) -> Self {
        Interp {
            ctx,
            entries: Vec::new(),
            recording: true,
            title: String::new(),
            material: None,
            density: None,
            projectile: Projectile::Neutron,
            ebins: None,
            current: Drive::Flux(0.0),
            total_flux: None,
            pending: None,
            steps: Vec::new(),
            pending_partition: BTreeMap::new(),
            partition_entries: Vec::new(),
            wall_entries: Vec::new(),
            power_line: None,
            overrides: Vec::new(),
            photon: PhotonRec::default(),
            damage: DamageRec::default(),
            dose_entry: None,
            rebin: RebinRec::default(),
            fission: FissionRec::default(),
            shield: ShieldRec::default(),
            unc: UncertaintyRec::default(),
            pathway_targets: Vec::new(),
            pathway_entries: Vec::new(),
            a2_line: None,
            zero_line: None,
            iuncer: 0,
            uncert_entry: None,
            noerror: false,
            min_atoms: None,
            include_stable: None,
            dominant_top: None,
            ended: false,
        }
    }

    pub(super) fn log(
        &mut self,
        cmd: &Command,
        status: Status,
        detail: impl Into<String>,
    ) -> Option<usize> {
        if !self.recording {
            return None;
        }
        let mut args = cmd.args.join(" ");
        if args.chars().count() > 80 {
            args = args.chars().take(80).collect::<String>() + "...";
        }
        self.entries.push(Entry {
            keyword: cmd.keyword.clone(),
            line: cmd.line,
            phase: cmd.phase,
            status,
            detail: detail.into(),
            args,
        });
        Some(self.entries.len() - 1)
    }

    pub(super) fn run_nodes(&mut self, nodes: &[Node], record: bool) -> Result<(), String> {
        for node in nodes {
            match node {
                Node::Cmd(cmd) => {
                    self.recording = record;
                    self.apply(cmd)?;
                }
                Node::Pulse { cmd, count, body } => {
                    self.recording = record;
                    let detail = if *count == 0 {
                        "zero repetitions: the loop body does not run; its keywords are listed so that nothing is dropped silently, and have no effect".to_string()
                    } else {
                        format!("loop body expanded {count} times into explicit schedule steps")
                    };
                    self.log(cmd, Status::Mapped, detail);
                    if *count == 0 && record {
                        self.report_skipped_body(cmd, body);
                    }
                    for repeat in 0..*count {
                        // keywords inside the loop are reported once, not once per repetition
                        self.run_nodes(body, record && repeat == 0)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The keywords of a `PULSE 0` body get report entries, but the body changes nothing: it is
    /// interpreted once, and every effect on the schedule and the spec is undone.
    pub(super) fn report_skipped_body(&mut self, cmd: &Command, body: &[Node]) {
        let saved = self.clone();
        let before = self.entries.len();
        let outcome = self.run_nodes(body, true);
        let mut added = self.entries.split_off(before);
        *self = saved;
        for entry in &mut added {
            if entry.detail == DEFERRED_DETAIL {
                // a deferred keyword is settled when the deck ends, which a skipped body never reaches
                entry.detail = "inside a PULSE 0 body: skipped, no effect on the problem".into();
            } else {
                entry
                    .detail
                    .push_str(" (inside a PULSE 0 body: skipped, no effect on the problem)");
            }
        }
        self.entries.extend(added);
        if let Err(reason) = outcome {
            self.recording = true;
            self.log(
                cmd,
                Status::Unsupported,
                format!("the skipped loop body is not valid: {reason}"),
            );
        }
    }

    pub(super) fn library_is_explicit(&self) -> bool {
        self.ctx.library.is_some()
    }

    pub(super) fn apply(&mut self, cmd: &Command) -> Result<(), String> {
        if !cmd.known {
            self.log(
                cmd,
                Status::Unsupported,
                "unknown to this importer (a misspelling, a keyword from another FISPACT-II release, or one it does not cover); it cannot tell what it was meant to do",
            );
            return Ok(());
        }
        match cmd.keyword.as_str() {
            "FISPACT" => {
                if let Some(title) = cmd.args.first() {
                    self.title = title.clone();
                }
                self.log(cmd, Status::Mapped, "title -> spec.title");
            }
            "END" => {
                self.ended = true;
                self.log(
                    cmd,
                    Status::Noted,
                    "end of the deck; later lines are ignored, as in FISPACT-II",
                );
            }
            "MASS" => self.apply_mass(cmd)?,
            "FUEL" => self.apply_fuel(cmd)?,
            "DENSITY" => {
                let density = arg_number(cmd, 0, "density (g/cm3)")?;
                self.density = Some(density);
                self.log(
                    cmd,
                    Status::Noted,
                    "written to material.density_g_cm3 only when POWER needs it (power_W_cm3); otherwise FISPACT-II uses it for per-volume output only and it is left unset so a converted problem stays identical to a hand-written one",
                );
            }
            "DOSE" => self.apply_dose(cmd)?,
            "GROUP" => self.apply_group(cmd),
            "BREMSSTRAHLUNG" => self.apply_bremsstrahlung(cmd),
            "FLUX" => {
                let flux = arg_number(cmd, 0, "flux (n/cm2/s)")?;
                if flux < 0.0 {
                    return Err(format!("line {}: FLUX must not be negative", cmd.line));
                }
                self.current = Drive::Flux(flux);
                if flux > 0.0 && self.total_flux.is_none() {
                    self.total_flux = Some(flux);
                }
                self.log(
                    cmd,
                    Status::Mapped,
                    "schedule flux multiplier = value / spectrum.total (the first positive FLUX); 0 is cooling",
                );
            }
            "ZERO" => {
                let detail = if self.zero_line.is_some() {
                    "FISPACT-II allows ZERO once; a repeat only keeps the flux at zero"
                } else {
                    "start of cooling: flux set to zero (as in FISPACT-II); the schedule carries elapsed time"
                };
                if self.zero_line.is_none() {
                    self.zero_line = Some(cmd.line);
                }
                self.current = Drive::Flux(0.0);
                self.log(cmd, Status::Mapped, detail);
            }
            "POWER" => self.apply_power(cmd),
            "WALL" => self.apply_wall(cmd),
            "PARTITION" => self.apply_partition(cmd),
            "OVER" => self.apply_over(cmd),
            "GRPCONVERT" | "CNVTYPE" | "LIMGRP" => self.apply_rebin(cmd),
            "PATH" | "ROUTES" => self.apply_pathways(cmd),
            "ATWO" => {
                if self.a2_line.is_some() {
                    self.log(cmd, Status::Noted, "the A2 index is already requested");
                } else {
                    self.a2_line = Some(cmd.line);
                    self.log(
                        cmd,
                        Status::Approximated,
                        "radiological.table = bundled:us-49cfr173-a2, the A2 transport values of 49 CFR 173.435 (IAEA SSR-6 Rev.1, 2018), not FISPACT-II's own A2 file; the index sum(A_i/A2_i) is reported per gram, with one response per uranium absorption type (choose with radiological.responses)",
                    );
                }
            }
            "TIME" => {
                let value = arg_number(cmd, 0, "duration")?;
                if value < 0.0 {
                    return Err(format!("line {}: TIME must not be negative", cmd.line));
                }
                let unit = match cmd.args.get(1).map(String::as_str) {
                    Some("min") => "min",
                    Some("h") => "h",
                    Some("d") => "d",
                    Some("y") => "y",
                    _ => "s",
                };
                let replaced = self.pending.take();
                let mut detail =
                    format!("interval {value} {unit}; runs at the next ATOMS, STEP or SPECTRUM");
                if let Some(old) = &replaced {
                    detail.push_str(&format!(
                        " (replaces the interval from line {}, which no output keyword ran)",
                        old.line
                    ));
                }
                let entry = self.log(cmd, Status::Mapped, detail);
                if let Some(old) = replaced {
                    self.set_entry(
                        old.entry,
                        Status::Unsupported,
                        lost_time_detail(&old, Some(cmd.line)),
                    );
                }
                self.pending = Some(Pending {
                    value,
                    unit,
                    line: cmd.line,
                    drive: self.current,
                    entry,
                });
            }
            "ATOMS" | "STEP" | "SPECTRUM" => self.apply_trigger(cmd)?,
            "MIND" => {
                let atoms = arg_number(cmd, 0, "atom threshold")?;
                self.min_atoms = Some(atoms);
                self.log(
                    cmd,
                    Status::Mapped,
                    "summary.min_atoms (threshold in atoms of the stated material, as in FISPACT-II)",
                );
            }
            "NOSTABLE" => {
                let late = cmd.phase == Phase::Inventory && !self.steps.is_empty();
                self.include_stable = Some(false);
                if late {
                    self.log(
                        cmd,
                        Status::Approximated,
                        "summary.include_stable=false applies to the whole run; FISPACT-II applied it from this point",
                    );
                } else {
                    self.log(cmd, Status::Mapped, "summary.include_stable=false");
                }
            }
            "SORTDOMINANT" => {
                let topxx = arg_whole(cmd, 0, "dominant-list size")?;
                let topx = if cmd.args.len() > 1 {
                    arg_whole(cmd, 1, "displayed count")?
                } else {
                    topxx.min(20)
                };
                if topx < 1 {
                    return Err(format!(
                        "line {}: SORTDOMINANT counts must be positive",
                        cmd.line
                    ));
                }
                self.dominant_top = Some(topx as u64);
                self.log(
                    cmd,
                    Status::Approximated,
                    "summary.dominant_top takes the displayed count (topx); the separate uncertainty list size (topxx) has no equivalent",
                );
            }
            "UNCERTAINTY" => {
                let first = arg_whole(cmd, 0, "level")?;
                // -1 resets the pathway defaults; the level to use then follows the three floors
                let level = if first == -1 && cmd.args.len() >= 5 {
                    arg_whole(cmd, cmd.args.len() - 1, "level")?
                } else if first == -1 {
                    0
                } else {
                    first
                };
                if !(0..=3).contains(&level) {
                    return Err(format!(
                        "line {}: UNCERTAINTY level must be 0 to 3, got {level}",
                        cmd.line
                    ));
                }
                self.iuncer = level;
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                self.uncert_entry = self.replace_index(self.uncert_entry, index, cmd.line);
            }
            "NOERROR" => {
                self.noerror = true;
                self.log(cmd, Status::Mapped, "no uncertainty block is emitted");
            }
            "PROJECTILE" => {
                let code = arg_whole(cmd, 0, "projectile code")?;
                let projectile = match code {
                    1 => Projectile::Neutron,
                    2 => Projectile::Deuteron,
                    3 => Projectile::Proton,
                    4 => Projectile::Alpha,
                    5 => Projectile::Gamma,
                    6 => Projectile::Triton,
                    7 => Projectile::Helion,
                    other => {
                        self.log(cmd, Status::Unsupported, format!("projectile code {other}"));
                        return Err(format!(
                            "line {}: PROJECTILE {other} is not a FISPACT-II projectile code (1-7)",
                            cmd.line
                        ));
                    }
                };
                self.projectile = projectile;
                let mut detail = format!("projectile \"{}\"", projectile.name());
                if !self.library_is_explicit()
                    && matches!(projectile, Projectile::Triton | Projectile::Helion)
                {
                    detail.push_str("; no catalog library exists for it, so --library is required");
                }
                self.log(cmd, Status::Mapped, detail);
            }
            "GETXS" => self.apply_getxs(cmd)?,
            "GETDECAY" => self.apply_getdecay(cmd),
            // the deprecated spellings: COLLAPSE is GETXS 1, ARRAY is GETDECAY 0, AINPUT both at 0
            "COLLAPSE" => {
                let getxs = Command {
                    args: vec!["1".to_string()],
                    ..cmd.clone()
                };
                self.apply_getxs(&getxs)?;
            }
            "ARRAY" => self.apply_getdecay(cmd),
            "AINPUT" => {
                let getxs = Command {
                    args: vec!["0".to_string()],
                    ..cmd.clone()
                };
                self.apply_getxs(&getxs)?;
                self.apply_getdecay(cmd);
            }
            "USEFISSION" | "NOFISS" | "CUMFYLD" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let slot = match cmd.keyword.as_str() {
                    "USEFISSION" => &mut self.fission.use_fission,
                    "NOFISS" => &mut self.fission.nofiss,
                    _ => &mut self.fission.cumulative,
                };
                mark_seen(slot, index);
            }
            "FISYIELD" | "FISCHOOSE" => self.apply_fission_list(cmd),
            "ALLDISPEN" | "ATDISPEN" => self.apply_displacement(cmd),
            "NOXRAY" | "SPEK" | "READGG" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let slot = match cmd.keyword.as_str() {
                    "NOXRAY" => &mut self.photon.noxray,
                    "SPEK" => &mut self.photon.spek,
                    _ => &mut self.photon.readgg,
                };
                mark_seen(slot, index);
            }
            "UNCTYPE" => self.apply_unctype(cmd)?,
            "SENSITIVITY" => self.apply_sensitivity(cmd),
            "MCSAMPLE" | "MCSEED" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                self.unc.sampling.extend(index);
            }
            "ERROR" => self.apply_error(cmd),
            "PROBTABLE" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                mark_seen(&mut self.shield.probtable, index);
            }
            "SSFGEOMETRY" => self.apply_ssf_geometry(cmd),
            "SSFCHOOSE" => self.apply_ssf_choose(cmd),
            "SSFMASS" | "SSFFUEL" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let slot = if cmd.keyword == "SSFMASS" {
                    &mut self.shield.mass
                } else {
                    &mut self.shield.fuel
                };
                mark_seen(slot, index);
            }
            "SSFDILUTION" => self.apply_ssf_dilution(cmd),
            "RESULT" => {
                // RESULT stands in for an inventory run that precedes a pathway calculation; a deck
                // ACTINV converts always defines its material and runs a schedule, which supplies it
                self.log(
                    cmd,
                    Status::Noted,
                    "the deck defines and runs its own inventory (material and a schedule), and ACTINV's pathways are built from that run; the atom counts listed here are not used",
                );
            }
            "PULSE" | "ENDPULSE" => {}
            other => {
                let (status, detail) = simple_disposition(other).unwrap_or((
                    Status::Unsupported,
                    "known FISPACT-II keyword without an importer rule",
                ));
                self.log(cmd, status, detail);
            }
        }
        Ok(())
    }
}
