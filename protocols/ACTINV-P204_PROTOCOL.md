# ACTINV-P204 — mixture self-shielding with the catalog's pointwise tables, on TENDL-2025, against OpenMC continuous energy

## Question

P178 qualified `self_shielding.mixture` on four held-out models with ENDF/B-VIII.1 evaluations, and P190 did the same
with pointwise tables exported from OpenMC's own library. Both used ENDF/B-VIII.1, which is not the data ACTINV ships
as its default. The default activation library is TENDL-2025 (`tendl-2025-neutron-709g`), and the catalog now carries
pointwise tables (`actinv-pointwise-1` NPZ, one per natural nuclide) built from the TENDL-2025 evaluations.

`actinv run` leaves the shielding off by default. `actinv new --material` and the browser app's new-problem flow could
write a `self_shielding.mixture` section that points at the catalog's tables, for bulk (library) materials. That is
safe only if the mixture mode, on the data ACTINV actually ships, brings the resonance-capture rates toward OpenMC's
without moving the rates it is not meant to move.

**Question:** on four held-out fusion materials (V-4Cr-4Ti, Pb-16Li, Zircaloy-4, tantalum), with TENDL-2025 in both
codes, does `self_shielding.mixture` with the catalog's pointwise tables bring ACTINV's 709-group resonance-capture
rates closer to OpenMC's continuous-energy rates than the unshielded default does, without moving its threshold rates?

A pass can show that the correction does nothing, or that it hurts.

## What was seen before registration

- P178 and P190 (ENDF/B-VIII.1, four other materials) were read in full. P178's largest capture |r_mix| was 0.033
  (model E). P203 (geometry mode) was read.
- **Nothing of P204 was scored.** No P204 model has been run at full particle counts, and no rate, ratio or factor of
  its four models has been read.
- The pointwise tables were built by `.github/workflows/pointwise.yml` (run 48164293777: 285 tables from 285 tapes,
  none failed) from Avila Labs' patched TENDL-2025 tapes (`tendl-2025-stable.tar.zst`), on the 709 group boundaries
  of the patched library, which are the default library's (`fispact-709`). The patch (P25c,
  `results/g2_p25c_patch.json`) changes 44 ordinates in 28 tapes, all in MF=10 (production cross sections, 7 of the
  tapes natural nuclides: Bi-209, Cl-35, Eu-151, Nb-93, Pr-141, Sc-45, Sm-144). A table is made from MF=2 resonance
  parameters and the MF=3 total, elastic, capture and fission cross sections only, so every table equals the one the
  official tape gives; only its recorded tape SHA-256 differs for those 7. OpenMC uses the official archive, and
  ACTINV's unshielded arm the default (unpatched) library.
- **Rehearsal.** The workflow ran with `rehearsal` on at `7c415fb9` (run 48168997004: 1000 particles per batch, at
  most 8 batches). Only these were read:
  - every job succeeded;
  - the HDF5 manifest: 40 nuclides built, no tape missing, NJOY 2016.78, about 52 minutes for the `xs` job;
  - every model found every table it wanted (V 6, L 11, Z 26, T 1);
  - OpenMC's per-iteration wall times. The step from 4 to 8 batches cost 0.04 s (T) to 0.21 s (Z) per 4,000
    particles. At 100,000 particles per batch that is about 1–5 s a batch, so the full 508-batch ladder takes under an
    hour on the slowest model, well inside the 330-minute job limit.

  No rate, ratio or factor was read. The workflow's own `assemble` job ran; its artifact was not downloaded or read.
  The model records downloaded for the wall times were deleted.

## Inputs

