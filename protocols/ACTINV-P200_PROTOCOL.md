# ACTINV-P200 — Resonance-range capture uncertainty from TENDL-2025's MF=32

## Purpose

ACTINV's MF=33 band has no capture uncertainty in the resonance range. TENDL-2025 puts it in MF=32, as covariances of
resonance parameters, which the sidecar has never read; P198 made the band say so (`uncovered_rate_fraction`). For a
thermal or epithermal field this leaves out the largest part of a capture product's cross-section uncertainty: the
Eu-152 activity of a steel bracket with europium has a band of 0.02%.

P200 adds them:

- **Processing.** `scripts/mf32/errorr.py` runs NJOY ERRORR (NJOY2016.78, conda-forge) on each of the 2,850
  evaluations twice, as published and with MF=32 hidden, at 293.6 K (BROADR tape, `irespr=1`, the 1% sensitivity
  method) on the CCFE-709 groups up to the evaluation's top energy. The difference of the two MT=102 covariances,
  relative to ERRORR's group cross section and symmetrized, is MF=32's own contribution. It is kept as a factor F
  (groups × rank, eigenvalues above 1e-10 of the largest), relative covariance F Fᵀ. GitHub run 47671249572 at
  `93a84c17` did this in 64 shards.
- **The shipped file** (`errorr.py catalog`, rules fixed by this protocol):
  - a nuclide is excluded when the negative eigenvalues dropped from its difference exceed 1e-3 of the kept ones
    (ERRORR's difference is then not a covariance);
  - a group whose relative standard deviation exceeds 1 is removed (its factor row is zero). There the evaluation's
    capture cross section is tiny (1e-7 b) and its MF=32 absolute standard deviation is of order 0.1 b: a first-order
    covariance means nothing, and ACTINV reports the group's rate as uncovered;
  - the fewest factor columns, largest first, that hold every remaining group's standard deviation within 0.1% of the
    full factor's are kept.
- **The sidecar.** A new component kind, `RelativeFactor` (stored LB 32), holds F; ACTINV collapses it as F Fᵀ.
  `actinv build-covariance --mf32-capture FILE.npz` appends one (target, 102, 102) block per nuclide, checking the
  evaluation's SHA-256 and the group boundaries, and skips a target whose MT=102 MF=33 section `--mf33-from` replaced:
  IRDFF-II's capture covariance already covers the resonance range. Applied to P188's build (data catalog 1.3.0's
  default sidecar), it gives the default sidecar of data catalog 1.4.0.

P200 checks that the processing is reproducible and consistent with ACTINV's library, that the sidecar is P188's plus
exactly these blocks, that nothing but the bands changes and bands only widen, and that the band equals an
independent recomputation. It does not check that TENDL-2025's MF=32 is right: those are the evaluation's numbers.

## Disclosure of what has been seen

- Local development runs of `errorr.py run` on Co-59, Fe-58 and Eu-151 (thermal relative standard deviation 4.79%,
  0.69%, 4.91%; ranks 230, 110, 253) and on Lr-254 and Nb-85m (ERRORR's group cross sections within 0.2% (Lr-254,
  1st–99th percentile) and 0.9% (Nb-85m) of the library's MT=102 row; the groups with the largest relative standard
  deviation have cross sections near 1e-7 b and absolute standard deviations of 0.09–0.27 b).
- Run 47671249572's statuses: 2,797 ok, 44 NJOY errors (exit 77), 3 timeouts at 5.5 h (Cu-63, Pm-136m, U-238),
  6 without contribution. Over the ok nuclides: thermal relative standard deviation median 0.30, 90th percentile
  0.56; 441 nuclides with some group above 1; 6 with a negative share above 1e-3 (Li-6, N-15, O-19, Bh-277,
  Hs-279, Rg-282); 1.42 GB of factor values in full, 478 MB at the 0.1% truncation.
- `errorr.py catalog` run once on the merged file: 2,791 nuclides kept, 15,845 groups removed in 441 nuclides,
  SHA-256 `eaf3803b…`, 439 MB.
- `build-covariance` on P184's staging without `--mf32-capture` reproduced P184's sidecar (`61180b27…`); with a
  three-nuclide development file it appended Eu-151 and skipped Co-59 and Fe-58.
- One development run each of a bracket with 0.1 wt% Eu and 0.1 wt% Co (`cross_section_mf33`, responses Eu-152 and
  Co-60), with that sidecar and without the block: Eu-152's relative standard deviation 0.0002 without, 0.0465 with;
  Co-60's 0.0141 in both.
- No run of problems A–D below with the shipped file, and no run of G2's sample, has been made.

## Data and binaries

- **Processing:** run 47671249572's 64 `mf32-shard-N` artifacts, merged by `errorr.py merge` and reduced by
  `errorr.py catalog` as registered here.
