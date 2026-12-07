# ACTINV-P201 — Adjoint sensitivities for uncertainty bands

## Purpose

A band is first order: each response's variance is sᵀ C s, where s holds the response's derivative with respect to
every parameter of every requested channel. ACTINV computes s forward: one tangent state per parameter, carried
through every CRAM step beside the nominal state (`cram::step_with_tangents`). A bracket on the 709-group library with
the default covariance (catalog 1.4.0) carries 13,265 tangents, and they take most of its run time.

The responses are few. A band reads a handful of linear functionals of the state (an activity, a heat component) at
each step. P201 computes s in reverse instead: one adjoint state per response and step, carried backward through the
same CRAM recurrence (the incomplete-partial-fraction form, differentiated exactly, with transposed solves on
refactorized poles; `cram_adjoint::step_adjoint`), the partitions and the clipping of negative populations. The cost
scales with the number of responses times steps instead of the number of parameters.

- **The option.** `uncertainty.sensitivity_method`: `forward`, `adjoint` or `auto` (the default). `auto` takes the
  adjoint when R·(S+1) < 2T, where T is the number of tangents, S the number of schedule steps and R the number of
  listed responses, or the tracked state count plus five when the list is empty or holds `activity:*`; otherwise
  forward. (Power-driven steps cannot be combined with uncertainty; the spec refuses them, so neither method meets
  one.)
- **The record.** A run that used the adjoint says so in `ledger.uncertainty.sensitivity_method`. A forward run's
  output is unchanged byte for byte, and so is every output without an uncertainty section.

The two methods compute the same derivative in different floating-point orders. P201 checks that they agree to
rounding on every channel and every report that reads sensitivities, that nothing outside the bands moves, that `auto`
follows its rule, and that the adjoint is faster without using more memory. It does not recheck the bands' physics:
those are the forward method's, qualified since P11.

## Disclosure of what has been seen

- Unit tests in `cram_adjoint` (a 4-state chain, three directions over two steps, scales 1.5/0/1 and 0.5/2/0: the
  adjoint gradient of a weight vector equals wᵀ times the forward tangent to 1e-10), `sparse_transpose` (transposed
  solves on random complex sparse matrices against the explicitly transposed factorization) and `run::adjoint_tests`
  (a synthetic flux-channel chain Fe56 → Fe57 → Co57 → Ni57 run both ways, with a cooling step and with a partition
  step: sensitivities within 1e-9 of each response's largest, bands within 1e-9; the `auto` rule's solve counts).
- Development runs of problem A below, forward and adjoint, before the covariance-collapse fix (`1a54a6bd`, byte
  identical): 59.0 s and 1.21 GB forward, 16.1 s and 1.17 GB adjoint; every sensitivity within 1e-15 of its response's
  largest except Mn-56 at the last step (5e-12, where its activity has decayed to 1e-11 of its peak); every band field
  within 3.4e-11 relative. With the collapse fix the adjoint run took 11.9 s; its remaining time is reading the
  covariance file (4.2 s, inflating 894 MB) and the collapse. The adjoint sweep itself took about 1 s.