- **Models** (concentric shells, 14.1 MeV isotropic point source at the centre, void inside the first shell, vacuum
  outside; P178's construction, `controls/p204_ce_rates.py`):

  | Model | Material | Density g/cm³ | Tallied regions (cm) | Body (cm) |
  |---|---|---|---|---|
  | V | V-4Cr-4Ti (wt% Cr 4, Ti 4, V balance) | 6.1 | 3–5, 12–15, 25–30 | 35 |
  | L | Pb-16Li eutectic (atom% Li 15.7, Pb 84.3; natural Li) | 9.4 | 3–5, 12–15, 25–30 | 35 |
  | Z | Zircaloy-4 (wt% Sn 1.45, Fe 0.21, Cr 0.10, O 0.12, Zr balance) | 6.56 | 3–5, 10–13, 20–25 | 30 |
  | T | pure tantalum | 16.65 | 1–2, 4–6, 8–10 | 12 |

  OpenMC expands each element to its natural isotopes with the library given, dropping any isotope the library lacks
  and renormalising; ACTINV's material is OpenMC's own atom densities. The 93 listed rows (capture and threshold
  controls per model, 36 of them capture) are fixed in the harness (`REACTIONS`).
- **OpenMC data.** TENDL-2025's neutron archive (`https://tendl.imperial.ac.uk/tendl_2025/tar_files/TENDL-n.tgz`,
  SHA-256 `e5475276…`). Each natural nuclide of the four materials' elements that has a tape (`n-<El><AAA>.tendl`) is
  processed to HDF5 at 294 K with `openmc.data.IncidentNeutron.from_njoy`, on the runner, in one job. The manifest
  records every tape's and HDF5 file's SHA-256, the NJOY and OpenMC versions, and the tapes the archive lacks.
  Environment: conda-forge `openmc=0.15.3` (nompi) and `njoy2016=2016.78` (the versions P173/P178 and the MF=32
  covariance run used).
- **ACTINV data.** The catalog's default bundle (`tendl-2025-neutron`), installed by `actinv data fetch` and checked
  by SHA-256: library `tendl-2025-neutron-709g.npz` (`ec4c72bf…`), its index (`8bd19b40…`), the ENDF/B-VIII.0 decay
  file (`6f04cf00…`) and the JEFF-3.3 fallback (`850b8b7f…`).
- **Tables.** The pointwise tables of the nuclides in each model's material, at 293.6 K, from the assets of the draft
  release (id 474343920). The tables and tapes are never uploaded as workflow artifacts.
- **Binary.** The release build of the evidence commit, made once by the workflow's `build` job and shared by every
  job, which checks it against the SHA-256 the build job reports (`P204_BIN_SHA256`) before its long steps. A runner
  build need not reproduce bytes between runs, so the pin is the run's own build: G1 requires every mode of the
  record to come from that one workflow run, one commit and one binary digest.
- **Schedule.** P173's: 100,000 particles per batch, 4, 8, …, 256 batches, stopping when every rate is above zero
  with relative standard error at most 0.5%. Seeds from 204000.
- **Execution.** GitHub-hosted `ubuntu-latest` runners (4 cores, OpenMC with 4 threads; the results do not depend on the
  thread count), job limit 330 minutes. P173/P178 accept only an enforced cgroup; P204's harness accepts that or the
  runner (`GITHUB_ACTIONS == "true"` and `RUNNER_OS == "Linux"`), and records the runner's identity where P173 records
  the cgroup. Time estimate: P178's Inconel took 160 minutes on two laptop threads, about 0.31 minutes per
  100,000-particle batch over the whole ladder. The slowest model here is expected to be Pb-16Li (heavy, inelastic
  slowing-down in lead), at up to twice that. On four runner threads the full ladder is then about 130–160 minutes; it
  would only reach the limit if a runner thread were more than twice as slow as a laptop thread. The rehearsal's wall
  times (scaled by 100) check that before registration.

## Arms

Per row, rates per target atom per source particle in barn cm, as P173/P178:

- **R_openmc:** OpenMC 0.15.3 continuous-energy track-length tally.
- **R_actinv (infinite dilution, the current default of `actinv run`):** Σ_g σ_g L_g over the library's rows of the
  target and MT, with L_g OpenMC's tallied 709-group flux of the region. r = ln(R_actinv / R_openmc).
- **R_mixture (scored arm):** one `actinv run` per tallied region with P178's mixture spec (the region's OpenMC flux,
  the model's atom densities, 293.6 K) and `self_shielding.mixture.pointwise_files` set to the model's tables. R_mixture
  is P178's fold: Σ_g σ_g s_g L_g with s_g from the ledger's applied factors. r_mix = ln(R_mixture / R_openmc).

A material nuclide with no table is recorded; every listed target must have one (G1).

## Gates (`controls/check_p204.py`)

- **G0.** The SHA-256s of this protocol, `controls/p204_ce_rates.py`, `controls/check_p204.py`,
  `controls/p173_ce_rates.py`, `controls/check_p173.py`, `controls/p178_ce_rates.py`, `controls/check_p178.py` and
  `.github/workflows/p204.yml` are in `protocols/protocol_hash.txt`; the record's harness and constants hashes match.
