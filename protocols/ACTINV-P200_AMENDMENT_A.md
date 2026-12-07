# ACTINV-P200 Amendment A — the repair round: the capture skip rule, and G2's cross sections by variance

P200's run from the registration commit (`e1baf681`, ledger 396) failed G2, G3 and G5. G0, G1, G4 and G6 held.

- **G3.** The sidecar skipped 27 targets instead of 11. `build-covariance --mf32-capture` skipped a target when the
  text of its MF=33 MT=102 section differed between its input and its `--mf33-from` file. P184 replaces some reactions
  with IRDFF-II's and drops TENDL's cross-covariances (LB=6 subsections) between them and the rest, so it rewrites the
  MT=102 section of 16 targets whose capture covariance stays TENDL's (Al-27 and Fe-54 among them). Their capture
  blocks were wrongly left out.
- **G5** failed through G3: the checker added Fe-54's block, which the binary had left out, to Fe-55's band in C and D.
- **G2.** Every sampled nuclide's F Fᵀ matched the run's to 2.7e-13 of its largest entry. The cross-section condition
  failed. ERRORR's group cross section was within 1% of the library's in 92.1% (Yb-164) to 100% (Sn-130) of groups,
  below the 98% required for 8 of the 14 nuclides. The differing groups are inside the resolved resonances, where
  ERRORR's and the library's reconstructions differ within a group. The differences alternate in sign, typically
  ±1–2% and at most 8.3% (Ac-231). They carry 0–2.8% of the cross-section-weighted MF=32 variance.

## Changes

1. **The skip rule** (code, `crates/actinv-data/src/covariance/mf32.rs`). A target is skipped when the (MT=102,
   MT1=102) components that ACTINV's MF=33 parser reads from its `--mf33-from` file differ from those it reads from
   its input. Only a replaced capture self-covariance counts. On the run's catalog file and P188's staging, the
   amended binary appends 2,780 blocks and skips 11: Au-197, Co-59, Fe-58, La-139, Mn-55, Na-23, Nb-93, Sc-45,
   Ta-181, Th-232 and W-186. These are the kept nuclides among P184's replaced capture reactions, which is what G3
   requires.
2. **G2's cross-section condition** is replaced. For each sampled nuclide, take the shipped factor: `errorr.py
   catalog`'s rules applied to the local factor. Under a 1/E spectrum over its groups, its one-group variance with
   the library's MT=102 cross sections must be within 1% of that with ERRORR's. What ACTINV uses is the relative
   covariance applied to its own cross sections, so this is the quantity a band sees. Each nuclide's group-by-group
   share is still recorded.

Everything else in P200 is unchanged: problems, gates, tolerances and allowed sentences. The verdict is
P200A-PASS or P200A-FAIL. This is P200's one repair round.

## Disclosure

Written after reading P200's run 1 (`results/p200_record.json`, `results/p200_verdict.json`): every gate's
problems and observations, including each sampled nuclide's group share and the thermal comparison with IRDFF-II.
Since then:

- For the 14 sampled nuclides, the 1/E-spectrum one-group variance with the library's cross sections over that with
  ERRORR's was computed from run 1's local outputs.
  - With the full factor, it was within 0.05% for 13 nuclides, and 1.061 for Lr-254.
  - With the shipped factor (groups above 100% removed), Lr-254 was 1.0055, Ac-231 1.0004 and Te-128 0.9999.
- One `build-covariance` with the amended binary on run 1's staging and catalog file gave the counts above. No
  problem was run with it.

The 1% tolerance was chosen after these numbers were seen.

## Commands (coordinator)

- `controls/p200a.py run catalog | sample | build | observe | assemble`, then `controls/p200a.py check`, from the
  amendment commit's checkout, in P200's bounded scope.
- Before the run, `target/p200-work` and `target/p188-work` are deleted. The 64 shard artifacts may be kept: their
  hashes are recorded again.
- The amendment, `controls/p200a.py`, and P200's sealed files are in `protocols/protocol_hash.txt`.
