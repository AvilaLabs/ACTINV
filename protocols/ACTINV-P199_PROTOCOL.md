# ACTINV-P199 — The MF=33 band for a state-resolved row above its reaction total

## Purpose

A fault in ACTINV's MF=33 band, found while writing Learn ACTINV's chapter on uncertainty (2026-12-06).

Since P185, a state-resolved (MF=10) row takes its reaction's covariance through its share of the reaction total,
group by group. For a relative component (LB=1–6) the share does not enter: the row takes the total's relative
perturbation. For an absolute component (LB=0) and a short-range factor (LB=8/9), the row takes its share of the
total's absolute perturbation, `row / total` in each group. P198 made the share zero where the total is zero.

In TENDL-2025 a state-resolved row is often far above its total near a threshold. One example is Mo-97(n,nd) to
Nb-95 at 14.0–14.1 MeV, where fusion neutrons are: the MF=10 row is 1.5e-5 b, the MF=3 total 2.1e-19 b, and the
LB=8 factor on that covariance bin 1e-20 b². Carried through a share of 7e13, the factor gives the row a standard
deviation of thousands of barns. Of the activation library's 40,011 state-resolved rows, 2,973 exceed their total
by more than one part in a million in some group, 468,528 groups in all; no other row with a reaction total does. Learn ACTINV's steel bracket
after two years in its field has a relative standard deviation of its total activity of 4,900%, almost all from the
Nb-95 row.

P199's change:

- A state-resolved row's share of its reaction total is undefined in a group where the total is zero (as before)
  or the row exceeds the total by more than one part in a million (new). There it takes no share of an absolute or
  short-range component, and its rate there counts towards `uncovered_rate_fraction`, as P198's zero-total rule
  does.
- A row equal to its total up to one part in a million keeps its share. 6,589 groups of 1,282 rows are above their
  total by less than that, rows that carry a reaction's whole total and match it to rounding.
- Relative components, nominal values and sensitivities do not change.

P199 checks four things:

- the change touches nothing else;
- the bands and shares of both binaries equal an independent recomputation, each by its own rule;
- the reporting follows P198's rule;
- the case it was made for no longer has a band above 100%.

It does not check that the band is right, nor fill the energies it leaves out.

## Disclosure of what has been seen

- The census in Purpose and the Mo-97 MT=32 numbers, read from the activation library and the v1.3.0 sidecar.
- Two development runs of a release binary built from master `0c382ebb` (the baseline), with the v1.3.0 sidecar, on
  the bracket with 0.1 wt% Co, two years in its field and cooling to ten years. The responses were the total
  activity, gamma heat and the activities of Co-60, Mn-54, Co-58, Fe-55 and Cr-51, with the `cross_section_mf33`
  and `decay_constants` channels.
  - The first asked for every nuclide's band at 41 steps and was stopped by the 6 GiB limit.
  - From the second (9 steps) were seen: each response's relative standard deviation and largest share at every
    step, and the value-of-information tables of the total activity and gamma heat at steps 2 and 3. The total
    activity's relative standard deviation was 49 (4,900%) at the end of irradiation and 0.095 at ten years.
    Co-60's was 0.0141 and Fe-55's 0.129 at every step.
- The unit test `state_row_above_its_total_takes_no_share_there` (`actinv-data`) passes with the change, along with
  the crate's other covariance tests.
- No run of the candidate binary has been made. No run of problems A, B or C below has been made with either binary.

## Data and binaries

- **Activation library:** `tendl-2025-neutron-709g.npz`, SHA-256 `ec4c72bf…` (v1.2.0 and v1.3.0 ship the same file).
- **Covariance:** v1.3.0's default sidecar `tendl-2025-irdff-ii-neutron-709g.cov.npz`, SHA-256 `622a6205…`.
- **Bracket problem:** `web/learn/first-irradiation/files/bracket.json`, SHA-256 `32811eb6…`.
- **Candidate:** `actinv` built from a clean checkout of the registration commit.
- **Baseline:** `actinv` built from a clean worktree of `0c382ebbe7063646df1c80a9d402dca02d5e25f2`, master before
  the change.

