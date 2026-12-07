# ACTINV-P201 Amendment A — the repair round: a checker that reads results band by band

P201's run 1 came from the registration commit (`4630dd50`, ledger 401). All 27 runs exited 0, and the harness
wrote `results/p201_record.json` (SHA-256 below). The checker never finished, so run 1 has no verdict.

`controls/check_p201.py` parses each result whole and holds a problem's three results at once. Problem B lists no
responses, so every tracked state gets a band, and each of B's three results is 4.3 GB of JSON (475 bands of about
9 MB over 3 steps). Parsing them does not fit in the protocol's 6 GB scope. The kernel stopped the checker at the
limit before it wrote anything.

## Changes

1. **The checker** is `controls/check_p201a.py`. It imports `check_p201.py`, which stays sealed and unedited, and
   uses its gate functions, tolerances, problem list and record schema.
   - **How it reads a result.** Each result is read line by line. Every band (`steps[i].uncertainty.responses[name]`)
     is cut out and replaced by `null`, which leaves a small skeleton, and the band's byte range in the file is kept.
   - **G2 and G5** compare skeletons. `check_p201.strip_timing` drops `steps[*].uncertainty` before comparing, so
     this is the comparison P201 registered.
   - **G3 and G4** load one forward/adjoint pair of bands at a time and apply `check_p201`'s `below_floor`,
     `compare_sensitivity_lists` and `compare_band` to it, in `check_p201`'s order.
   - **The cut is checked, not assumed.** The skeleton must parse. Every band must parse as an object. Each step's
     responses must hold exactly the cut names, each null. No band may be cut outside `steps[*].uncertainty.responses`.
     Any other layout stops the check; it never skips a band.
   - **Selftest.** It runs `check_p201`'s synthetic cases through both checkers, written to disk as ACTINV writes
     them (two-space pretty JSON). The gates and observations must be identical in the passing case and in each
     failing case: G2, G3, G4, G5, G6, G8, a missing band and the floor rule. It also refuses a band written on one
     line, which a reader that silently skipped bands would accept.
2. **The run.** Run 2 is a fresh run of the sealed `controls/p201_harness.py` from this amendment's registration
   commit. Its code under test is `4630dd50`'s plus `f3727a66`, which changes a `#[cfg(test)]` function only. The
   harness writes `results/p201_record.json`; the coordinator moves run 2's record to `results/p201a_record.json`
   and restores run 1's, which stays committed. G1 reads "the registration commit" as this amendment's.
3. **Verdict.** P201A-PASS or P201A-FAIL, in `results/p201a_verdict.json`. G0 also requires this amendment's and
   `controls/check_p201a.py`'s SHA-256s in `protocols/protocol_hash.txt`.

Everything else in P201 is unchanged: problems, methods, gates, tolerances, RATIO 4 and the allowed sentence. This
is P201's one repair round.

## Disclosure

Since run 1, the following has been seen:

- **The harness log.** Each run's exit status, wall time, peak RSS, tangent count, tracked states and ledger method.
  Problem A's timing medians are 62.1 s forward and 11.1 s adjoint.
- **The checker's failure.** Killed at the 6 GB limit, with no output.
- **The structure of `B_forward.json`.** Its top-level and step-level block sizes and its key names.
- **One mechanical test of the reader** on `B_forward.json`: 475 bands over 3 steps, 30 s, 70 MB peak. One band
  was parsed to count its keys (22); its values were not read.

No gate was evaluated on run 1, and no band's numbers were compared.

Run 1's record: `results/p201_record.json`, SHA-256 `64871736194ecc3a0a405c5a057eed248a6236f7968e0acea0ef623a4ccac624`.

## Noted, outside this protocol

A band run that lists no responses writes every tracked state's full sensitivity lists. That is 4.3 GB for
P201's bracket, with either method. Whether results should carry them by default is a separate engineering
question.

## Commands (coordinator)

Inside the protocol's bounded scope, from this amendment's registration commit:

1. Move run 1's record aside, then run `controls/p201_harness.py build`, `observe` and `assemble`.
2. Move the record to `results/p201a_record.json` and restore run 1's.
3. Run `controls/check_p201a.py`.

Outputs go under `target/p201-work`, deleted after the verdict.