- `scripts/golden_outputs.py` on the 28 example cases, adjoint branch against its base: 19 identical; 9 that read
  sensitivities differ, by at most 5e-14 relative, except one nuclide of the R2S export (photon emission 4e-32
  photons/s, many orders under the run's other nuclides) whose relative band reads 9% forward and 74% adjoint: a
  response at roundoff, which motivated the numerical-floor rule of G3 and G4.
- One development run each way of problem A after the collapse fix: 46.4 s and 1.21 GB forward, 8.2 s and 1.17 GB
  adjoint (5.6×). RATIO was set to 4 from it.
- The CI controls that run bands, run locally on the adjoint build: P109 (G0), P110, P116, P15, P16, P11's
  sensitivity, propagation and entry-point controls and P12's radiological control all pass. P11's sensitivity
  control, which compares against finite differences, reports its largest resolvable relative difference as 7.1e-13
  (1.0e-14 forward).
- None of problems B–G has been run before the scored run.

## Data and binaries

- Data catalog 1.4.0 (`actinv-data/v1.4.0`): activation `tendl-2025-neutron-709g` (SHA-256 `ec4c72bf…`), decay
  ENDF/B-VIII.0 with JEFF-3.3 fallback, covariance `tendl-2025-irdff-ii-mf32-neutron-709g-covariance` (`1c107043…`).
- ENDF/B-VIII.0 neutron fission yields, `endfb-viii.0-nfpy.zip` (`92c5371f…`), its `nfy-092_U_235.endf`
  (`9e132029…`), as P166 pinned them.
- `actinv` built in release from a clean checkout of the registration commit by `controls/p201_harness.py build`.

## Problems

Built by `controls/p201_harness.py` from `scripts/perf/bracket_bands.json` (the speed gate's bracket: 20 kg of
stainless steel with 0.1 wt% Co, two years in a fusion first-wall spectrum, cooled a day and 135 days; channels
`cross_section_mf33`, `decay_constants` and `flux`; five responses):

- **A:** the bracket as it is.
- **B:** A with no response list (every activity and the four heat responses).
- **C:** A over eight steps (four irradiations of half a year, cooling 1 h, 1 d, 30 d and a year), with the VOI,
  isomer and design reports (top 10).
- **D:** A with a zero-flux step that partitions Mn (half kept) and Co (a quarter kept) after the irradiation.
- **E:** A whose second step irradiates on a second spectrum (A's groups reversed).
- **F:** 1 g of U-235 in A's field and schedule with U-235's fission yields; channels `cross_section_mf33`,
  `decay_constants` and `fission_yields`; responses Cs-137, I-131 and Sr-90 activity and total heat.
- **G:** A with the `flux` channel only (no covariance file).

Each runs with `sensitivity_method` `forward`, `adjoint` and absent (`auto`). A runs three more times each way,
alternating, for the timing gates. Every run is one `actinv run` in a bounded scope (6 GiB, no swap, 128 tasks, two
CPUs), `RAYON_NUM_THREADS=2`, timed and measured (peak resident memory) by `os.wait4`.

## Gates

- **G0:** the SHA-256s of this protocol, `controls/p201_harness.py` and `controls/check_p201.py` are in
  `protocols/protocol_hash.txt`.
- **G1 (provenance):** the binary built from a clean tree at the registration commit; the fission-yield pins hold;
  each run's problem and result recorded with their SHA-256s.
- **G2 (nothing else moves):** for every problem, the forward and adjoint results are equal once `ms`, every step's
  `uncertainty` block, `ledger.uncertainty.sensitivity_method` and timing fields (`*_ms`, `wall_s`, `elapsed`) are
  removed.
- **G3 (sensitivities):** in every band, every per-parameter list (cross-section, decay, yield and flux
  sensitivities; the VOI, isomer and design tables, paired by parameter) names the same parameters, and
  max |s_adjoint − s_forward| ≤ 1e-9 × max |s_forward| over the list.
- **G4 (bands):** every other number in every band agrees within 1e-8 of its forward value or 1e-12 of the response's
  nominal value, whichever is larger; integers and strings are equal.
- G3 and G4 do not compare the band of an activity response whose nuclide's population is below the step's
  `numerical_floor_atoms_per_g` (ACTINV's mark of a population under the CRAM solve's roundoff): its sensitivities
  are roundoff in either method. Such bands are counted and listed in the verdict.
- **G5 (`auto`):** for every problem, the `auto` run took the method the rule gives from its T, tracked states,
  steps and responses; the forward run's ledger has no method and the adjoint run's says `adjoint`; the `auto` run's
  result equals its method's run apart from timing fields.
- **G6 (speed):** on A, the median forward wall time is at least 4 times the median adjoint wall time.
- **G7 (memory):** on A, the largest adjoint peak resident memory is at most 1.05 times the smallest forward one.
- **G8:** every run exits 0.
- **G9:** CI green on the evidence commit.

P201-PASS if G0–G9 hold. One repair round (an amendment with a fresh run) is allowed.

## Allowed sentences

On P201-PASS, filled by the checker from the record:

1. "ACTINV computes uncertainty-band sensitivities by an adjoint sweep when that needs fewer solves: on a steel
   bracket with five banded responses and 13,265 uncertain parameters it is {r}× faster than the forward method, with
   the same results to {e} of the largest sensitivity."

{r} is G6's ratio and {e} G3's worst ratio, both rounded up to two significant figures.

## Commands (coordinator)

- Run `controls/p201_harness.py build`, `observe` and `assemble`, then `controls/check_p201.py`, from the
  registration commit's checkout, inside that bounded scope.
- Outputs go under `target/p201-work`, deleted after the verdict.