- **G1 (provenance).**
  - The four models and the assembly ran in one workflow run at one clean commit that descends from the registration
    commit, with the run's one binary.
  - Every mode's execution record is an enforced cgroup or a runner record.
  - The HDF5 library was built from the pinned archive with OpenMC 0.15.3, one `cross_sections.xml`, and HDF5 files
    that match the manifest.
  - Every table has a digest, covers every listed target, and is at 293.6 K (within 1 K) in the ledger.
  - The harness' collapse agrees with `actinv inspect xs` to 1e-9 on one region of every model.
- **G2 (fidelity).** P178's G2 unchanged: every listed row is scored or reason-coded; r, r_proc, r_coll, r_mix and their
  standard errors recompute from the rates; the batch schedule is the registered one.
- **G3.** The outcome below is recomputed from the record and equals `results/p204_verdict.json`.
- **G4.** CI is green on the evidence commit.

P204-PASS when G0–G4 hold, whatever the outcome. One repair round (an amendment with a fresh run) is allowed.

## Outcome (P178's rules, unchanged)

A row is **used** when R_openmc has relative standard error at most 0.5% and r and r_mix are both scored. It is
**material** when |x| > 0.05 and |x| > 3 se(x), x being r or r_mix. The **controls hold** when no used
threshold-reaction row (MT 16, 103, 107) moves by more than 0.01 between r and r_mix, and none is material in r_mix
without being material in r.

- **QUALIFIED:** the controls hold, at least one capture row is used, and no used capture row is material in r_mix.
- **IMPROVES:** the controls hold, fewer used capture rows are material in r_mix than in r, and in every model the
  largest |r_mix| over used capture rows is at most the largest |r|.
- **NOT IMPROVED:** otherwise, including when no capture row is used.

The verdict also reports k, the number of the n listed capture rows that are not used, and whether any capture row
needed correcting (some material in r).

## Consequences

- **QUALIFIED or IMPROVES.**
  - `actinv new --material` and the browser app's new-problem flow write a `self_shielding.mixture` section that uses
    the catalog's pointwise tables, for library (bulk) materials.
  - The handbook quotes the allowed sentence.
  - `actinv run`'s default stays unshielded. A run's material has no geometry and cannot be told apart from a thin
    dosimetry foil, where an infinite-medium mixture would over-shield.
- **NOT IMPROVED.** The handbook says so, and nothing changes.

## Allowed sentences (from the verdict, verbatim)

QUALIFIED, some capture row material in r: "On four materials held out from its development and from P178's
(V-4Cr-4Ti, Pb-16Li, Zircaloy-4 and tantalum), ACTINV's mixture self-shielding with pointwise tables brought every
listed resonance-capture rate within {x}% of OpenMC's continuous-energy rate on the same TENDL-2025 data, where the
unshielded rates differed by up to {y}%."

QUALIFIED, none material in r: "On four materials held out from its development and from P178's (…), ACTINV's
unshielded resonance-capture rates were already within {y}% of OpenMC's continuous-energy rates on the same TENDL-2025
data, and its mixture self-shielding with pointwise tables kept them within {x}%."

IMPROVES: "On four materials held out from its development and from P178's (…), ACTINV's mixture self-shielding with
pointwise tables cut the listed resonance-capture rates that differ materially (by more than 5% and three standard
errors) from OpenMC's continuous-energy rates on the same TENDL-2025 data from {a} to {b} of {c} scored, and the
largest difference from {y}% to {x}%."

x and y are the largest |exp(r_mix) − 1| and |exp(r) − 1| over used capture rows, rounded up to 0.1%.

With any, when some listed capture rows are not used: "{k} of {n} listed capture rows were not scored or did not reach
a 0.5% standard error and are not covered by that sentence."

The sentences say nothing about experiment, other materials, other data, or the evaluation-file mode.

## Commands (coordinator)

From the registration commit (or a commit descending from it with no harness change):

- Dispatch `.github/workflows/p204.yml` on the registration commit's branch (inputs: `release_id` 474343920, all four
  `models`, `rehearsal` false). Its jobs are `build`, `xs`, one `model` job per model, and `assemble`.
- Download the `p204-ce-rates` artifact into the checkout (`results/p204/`, `results/p204_ce_rates.json`).
- `python3 controls/check_p204.py`