- **Activation library:** `tendl-2025-neutron-709g.npz`, SHA-256 `ec4c72bf…`.
- **Baseline sidecar:** data catalog 1.3.0's default, `tendl-2025-irdff-ii-neutron-709g.cov.npz`, SHA-256
  `622a6205…`, rebuilt by P188's sealed harness (`controls/p188.py stage`, `build`).
- **Candidate sidecar:** the same build with `--mf32-capture` and the shipped file.
- **Binary:** `actinv` built from a clean checkout of the registration commit.
- **NJOY:** NJOY2016.78 from conda-forge, the build the run used.

## Problems

P198's three problems built by P198's sealed harness with the uncertainty channel `cross_section_mf33` only (A and
B: P185's FNS problems; C: Learn ACTINV's bracket with 0.1 wt% Co, 30 days in its field, cooling 1 and 30 days), and

- **D:** C with 0.1 wt% of its Fe replaced by Eu (as C adds its Co) and Eu-152 added to the responses.

Each is run with the baseline sidecar and with the candidate (eight runs) by `controls/p200_harness.py`.

## Gates

- **G0:** the SHA-256s of this protocol, `scripts/mf32/errorr.py`, `controls/p200_harness.py` and
  `controls/check_p200.py` are in `protocols/protocol_hash.txt`.
- **G1 (provenance):**
  - the run's 64 shard artifacts downloaded; `merge` and `catalog` rerun from them, with the record's SHA-256s;
  - the baseline sidecar rebuilt with SHA-256 `622a6205…`;
  - the binary built from a clean tree at the registration commit; builds and runs inside a bounded scope (at most
    6 GiB, no swap, 128 tasks, 4 CPUs), all exiting 0; output and problem files matching the record's hashes.
- **G2 (processing):** a sample of 12 ok nuclides drawn with seed 200001 from those with at most 2,000 MF=32 lines,
  plus Co-59 and Eu-151, rerun locally with `errorr.py run`:
  - each nuclide's F Fᵀ equals the run's to 1e-8 of its largest entry, with the same first group;
  - ERRORR's group cross section is within 1% of the library's MT=102 reaction-total row in at least 98% of the
    groups where both are positive, for every sampled nuclide.
- **G3 (the sidecar):**
  - the candidate holds every baseline component, grid and value unchanged and in place, followed by the appended
    blocks;
  - the appended blocks are one per kept nuclide whose target's MT=102 MF=33 section was not replaced, each
    (target, 102, 102), LB 32, its factor bit-identical to the shipped file's on that nuclide's group boundaries;
  - the skipped nuclides are exactly the kept ones among P184's replaced MT=102 reactions;
  - the index's counts (`components`, `lb_counts`, per-target, `mf32_capture`) agree with the npz.
- **G4 (nothing else changed),** baseline against candidate run, on every problem at every step:
  - nominal values and sensitivities (library row and value) are bit-identical;
  - each response's variance is at least the baseline's times (1 − 1e-12);
  - a response none of whose nonzero sensitivities is on a row of an appended nuclide's MT=102 (its reaction total
    or a state-resolved row) has a bit-identical band.
- **G5 (the numbers):** for every response at every step of the candidate runs, the checker recomputes the appended
  blocks' contribution, sᵀ C₃₂ s, from the shipped factors, the library's rows and the problem's spectrum (the
  collapse of a relative covariance in P185's method), and it equals the candidate's variance minus the baseline's
  within 1e-9 of the candidate's variance (absolute 1e-30 when both are zero).
- **G6 (observation):** recorded, no threshold:
  - the catalog counts by status, groups removed and file size;
  - for the kept nuclides among P184's replaced capture reactions, the thermal group's relative standard deviation
    from MF=32 beside IRDFF-II's (from the baseline sidecar);
  - each response's relative standard deviation in both runs, and its `uncovered_rate_fraction` count and largest
    share.
- **G7:** CI green on the evidence commit.

P200-PASS if G0–G7 hold. One repair round (an amendment with a fresh run) is allowed.

## Allowed sentences

On P200-PASS, filled by the checker from the record:

1. "ACTINV's default covariance data (catalog 1.4.0) include TENDL-2025's resonance-range capture covariances (MF=32),
   processed with NJOY's ERRORR, for {n} of its 2,850 evaluations."
2. "For Learn ACTINV's steel bracket with 0.1 wt% cobalt and 0.1 wt% europium after 30 days in its moderated field,
   the cross-section part of the relative standard deviation of the Eu-152 activity is {b}% with them and {a}%
   without."

{n} counts the appended blocks; {a} and {b} are taken at the end of irradiation.

## Commands (coordinator)

- Run `controls/p200_harness.py catalog`, `sample`, `build`, `observe` and `assemble`, then `controls/check_p200.py`,
  from the registration commit's checkout, inside that bounded scope.
- Outputs go under `target/p200-work`; the shard artifacts and sidecars are deleted after the verdict.