## Problems

P198's three problems, built by P198's sealed harness, with the v1.3.0 sidecar in place of v1.2.0's and the
uncertainty channel `cross_section_mf33` only:

- **A** and **B:** P185's FNS problems (iron; 40 wt% Ni, 20 Co, 20 Al, 10 W, 10 Nb), 300 s irradiation and cooling
  steps of 66 s, 3,600 s and 86,400 s, with P198's responses.
- **C:** Learn ACTINV's bracket with 0.1 wt% Co, 30 days in its field, then cooling steps of 1 day and 30 days, with
  P198's responses (Co-60, Mn-54, Co-58, Cr-51, Fe-55, Mn-56) and Nb-95.

Each problem is run with each binary (six runs) by `controls/p199_harness.py`.

## Gates

- **G0:** the SHA-256s of this protocol, `controls/p199_harness.py` and `controls/check_p199.py` are in
  `protocols/protocol_hash.txt`, along with those of P185's and P198's harnesses and checkers, which they import.
- **G1 (provenance):**
  - the pins above;
  - the candidate built at the registration commit and the baseline at the commit above, both from clean trees,
    with exit status 0;
  - the builds and runs inside a bounded scope (at most 6 GiB, no swap, 128 tasks and 4 CPUs);
  - six runs, each with the binary whose hash its build recorded, all exiting 0;
  - output and problem files whose hashes match the record.
- **G2 (nothing else changed),** baseline against candidate, on every problem at every step:
  - each response's nominal activity and sensitivities (library row and value) are bit-identical;
  - the excluded blocks and uncovered rows are identical;
  - a response is *affected* when the checker's s^T C s under P198's rule differs from that under P199's. An
    unaffected response's `mf33_standard_uncertainty` is bit-identical.
- **G3 (the numbers),** for every response at every step of the six runs, by P198's G3 code:
  - **Band.** The square of the reported `mf33_standard_uncertainty` equals s^T C s with P185's tolerances,
    computed under P198's rule for the baseline and P199's for the candidate.
  - **Share.** Every covered parameter's reported share (absent as 0) equals the checker's within 1e-12, by the
    same rule as the band.
- **G4 (reporting and the case):**
  - in every run, P198's G4 reporting checks: the count and largest share, `partial` coverage, the MF=32 and MF=40
    notes, no zero share and no share on an uncovered parameter;
  - in the baseline's C, Nb-95's relative standard deviation is above 1 at the end of irradiation;
  - in the candidate's C, Nb-95's relative standard deviation is at most 1 at every step, and its Mo-97 (MT=32, to
    Nb-95 ground state) parameter reports a share of at least 1%.
- **G5 (observation):** each response's relative standard deviation, largest share and coverage at every step of the
  six runs, and the list of affected responses. These are recorded; no threshold applies.
- **G6:** CI green on the evidence commit.

P199-PASS if G0–G6 hold. One repair round (an amendment with a fresh run) is allowed.

## Allowed sentences

On P199-PASS, filled by the checker from the record:

1. "In ACTINV's MF=33 band, a state-resolved (MF=10) row that exceeds its reaction total in an energy group takes
   no share of the total's absolute covariance there, and its rate there is reported outside the band."
2. "For Learn ACTINV's steel bracket with 0.1 wt% cobalt after 30 days in its moderated field, the cross-section part
   of the relative standard deviation of the Nb95 activity was {a}% before this change and is {b}% after it."

{a} and {b} are taken at the end of irradiation.

## Commands (coordinator)

- Run `controls/p199_harness.py build`, `observe` and `assemble`, then `controls/check_p199.py`.
- Run them from the registration commit's checkout, inside that bounded scope.
- Outputs go under `target/p199-work` and are deleted after the verdict, along with the baseline worktree.
