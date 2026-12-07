# ACTINV-P202 — Roundoff-level sensitivities leave the band's counts; the adjoint requalified

## Purpose

P201 (ledger 401–403) failed on two comparisons, both about roundoff.

- **Counts.** A band counted every parameter whose sensitivity was not exactly 0.0. This decided
  `covered_parameters`, `total_parameters`, `parameters_from_reaction_total`, `parameters_with_uncovered_energies`,
  `largest_uncovered_rate_fraction`, every coverage label and `require_complete`. Roundoff from the solve was counted
  with everything else. On P201's bracket, Al-28's band counted 6,903 cross-section parameters. Only 40 of them would
  move its activity by more than 1e-12 of its value if they changed by 100%. Its coverage read `partial`, and an
  uncovered parameter at 1e-27 Bq g⁻¹ b⁻¹ was enough to make `require_complete` refuse the run. The forward and
  adjoint methods put exact zeros and roundoff in different places, so their counts differed (6,801 against 6,730
  in one band).
- **Decay sensitivities.** Al-28 at the end of a two-year irradiation is at equilibrium, and its activity's
  derivative with respect to its own decay constant is zero in exact arithmetic. Both methods return roundoff
  instead: 5.8636e-6 and 5.8655e-6 Bq g⁻¹ s, from terms near 1e7. P201's tolerance was relative to the largest entry
  of each list, and Al-28's decay list holds only roundoff, so the gate failed on it. Measured as the effect on the
  activity (the sensitivity times the decay constant), the difference is 1.4e-16 of the activity.

P202 changes the counts and tests the adjoint on what it computes:

- **The rule** (code). A parameter's effect is its sensitivity times its own value: the collapsed cross section,
  the decay constant or the independent yield, or 1 for a flux group, whose sensitivity is already relative. It is
  the response's change for a 100% change of the parameter. The parameter counts for the band when
  |effect| > 1e-12 × |nominal| (`uncertainty::NEGLIGIBLE_RELATIVE_EFFECT`); exact zeros never count, and a zero
  nominal counts every nonzero effect.
  - The rule decides every count, the coverage labels and `require_complete`.
  - Every sensitivity is still reported, and the variance is computed exactly as before.
  - The forward method's band numbers do not change. Only counts, labels and the notes that depend on them do.
- **The adjoint** (code). `auto` takes the adjoint again under P201's rule (R·(S+1) < 2T). This turns
  `AUTO_TAKES_ADJOINT` back on.
- **The comparison.** Sensitivities are compared by effect, relative to the response's nominal value. This is what
  the band and every report built on sensitivities use. The ranked tables keep P201's rule.

## Disclosure of what has been seen

- **All of P201:** its runs, both verdicts (`results/p201a_verdict.json`) and the diagnosis in ledger 403.
- **A development run** on problem B's bracket with three responses (Al-28, Cr-51, heat.gamma), forward and adjoint,
  with master's binary at P201A's verdict.
  - Al-28's decay-sensitivity values, quoted above, and its self term at the first step.
  - Every list's zero/nonzero pattern. For these three responses only heat.gamma's decay list differs: one entry is
    0.0 forward and 3.2e-30 adjoint.
  - The counts at thresholds of 1e-15, 1e-12 and 1e-9. At 1e-12: Al-28 40 of 40 covered (6,903 counted before),
    Cr-51 40 of 44, heat.gamma 532 of 541.
- **The candidate's unit tests,** including `roundoff_sensitivities_do_not_count_toward_the_band`.
- **The CI controls and the golden examples** on the candidate, recorded in the registration's ledger entry.
- **None of P202's scored runs.**

## Data and binaries

As P201: data catalog 1.4.0 and the pinned U-235 fission-yield file.

- **Candidate:** built in release from a clean checkout of the registration commit.
- **Baseline:** built in release from master at `0fa4a80a`. That is P201A's verdict commit: `auto` takes the forward
  method and the counts use the exact-zero test.
- `controls/p202_harness.py build` builds both. The baseline is built from a git worktree under
  `target/p202-work/base-src`.

## Problems

P201's problems A–G, built by `p201_harness.problem`, imported unchanged. Each problem has four runs:

- the baseline on the forward spec (`base`);
- the candidate with `sensitivity_method` set to `forward`;
- the candidate with it set to `adjoint`;
- the candidate with it absent (`auto`).

Problem A then has three more alternating forward and adjoint timing runs. The run environment is P201's: one
`actinv run` per run, a bounded scope of 6 GiB with no swap, 128 tasks and two CPUs, `RAYON_NUM_THREADS=2`, and
wall time and peak memory from `os.wait4`.

## Gates

`controls/check_p202.py` reads each result band by band with P201 Amendment A's reader (`check_p201a.Result`). It
imports P201's comparison functions unchanged.

- **G0:** the SHA-256s of this protocol, `controls/p202_harness.py` and `controls/check_p202.py` are in
  `protocols/protocol_hash.txt`.

The rule, baseline forward against candidate forward:

- **G1 (only the counts change):**
  - the results are equal outside the bands, as P201's G2 compares them;
  - every step's `uncertainty` block is equal apart from its bands;
  - every band is equal, byte for byte in every number, apart from `covered_parameters`, `total_parameters`,
    `parameters_from_reaction_total`, `parameters_with_uncovered_energies`, `largest_uncovered_rate_fraction` and
    `coverage`, and apart from each channel's counts, coverage and note.
- **G2 (the counts follow the rule):** in every candidate result (forward, adjoint and `auto`), every band's counts
  and coverage labels equal the checker's own recomputation from the band's sensitivity lists. This covers the band,
  its cross-section channel and its decay, yield and flux channels.
- **G3 (the counts never grow):** no candidate count exceeds the baseline's, and no complete band or channel becomes
  partial.

The adjoint, candidate forward against candidate adjoint:

- **G4 (nothing else moves):** P201's G2.
- **G5 (sensitivities):**
  - Every plain list (cross-section, decay, yield and flux sensitivities) names the same parameters in the same
    order, with max |effect_adjoint − effect_forward| ≤ 1e-10 × |nominal|.
  - The VOI, isomer and design tables pass P201's G3 rule.
  - Activity responses below the step's numerical floor are counted and listed, not compared, as in P201.
  - P201's list-relative ratio is recorded as an observation.
- **G6 (bands):**
  - Every other number of every band passes P201's G4, with the count fields left out.
  - Counts may differ between the methods only through parameters counted by one method and not the other, and each
    such parameter's |effect| must be at most 1e-11 × |nominal| (ten times the threshold) in both methods.
- **G7 (`auto`):** P201's G5. The `auto` run takes the method the rule gives, and its result equals that method's
  run.
- **G8 (speed):** on A, the median forward wall time is at least 4 times the median adjoint wall time.
- **G9 (memory):** on A, the largest adjoint peak resident memory is at most 1.05 times the smallest forward one.
- **G10:** every run of the plan exits 0.
- **G11:** CI is green on the evidence commit.

The verdict is P202-PASS if G0–G11 hold. On a fail, `AUTO_TAKES_ADJOINT` goes back to `false` in the verdict's code
commit. One repair round (an amendment with a fresh run) is allowed.

## Allowed sentences

On P202-PASS, filled from the verdict:

1. "A band counts a parameter only if a 100% change in it moves the response by more than 1e-12 of its value; on
   P201's problems this removed {k} of {n} counted parameters and made {c} more bands complete, without changing a
   band's numbers."
2. "ACTINV computes band sensitivities by an adjoint sweep when that needs fewer solves: on a steel bracket with five
   banded responses and 13,265 uncertain parameters it is {r}× faster than the forward method, and every parameter's
   effect agrees within {e} of the response."

The checker supplies the values:

- {n}, {k} and {c} come from G1's observations, summed over the problems.
- {r} is G8's ratio, rounded down to two significant figures.
- {e} is G5's worst ratio, rounded up to one significant figure.

## Commands (coordinator)

Inside the bounded scope, from the registration commit's checkout:

1. `controls/p202_harness.py build`, `observe` and `assemble`.
2. `controls/check_p202.py`.

Outputs go under `target/p202-work`, deleted after the verdict, along with the baseline worktree
(`git worktree remove`).
