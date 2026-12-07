# ACTINV-P202 Amendment A — the repair round: G6 counts below-floor bands, as P201's G4 did

P202's run 1 came from the registration commit `4f0d948b` (ledger 404). All 34 runs exited 0. `controls/check_p202.py`
passed G1–G5 and G7–G10 and failed G6, so P202 failed (ledger 405, `results/p202_verdict.json`).

Every G6 failure is in an activity band whose nuclide sits below the step's numerical floor
(`numerical_floor_atoms_per_g`, ACTINV's mark of populations under the solve's roundoff). The first is B, step 1,
`activity:Co62m1`, at 6.8e-12 atoms/g against a floor of 1.4e6 atoms/g.
- The protocol says G6 is "P201's G4" with the count fields left out. P201's G4 (`check_p201.gate_g3_g4`) counted
  such bands and did not compare them, and P202's own G5 does the same.
- `check_p202.gate_adjoint`, however, calls `compare_band` and the count check on every band, below the floor or not.

So the checker was stricter than the gate it says it implements.

## Changes

1. **The checker** is `controls/check_p202a.py`. It imports `check_p202.py`, `check_p201.py` and `check_p201a.py`,
   which stay sealed and unedited, and uses their gates, tolerances, problem list, record schema and reader. Only
   G6 changes. An activity band below the step's numerical floor (`check_p201.below_floor`) is counted and listed
   in G6, and neither its numbers nor its counts are compared. Every other band is compared exactly as
   `check_p202.py` compares it. G1, G2 and G3 still read every band, below the floor or not.
   - **Selftest.**
     - `check_p202`'s selftest passes unchanged under the new G6.
     - A band that differs between the methods in a number and in a count fails G6 above the floor and passes
       below it, where it is listed.
     - `check_p202` itself fails that below-floor case.
     - G1 still fails on a below-floor band that changed between the baseline and the candidate.
2. **The code under test** is this amendment's registration commit with one change, on the branch
   `verdict/p202a-candidate`: `AUTO_TAKES_ADJOINT = true` in `crates/actinv-core/src/run/adjoint.rs`, and the unit
   test that pins `auto` to the forward method removed. The commit is named in `results/p202a_record.json` (its
   `build.git_head`). Between `4f0d948b` and this registration, master changed in the following ways:
   - The step loop's outputs moved into named functions (`6a216113`).
   - `uncertainty.sensitivity_lists` was added. Its default, `"full"`, writes the same lists as before (`2dd780c4`).
   - Two public-API narrowings (`831d834a`, `54775abf`).
   - P202's verdict commit (`f36d4018`).

   The golden-output gate found the first three byte-identical against their bases.
3. **The run.** Run 2 is a fresh run of the sealed `controls/p202_harness.py` (build, observe, assemble), with
   `target/p202-work` deleted first, from a clean checkout of the candidate commit. The baseline stays `0fa4a80a`.
   The harness writes `results/p202_record.json`. The coordinator moves run 2's record to
   `results/p202a_record.json` and restores run 1's, which stays committed.
4. **Verdict.** P202A-PASS or P202A-FAIL, in `results/p202a_verdict.json`. G0 also requires this amendment's and
   `controls/check_p202a.py`'s SHA-256s in `protocols/protocol_hash.txt`. G11 is CI green on the evidence commit.
   On P202A-PASS, the candidate's change lands on master with the evidence and P202's allowed sentences may be
   used, filled from run 2's verdict. On P202A-FAIL, `auto` stays on the forward method.

Everything else in P202 is unchanged: problems, methods, the counting rule, G1–G5 and G7–G11, tolerances, RATIO 4
and the allowed sentences. This is P202's one repair round.

## Disclosure

Run 1 was scored in full (ledger 405). Since then, the following unregistered checks have been run on run 1's
results:

- **G6 with below-floor bands left out of the number comparison only.** The band numbers pass in every problem;
  the worst excess is 0.012 of the allowance, in C. G6 then fails on counts: B, step 1, `activity:Ti52`, a flux
  parameter whose effect is 1.2e-27 in one method and 2.1e-26 in the other.
- **B's count differences.** Of B's 475 bands, 323 are below the floor. All 28 bands whose counts differ between
  the methods are among them, and 23 of the 28 are not explained by the straddle rule. Above the floor, no band's
  counts differ in any problem.
- **`check_p202a.py` on run 1's record**, as a test of the checker on real files before registration: every gate
  passes. In G6, 329 bands are below the floor (A 1, B 323, C 2, D 1, E 1, G 1). Above the floor no counts differ,
  and the worst excess is 0.012 of the allowance (C).

## Commands (coordinator)

```
git -C <worktree> checkout verdict/p202a-candidate          # clean tree
rm -rf target/p202-work && git worktree prune
systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 -p TasksMax=128 -p CPUQuota=200% -- \
  env CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2 TMPDIR=$PWD/target/tmp sh -c \
  'python3 controls/p202_harness.py build && python3 controls/p202_harness.py observe && python3 controls/p202_harness.py assemble'
mv results/p202_record.json results/p202a_record.json && git checkout results/p202_record.json
python3 controls/check_p202a.py
```
