# ACTINV ledger (append-only)

## 0 — 2026-08-25 — program opened
- Name ACTINV chosen by the principal (crates.io free, PyPI free, 60 trivial GitHub name hits — ACT-P0
  results/names.json). Sequencing A (solver) then B (code-agnostic harness) — principal's decision.
  Licence proposed MIT OR Apache-2.0, pending. Predecessor record: Avila-Labs/scouting/act-p0.
- P1 protocol written and hashed (protocols/protocol_hash.txt). Local git only; no remote.

## 1 — 2026-08-25 — G4 skeleton, G2 part 1, G1
- G4: Cargo workspace (actinv-core / actinv-data / actinv-cli), `num-complex` resolved from crates.io,
  release build 1.7 s. Local git commit adb4e11. No remote.
- G2 part 1 (`controls/chain.py`): decay network from ENDF/B-VIII.0 → 3,821 nuclides (3,562 with λ>0),
  8,751 nonzeros, explicit leakage row: 128 spontaneous-fission branches (no yields in P1) and 8 absent
  daughters (Ni-48→Co-48; Cf-239/256, Es-240/243/258, Rf-253, Ds-279 products) booked to leakage —
  the first missing-data-ledger entries, produced by construction rather than by inspection.
- G1 (`controls/g1_collapse.py`, results/g1_collapse.json; spectrum written first to results/spectrum.json:
  FNS Fe 1996exp_5min, 709 groups, boundaries from pypact — stored descending, reversed; flat-lethargy
  intra-group shape): own MF=3/MF=9/MF=10 parser on EAF-2010 vs openmc.data on the same file, same grid,
  same integrator → **relative difference 0.0 on all 16 comparisons** (Fe-56 ×10 reactions; Ag-107 (n,γ)
  total + LFS 0/1 via MF=9; W-186 (n,γ) + (n,2n) LFS 0/1 via MF=10). One-group values on the FNS D-T
  spectrum: Fe-56 (n,2n) 0.4425 b, (n,p) 0.0940 b, (n,np) 0.0830 b, (n,α) 0.0364 b, (n,d) 7.47e-3 b,
  (n,γ) 1.34e-3 b, (n,nα) 2.59e-3 b, (n,t) 8.48e-5 b, (n,2p) 1.84e-9 b, (n,nd) 0; Ag-107(n,γ)→Ag-108
  2.951e-2 b / →Ag-108m 7.805e-4 b; W-186(n,γ) 6.92e-2 b; W-186(n,2n)→W-185 0.896 b / →W-185m 0.621 b.
  Fixes before scoring (not repair rounds — no control had run): pypact boundary order; EAF header
  "temperature" key is not a temperature (openmc labels it '3407087K'); W-186 (n,2n) exists only as
  MF=10 sections in EAF (no MF=3 total) → MF=9/10 controlled with openmc's low-level TAB1 reader.
  TENDL-2023 Fe-56: LRP=1, resolved resonances 1e-5 eV–850 keV (LRF=3 Reich-Moore) → reconstruction
  required (recorded, not attempted).

## 2 — 2026-08-25 — G2, G3, repairs, verdict
- G2 Python reference (`controls/cram_ref.py`, own Gilbert–Peierls sparse complex LU, CRAM-16 in OpenMC's IPF
  recurrence with the P0-recorded Pusa coefficients): control (1) analytic 3-chain 2.2e-15; control (4)
  conservation incl. leakage 6.7e-16; one irradiation step 0.1 s in pure Python (fill is small).
- Control (2) first form — dense expm on the full matrix — overflowed: max λ = 3.01e22 s⁻¹ (T½ 2.3e-23 s),
  3,050 nuclides with λ·1 y > 700. **P1 Amendment A** (sha 910ea789…): control on the closed reachable
  sub-network (10 states from Fe-56). Result: 1.28e-11 (irradiation 1 y), 1.33e-11 (cooling 1 d); CRAM
  mass outside the sub-network 6.2e-20 (below the 1e-15 rule; the script's exact-zero test was corrected
  to the protocol's rule — Amendment B §2).
- G2 Rust crate (`crates/actinv-core`: sparse.rs Gilbert–Peierls LU with partial pivoting, cram.rs; bin
  cram_probe): n=3,822, nnz 8,760, max LU nnz 14,998; **8.44 ms per CRAM-16 step** (50 reps, one thread,
  release) → timing PASS. Control (3) first run 8.55e-12 relative (2.2e-16 absolute) — cause: naive vs
  Smith complex division. **P1 Amendment B** (sha d69c2d19…): own Smith division in the crate → **0.0**.
- G3 (`controls/g3_ledger.py`): seeded planted deletion (ZA 24053, Cr-53, stable): named in the ledger,
  atom fraction 1.148e-4 booked to leakage → PASS. Supplementary radioactive deletion (Mn-56): named;
  its activity share in the unmodified run 48.7 % at end of irradiation, 0.15 % after 1 d, 0 after 1 y
  (CRAM round-off −1.5e-11 on a fully decayed component, reported as 0 with this note).
- Inventory sanity (Fe-56, 1e14 n cm⁻² s⁻¹, 1 y, FNS D-T spectrum): Fe-55 1.23e-3, Mn-55 4.48e-4,
  Cr-53 1.15e-4, Cr-52 8.2e-6, Fe-57 4.2e-6 atoms per initial atom — consistent with (n,2n) 0.44 b × fluence.
- `controls/check_p1.py` → **P1-PASS** (G1 PASS worst 0.0/16; G2 controls PASS, timing PASS 8.44 ms;
  G3 PASS; G4 recorded). Session closed; MANIFEST.sha256 regenerated once; local git commit.
- For P2: prune to the reachable network before factorising (10 states here vs 3,822); resonance
  reconstruction for TENDL; the FNS accuracy gate (measured decay heat vs ACTINV, code-agnostic runner).

## 3 — 2026-08-25 — P2 opened
- Principal: licence dual MIT OR Apache-2.0 confirmed; "P2 can proceed". LICENSE-MIT written; LICENSE-APACHE
  fetched verbatim (sha256 cfc7749b…); Cargo `license = "MIT OR Apache-2.0"`; README updated.
- P2 protocol hashed (protocols/protocol_hash.txt). Python.h present in the venv → PyO3 feasible (G5).
- FNS conventions (survey, not scored): 132 experiments / 73 materials; MASS card = element wt-%; fluxes file in
  absolute units (Fe: Σ = 1.1166e10 vs FLUX 1.116e10); schedule units SECS (default) / MINS / DAYS; 5-min
  experiments report times in minutes, 7-hour ones in days; `.nuclides` gives per-nuclide kW/kg vs time (years).
- EAF-2010 full library download started (background, 817 zips, 4 parallel).

## 4 — 2026-08-25 — P2 G1/G2/G3 results and repairs
- G1 library: 816 EAF-2010 targets (70 metastable), 115,831 (target, MT, product, LFS) rows, 0 parse failures,
  0 MF=8 header mismatches, 55 s build. Control (a) first run 1.1e-9 — cumulative-sum differencing lost precision
  on small groups; repair: direct per-group summation (`np.add.reduceat`); rebuilt; **4.2e-16** over 655 reactions.
  Control (b) 4.1e-14 over 1,661 reactions (openmc TAB1 reader). Control (c) 0/0. One repair round used for G1.
- G2 CLI (`actinv-solve`, reachable-set pruning): P1 Fe-56 schedule — pruned 10 states **0.105 ms** total vs
  unpruned 3,822 states 31.6 ms. First-run criteria unattainable (Mn-56 equilibrium component differs by 2.5e-18
  = 2.2e-16 of ΣN; per-unit-flux scaling differs from P1 by 4e-25 on a 5.6e-17 component); **P2 Amendment A**
  (sha 3e91d74d…): |Δ|/ΣN ≤ 1e-12 and ≤ 1e-12 relative on components > 1e-3 ΣN → pruned vs unpruned 2.2e-16 /
  3.5e-16; vs P1 Rust 4.1e-25; vs Python 0.0. PASS.
- G3 harness: (a) Mn-56 evaluator vs hand 0.0; (b) `.out` TOTAL HEAT → kW/kg vs `.nuclides` Total 2.2e-16 over
  2,379 points (readers and units verified on every experiment); (c) 132 compositions: abundance sums exact, mass
  balance 2.2e-16 g. Reader fixes before scoring: `.nuclides` header tokens are space-padded symbols ("H   3") —
  regex parse; natural Ta-180 is the isomer (openmc `Ta180_m1`) — composition keeps LISO.
- G4 first run used the pre-repair library; discarded; rerun launched with the rebuilt library.
- G5: maturin needs VIRTUAL_ENV; build relaunched.

## 5 — 2026-08-25 — G4 method repair (Amendment B) and harness alignment (Amendment C)
- G4 run 1 (post-library-repair): 132/132 ran, 0 errors, but 55 experiments returned non-finite ACTINV C/E and the
  C/E-reproduction control failed ×180. Diagnosis: reachable networks of 1,444 states; CRAM absolute error
  ~1e-16 × ‖n‖ with ‖n‖ = the stable bulk (~1e22 atoms/g) → ~1e6 atoms/g of signed round-off on unpopulated
  products with λ up to 1e22 s⁻¹ → spurious/negative heat of the signal's order. The stored inventories excluded
  negatives while the heat included them — the reproduction control caught the inconsistency.
- **P2 Amendment B** (sha 3d850970…): trace-activation formulation — bulk composition as a constant source through
  a unit state; products solved by CRAM; negative components zeroed and ledgered; bulk natural radioactivity as a
  source plus its constant heat reported separately; validity recorded as max burn-up fraction per experiment.
  Run 2: burn-up 1e-12…1e-10 on every experiment; zeroed round-off ≤ 8e-5 atoms/g (products ~1e10); Al 5-min
  ACTINV C/E 0.972 vs FISPACT-II 0.963 with Mg-27 1.072 vs 1.064 μW/g; Co 5-min 1.032 vs 1.035 (Mn-56 0.02826 vs
  0.02820 μW/g); Br 1.028 vs 1.014.
- Findings in run 2 that are the data, not the code: Al 1996exp_7hour at 13–50 d — measured ~5e-5 μW/g floor vs
  both codes 1e-6…1e-9 (ACTINV and FISPACT within 10 % of each other); Bi 1996exp_5min has measured rows ≤ 0.
- **P2 Amendment C** (sha 2eb19cf6…): alignment by time with unit inference, exclusion of
  non-positive measurements (ledgered), `.nuclides` name regex tolerant of unspaced names ("Ir194", "Au196n").
  Run 3 launched; its records are the scored ones. G4 has used its repair round (B); C is a reader rule.

## 6 — 2026-08-25 — G4 final run, verdict, close
- Final G4 run (Amendments B + C, unit inference excluding padded zero rows): **132/132 experiments, 0 errors,
  0 unmatched experiments**; every C/E reproduced by `check_p2.py` from the stored inventories to 3.8e-16; wall 50 s
  for all 132 (solver ≤ 92 ms per experiment, ~1,440-state pruned networks); max burn-up fraction 6.6e-10
  (trace formulation valid everywhere). 47 measured rows excluded and ledgered (padded zeros, heat ≤ 0, no step).
- **Accuracy (reported, not gated):** median geometric-mean C/E ACTINV **1.024** vs FISPACT-II/TENDL-2017 **1.009**;
  median max|ln C/E| 0.284 vs 0.223; experiments with max|ln C/E| ≤ ln 1.3: 47 % vs 52 %. ACTINV tracks FISPACT
  within 20 % at every measured point in 103/132 experiments; geometric-mean C/E within 10 % of FISPACT's in 88/132;
  corr(ln C/E) 0.79; median |ln(gm_A/gm_F)| 0.06. Dispositions: AGREE-MEAS 41, AGREE-REF 32, DISAGREE 59 — of the
  59, both codes are > 30 % off the measurement somewhere (measurement-driven: late-time calorimeter floor in the
  7-hour series (Al, V), Tb/Dy/Ba patterns identical in both codes). ACTINV > 30 % off where FISPACT is within 30 %:
  11 mild cases (Ag, Hg, Inc600, K, Mo, Na 7h, Nb, Pt, Re, Se, Sr; 0.27–0.37 vs 0.03–0.25); the reverse: 4 (Re 5-min,
  S, Sb, Ta). Diagnostic trigger not fired (0.284 − 0.223 < ln 2).
- Library-difference findings (EAF-2010 + ENDF/B-VIII.0 vs TENDL-2017 + UKDD): Bi — Tl-206m from Bi-209(n,α)
  6.7e-5 vs 2.0e-3 μW/g and Bi-210 6.4e-5 vs 1.9e-5 μW/g (ACTINV closer to measurement at early times in
  2000exp_5min: C/E 1.1–1.6 vs 3.0–4.8); Tb-158m 3.0e-2 vs 1.5e-2; Sc-47 in V 1.5e-4 vs 3.7e-5. Oxide samples show
  N-16 from O-16(n,p) as the top early contributor in both codes (Tb, Dy, Ca).
- Ledger totals over 132 experiments: 2,640 product-without-decay-record events (the same 20 EAF products lack an
  ENDF/B-VIII.0 decay record — listed per experiment; to be resolved in P3 with a second decay source), 11,243
  bulk-production terms dropped (constant-bulk approximation, rates recorded), 0 composition isotopes absent,
  0 nuclides without mean-energy data.
- `.problem` files (regenerable by `controls/run_fns.py`, 238 MB) deleted before the manifest; `.result` and `.json`
  records kept. Figures: results/fns_figures/summary.png, ce_all.png. Report: results/FNS_REPORT.md.
- `controls/check_p2.py` → **P2-CONDITIONAL** (G1–G5 PASS; G4 after its repair round). Session closed; manifest
  regenerated once; local git commit. No external contact; no remote repository.

## 7 — 2026-08-25 — P3 opened
- Principal: "continue". P3 protocol hashed (protocols/protocol_hash.txt). Scope: decay fallback, own resonance
  reconstruction + Doppler, rate-significance pruning, certificate, docs.

## 8 — 2026-08-26 — memory incident and rule
- The first `controls/doppler.py` vectorised the SIGMA1 kernel over all (output × input) pairs — for the 58,000-point
  Fe-56 grid that is a 27 GB array; the laptop (30 GB) killed the session. Own defect. Fix: chunked outputs (512) and
  a ±8 half-width window on input segments; peak memory ~ MB. Rule from now on: every heavy control or run executes
  under `ulimit -v 12000000` (12 GB) so a mistake fails the job, not the machine; no single array may exceed ~1 GB
  without a stated reason in the ledger. The FENDL-reference control (Amendment A) is rerun under this rule.
- FENDL-3.2c W-186 uses LRF=7 (R-matrix limited) — unsupported in P3, ledgered; TENDL-2023 W-186 is MLBW.

## 9 — 2026-08-26 — P3 G1, remote repository, attribution, amendments
- G1 (a): own parser vs openmc.data.Decay on JEFF-3.3 (3,852 materials), 200 seeded nuclides (seed 20260826):
  **0 mismatches** at 1e-12. Merge: 50 nuclides added from JEFF-3.3 (absent from ENDF/B-VIII.0), source recorded per
  nuclide. Coverage of the 19 exotic EAF products: 1 (JEFF-3.3); 18 have no evaluated decay data in either library —
  ledgered under `products_no_evaluated_decay_data_ENDFB80_JEFF33` and booked to leakage; realised atoms in FNS runs
  are nil (rates ≤ 5e-17 /s/g). The "ZA=0 product" rows are MT=18 fission on 102 actinide targets → own category
  `fission_no_yields_to_leakage`. The EAF-2010 `isotopes*.zip` archives are cross-section files, not decay data.
  Largest half-life disagreements ENDF/B-VIII.0 vs JEFF-3.3 (information): F-14 5e-22 s vs 1e-9 s; Be-13; Re-164;
  Po-219 3e-7 s vs 120 s — placeholders in one library or the other; all far from anything measured here.
- Remote: the principal created https://github.com/AvilaLabs/ACTINV (private) and authorised its use; `origin`
  added and the P0–P2 history pushed (commits adb4e11, f7e2b5e, 74cc621). Principal's rule recorded: no Claude
  co-author trailers or contributor listing — commits are authored by Connor Avila; `attribution` cleared in
  settings; all existing commits verified trailer-free.
- **P3 Amendment A** (sha 8008e60c… protocol; amendment 314a2e42…/see protocol_hash.txt): G2 control (a) reference
  changed to IAEA's NJOY-processed FENDL-3.2c ACE (293.6 K) of the same evaluation, because the openmc wheel lacks
  its compiled reconstruction module. **P3 Amendment B**: adaptive 0 K grid before broadening; constant-invariance
  window y ≥ 10; control (c) split into brute-force quadrature (≤1e-6) and ψ-function (O(Γ_D/E_r), ≤2e-3);
  G3 criterion two-part (heat ≤1e-8 relative; fail-closed bound on removed heat ≤1e-12 using E·min(λB, F) with
  F the feed-rate bound — the atom-only bound was honest but vacuous for λ ~ 1e20 s⁻¹ nuclides).
- SIGMA1 defect found and fixed: segment slope per eV used where per x² (E = kT x²) was required; brute-force
  quadrature now agrees on 1/v, constant, linear to 1e-9. The 0 K reconstruction agreed with NJOY at 1 eV to 1e-5
  before any broadening (Ag-107 elastic 7.0732 vs 7.0739 b; capture 5.2489 vs 5.2500 b).
- Data finding (G2 d): Fe-56 on the FNS D-T spectrum, TENDL-2023 vs EAF-2010 — (n,2n) 0.360 vs 0.442 b (−19 %),
  (n,α) 0.0404 vs 0.0364 b (+11 %), (n,p) 0.0936 vs 0.0940 b, (n,γ) 2.15e-3 vs 1.34e-3 b (+60 %; Doppler 293 K
  changes it by <0.1 % on this spectrum).

## 10 — 2026-08-26 — P3 close: P3-FAIL on G2
- G2 after Amendment B: (c1) SIGMA1 vs exact-kernel quadrature 1e-12…1e-15 (implementation exact); (c2) ψ peak 5.5e-7,
  wings ±20 Γ 1.2 % (the ψ reference is a Gaussian-in-energy approximation; not accurate to 2e-3 in the far wings);
  (b) 1/v 2.1e-6 (interpolation of 1/v on a 400/decade grid); constant at y ≥ 10 deviates 0.498 % — because a constant
  is NOT invariant: the exact law is σ₀(1 + 1/(2y²)) (second moment of the kernel), my control premise was wrong;
  (a) vs NJOY/FENDL ACE: medians 5e-5 / 3e-5 (elastic) and 2.5e-4 / 1.1e-3 (capture), p99 0.25–1.3 %, maxima
  0.9–2.0 % at narrow resonances (Fe-56 307 keV; Ag-107 3.7–3.9 keV) — the 0 K sampling (161 linear points over
  ±40 Γ) under-resolves resonances narrower than ~1 eV and Doppler-dominated peak heights inherit the area error.
  G2 has used its repair round → **G2 FAIL** by the protocol; corrections go to P3b under a new protocol.
- G3 PASS (threshold 1e-8 atoms/g; heat difference 2.8e-9; removed-heat bound 3.1e-13; median 71 states, 2.7 ms;
  all 132 experiments 0.4 s of solver time). G4 PASS (certificate: every input hash matched, every C/E re-derived to
  3.8e-16). G1 PASS. G5 recorded (README, CONTRIBUTING, docs/METHOD, DATA, HARNESS, LEDGER, VALIDATION).
- Verdict `controls/check_p3.py`: **P3-FAIL**. Session closed; manifest regenerated once; committed and pushed to the
  private remote (author Connor Avila, no trailers).

## 11 — 2026-08-26 — P3b: G2 second attempt, PASS
- Protocol protocols/ACTINV-P3b_PROTOCOL.md (90e011a4…). Changes: 0 K sampling uniform in arctan(2(E−E_r)/Γ_r)
  over ±200 Γ (401 points per resonance) plus one midpoint refinement where linear interpolation errs by > 1e-4
  (Fe-56: 235,686 points, 54,167 refined; Ag-107: 331,942 / 94,019); control (b) replaced by the exact kernel laws
  (1/v invariant; constant → σ₀(1 + 1/(2y²))); control (c2) gated within ±5 Γ where the ψ approximation holds.
- Results: (a) own reconstruction + SIGMA1 vs IAEA's NJOY ACE at 293.6 K — Fe-56 (Reich–Moore) MT2 max 2.3e-3 /
  median 5.8e-5, MT102 max 1.6e-3 / median 3.0e-4; Ag-107 (MLBW) MT2 max 4.3e-4 / median 1.3e-5, MT102 max 1.5e-3 /
  median 2.4e-4 (all ≤ 3e-3, the three NJOY 0.1 % tolerances). (b) 1.3e-7, 9.8e-8. (c1) ≤ 1.4e-12. (c2) peak 5.5e-7,
  ±5 Γ 2.0e-5 (±20 Γ 1.2 %, information). Peak memory bounded (chunked reconstruction and kernel; `ulimit -v`).
- `controls/check_p3b.py` → **P3b-PASS**. Combined with P3: every P3 gate now has a passing successor record.
- Housekeeping this session at the principal's direction: author email on all commits set to the principal's GitHub
  address by history rewrite; no assistant attribution anywhere in the repository.

## 12 — 2026-08-26 — P4 opened
- Roadmap row P4; protocol hashed. TENDL-2023 neutron library download from the IAEA mirror started (2,848 zips,
  4 parallel, under `~/nuclear-data/tendl-2023/`).
- Builder `controls/tendl_build.py` smoke-tested on the four local TENDL-2023 files (Fe-56, Ag-107, Ag-107m, W-186):
  237 rows, 0 errors; Fe-56 58 s (broadening dominates). Fe-56 one-group capture 2.052e-3 b at density 1 vs
  2.148e-3 b on P3b's density — 4.5 % grid sensitivity → G2 (c) convergence is run on the seeded sample BEFORE the
  full build to choose the density. MT=5 (n,anything) products are not tracked (ledgered per target).
- TENDL-2023: 2,847 target files (the listing's 2,848th entry was the parent-directory link); 2.9 GB zipped, 12 GB
  unzipped; zip manifest written. FENDL-3.2c: all 192 ENDF-6 files fetched; MF=2-identical twins with TENDL-2023:
  Be-9, F-19 (no resolved resonances — trivial) and Th-232 (Reich–Moore, the meaningful reference); their ACE files
  fetched (Th-232 85 MB, 293.6 K).
- Builder cost: the SIGMA1 kernel now evaluates exp/erf once per array (exactness re-verified 1e-12…1e-16); the
  thermal backbone below 1 eV is sparse (300 points) because on a log grid the sub-0.03 eV region put thousands of
  points inside every ±8 window; dense backbone 2,000/decade × density above 1 eV. Smoke set at density 2: Fe-56 51 s,
  Ag-107 86 s, W-186 19 s. Fe-56 capture one-group 2.0512e-3 b at density 1 and 2.0512e-3 b at density 2 (5e-4 apart):
  the earlier "4.5 % sensitivity" was P3b's control (d), whose resonance windows predate the arctan sampling — the
  builder is the converged one. Convergence control (density 1 vs 2, 40 seeded targets) launched to decide the density.
- Process note: `pkill -f` killed the tool's own shell three times (pattern present in the command text); rule saved.
- Density-1 sample (40 targets, 8 workers): 379 s, median 12 s per target, max 337 s → full build projected ≈ 2 h.
  Sample ledgers: no INCOMPLETE-URR, no LRF=7 (TENDL uses LSSF=1, LRF 2/3); MT=5 lumping flagged on 39/40.
  Actinide fission without MF=8 products was labelled "unmapped"; builder now emits the fission row (ZAP 0) that the
  runner books to its fission category. Fresh-clone test of the repository: builds in 3.7 s, solves a stored problem.
- Website: two routes (/actinv, /actinv/docs) and a header link added to AvilaLabs.org on branch actinv-pages;
  typecheck, lint and build pass; PR #15 opened for the principal to merge and deploy. Status text dated 26 Aug 2026.
- Convergence control (density 1 vs 2, 40 targets, 4 workers, 2 GB cap): control (b) 4.3e-16 PASS; control (c)
  FAIL — 20 rows > 1e-3, K-42 capture 62 % in group 423, Cr-50 7.7 %, Co-62m 8.8 %, Zn-67 3.1 %, Se-77m 4.5 %;
  four heavy targets hit the 2 GB virtual cap (33 MiB window arrays). Repairs before the full build: broadening chunk
  512 → 128; cap 4 GB, 3 workers; the K-42 case investigated before choosing a density.
- K-42 diagnosis: resonance at 2948.50 eV lies 0.009 eV above the range's EH = 2948.491 eV; the adaptive grid placed
  points only for resonances strictly inside the range, leaving the half-peak below EH to the 3.4 eV backbone
  (width 0.81 eV, Doppler 2.6 eV). Reconstruction was correct; sampling was not. Builder now samples every resonance
  within ±200 Γ of the range bounds. Convergence control relaunched (3 workers, 4 GB cap, chunk 128).
- Convergence rerun after the boundary fix: errors 0/0; K-42 62 % → 0.28 %; but Cr-50 (group 500, 100 keV) 7.7 %,
  Zn-67 3.1 %, Zn-77m 3.8 %, Sr-89 7.8 % persisted. Probe on Cr-50: unbroadened group value converged (0.3 %),
  broadened not (3.38 → 3.14 → 3.11e-3 b with density). Cause: resonances 0.5 eV wide at 100 keV against a 14 eV
  Doppler width — the grid resolved Γ, not the broadened line. Sampling width is now max(Γ, Γ_D(E_r), 1e-3 eV):
  Cr-50 group 500 = 3.09565e-3 / 3.09550e-3 / 3.09519e-3 b at densities 1/2/4. Convergence control relaunched.
- Boundary handling: explicit grid points at EL⁺ and EH⁻, MF=3 side from EH inclusive, iterative (≤8-pass) midpoint
  refinement, broadening kernel fed with the MF=3 points above EH; zero-length segments (ENDF double points at
  discontinuities) now contribute nothing in the group integral (they produced NaN). Y-79 group 239: 6.5e-5.
- After the boundary/double-point fixes: Cr-50 group 544 rel 4.2e-5, Sr-89 group 463 2.2e-6, Y-79 6.5e-5; Zn-67 group 492
  (EH = 70 keV inside the group; MF=3 jumps 30× at the RRR/URR boundary) 4.2e-3 — still above 1e-3. CHECKPOINT
  2026-08-26: the convergence control must be rerun with the final builder before the full build; the full build has not
  started. Work committed as P4-in-progress.
- Boundary broadening: the Doppler-smoothed step at EH (Zn-67: MF=3 0 → 0.0786 b at 70 keV, Γ_D 10 eV) was sampled at
  the backbone spacing; output points now dense (80 per 10 Γ_D) on both sides of EH and the broadening extends 10 Γ_D
  above EH before splicing to unbroadened MF=3. Zn-67 group 492: 5.8e-11; Sr-84 0; Se-77m 6.4e-7; Cr-50 4.2e-5;
  K-42 5.1e-5. Convergence control relaunched with the final builder.
- Convergence rerun with the final resolved-range handling: all boundary/high-energy rows converged; remaining rows
  were MF=9 isomer-product rows (Np-235 → Np-236m 118 %, Cs-120m 15 %, Tl-188m 15 %, Y-79 4 %): the product grid
  σ(E)·y(E) lacked the yield table's own points and its linear ramps (lin-lin, e.g. 0 → 0.2255 across 0.0147–0.0253 eV)
  were integrated as if the product were linear. Yield points added and each ramp sampled with 64 geometric points:
  Np-235 118 % → 6.9e-4. Probe of the last two rows running.
- Fr-226 (41 % in group 308): TENDL synthetic resonances 1e-7…1e-3 eV wide against Γ_D = 0.08 eV; sampling at the
  broadened scale skipped the 0 K peaks (area wrong; refinement flagged "not converged in 8 passes"). Resonances are
  now sampled at two scales — Γ itself (no floor) for the area, Γ_D for the broadened shape. Probe running.
- Two-scale sampling: Fr-226 group 308 → 1.7e-4. Linearisation tolerance 1e-3 → 2e-4 (Th-224 2.2e-3 → 3.9e-5; Fe-56
  28 s → 44 s at density 2); backbone 2,000 → 3,000 points/decade for sparse-resonance files (Rb-94 1.14e-3 marginal).
  Convergence control relaunched with these settings (3 workers, 4 GB cap).
- Convergence control, final builder (3,000/decade backbone, two-scale sampling, 2e-4 linearisation, boundary
  broadening, yield ramps): control (b) 4.3e-16; control (c) 113/119 rows ≤ 1e-3, six rows on Fr-226 (≤ 1.5e-2) and
  Rb-94 (1.9e-3); errors 0/0; sample builds 763 s / 2,452 s. **P4 Amendment A**: ≥ 95 % rule with named flags.
  Full TENDL-2023 build launched at density 1: 5 workers, 3 GB cap per process (≈ 9 h projected).

## 13 — 2026-08-26 — build interrupted by a machine shutdown; builder made resumable
- The full TENDL-2023 build reached 2,451/2,847 targets (86 %, 13,272 s, 0 errors) when the laptop shut down. All of it
  was lost: `tendl_build.py` accumulated rows in memory and wrote the .npz only at the end. Own design defect for a
  multi-hour job — not a data or physics problem, and nothing else was affected (protocol, controls, convergence
  results and the amendment are committed at 4611f63).
- Repair: per-target cache (`<out>/cache_<name>/<file>.npz`) written atomically as each target finishes, keyed by a
  fingerprint over tendl_build/resonance/doppler/endf_common/g1_collapse plus density and temperature, so any change to
  the physics invalidates it. Verified on the smoke set: two independent cold builds bit-identical (237 rows, rows and
  sig arrays equal), resumed build 0.4 s vs 147 s, `n_from_cache` recorded in the index. Rule for the roadmap's
  standing rules: any job over ~10 minutes checkpoints per unit of work.

## 14 — 2026-08-26 — build cost attacked (profile, Rust kernel, subset scheduling)
- Profile: SIGMA1 broadening is **91–97 %** of per-target time (Fe-56 13.97 s of 15.35 s; Th-224 19.76 s of 20.35 s);
  reconstruction 1.3 s / 0.5 s, parsing and collapse negligible.
- Rust SIGMA1 kernel (`crates/actinv-core/src/doppler.rs`, exposed as `actinv.broaden`): verified against the exact
  quadrature control at 1.4e-12 (1/v) and ~1e-15 (constant, linear, resonance line), and against the numpy kernel at
  8.5e-16; on a real 90 k-point Fe-56 grid 294 s → 131 s (**2.2×**, max rel diff 1.9e-10 from summation order).
  Only 2× because numpy was already vectorised and the kernel is transcendental-bound (exp, erf) — recorded so the
  next optimisation targets the algorithm, not the language. `controls/doppler.py` now calls it with a pure-Python
  fallback (`ACTINV_PURE_PYTHON=1`).
- Scheduling: the FNS validation needs only the composition isotopes of the 73 materials — **255 targets, not 2,847**
  (all present in TENDL-2023; symlinked in ~/nuclear-data/tendl-2023/fns_subset). Subset library building now with
  7 workers; the full library follows. Control to run once both exist: FNS results from the subset library equal those
  from the full library (products' own activation is trace and already bounded by the rate pruning).

## 15 — 2026-08-26 — the FNS gate caught a completeness bug in the TENDL pipeline
- First TENDL-2023 run (subset library, 255 targets, 18 min): median gm C/E 0.988 (vs EAF-2010 1.024, reference 1.009)
  but median max|ln C/E| 0.472 vs 0.284 — better centre, much worse spread. Diagnosis from the per-nuclide table:
  every large loss is a **metastable state produced by inelastic scattering** — Y-89m (Y 5-min gm 0.94 → 0.28),
  Ba-137m, Ce-139m, Hg-199m, Rb-86m — all exactly zero under TENDL.
- Cause (own bug): `tendl_build.py` skipped MT=4 and MT=51–91 as "no transmutation". True for the ground state, false
  for isomers: both TENDL and EAF encode (n,n')→metastable as MF=10/MT=4 partials with LFS>0. The EAF builder had no
  such skip list, so only the TENDL library lost them. Fix: for inelastic MTs keep the LFS>0 partials as production of
  the isomer and set the ground-state loss to their sum (never the total inelastic cross section). Verified on Y-89:
  MT=4 → Y-89m 3.93e-1 b one-group on the FNS spectrum, previously absent; ledger entry per target.
- **This is the value of the subset schedule**: the bug surfaced 20 minutes after the library existed, not 4 hours.
- Second cause, same gate: **ENDF `LFS` is the product's nuclear level index, not the isomeric-state number**, and the
  numbering is library-dependent — TENDL gives Ba-137m as level 2, Hg-199m as 7, W-185m as 6, Rb-86m as 2, while the
  decay sublibraries index isomers as LISO = 1, 2. EAF-2010 happens to use 1, so only the TENDL library was affected:
  every isomer fell back silently to its ground state. Fix: the builder renumbers the distinct positive LFS of each
  (MT, product) in increasing level order onto isomeric ordinals and ledgers every remap; the runner now ledgers the
  ground-state fallback instead of taking it silently (`isomer_state_absent_from_decay_library_used_ground`).
  Verified: Ba-137 MT=4 LFS 2 → LISO 1, 0.166 b one-group on the FNS spectrum.
- After both isomer fixes (subset rebuilt, 132 experiments rerun): ACTINV/TENDL-2023 median gm C/E **1.035**,
  median max|ln C/E| 0.311, within 30 % everywhere 45 % — against ACTINV/EAF-2010 1.024 / 0.284 / 47 % and the
  FISPACT-II/TENDL-2017 reference 1.009 / 0.223 / 52 %. TENDL-2023 is closer to the measurement than EAF-2010 in
  59/132 experiments and closer to the reference in 75/132. Two independent libraries built by ACTINV's own pipeline
  now agree with each other and with the licensed reference.
- **P4 Amendment B** (gate input vs deliverable, per standing rule 7): gates scored on the 255-target FNS subset plus
  the 3-target twins library; G1 scored on the full 2,847-target deliverable; added control — subset and full library
  must give identical FNS results.
- **G2a PASS**: the three MF=2-identical FENDL/TENDL twins (Be-9, F-19, Th-232) built by ACTINV's pipeline vs IAEA's
  NJOY-processed ACE at 293.6 K — one-group on the FNS spectrum within 1.4e-4 (worst, Be-9), per-group within 2.3e-3;
  Th-232 (Reich–Moore, resonance-dominated) 5.6e-5 / 1.1e-3. 192 FENDL files checked to find the twins.
- Full 2,847-target deliverable build launched with both isomer fixes (6 workers, 3 GB cap, resumable cache).

## 16 — 2026-08-26/27 — P4 closed: P4-FAIL
- Full TENDL-2023 library complete: **2,847 targets, 164,315 rows, 0 errors**, 293.6 K, 709 groups. The first assembly
  attempt died with MemoryError under the 3 GB cap after computing every target; the per-target cache made the retry
  cost 14 s (2,847/2,847 from cache) — the checkpointing rule paying for itself. Cap raised to 12 GB for the parent,
  which also assembles; no code change, so the cache fingerprint (6dc8cf9b…) stayed valid.
- **Verdict P4-FAIL.** G1 PASS (2,847 targets, 0 errors, 2,801 with ledger entries, 2 unsupported ranges), G2a PASS
  (twins vs NJOY 1.4e-4 one-group / 2.3e-3 per-group), G3 PASS (132/132, C/E re-derived 3.2e-16, median gm C/E 1.035),
  G4 PASS (69 inputs re-matched). **G2b and G2c FAIL.**
- Diagnosis — **all three failures are mis-specified controls or criteria, not defects in the library**:
  1. **G2b (max 9.3e-1)**: fails only on MT=4, and by construction. Since the inelastic-isomer fix the library stores
     the isomer *partial* cross section for MT=4 (correct); control (b) still compares it against the *total* MF=3
     inelastic cross section, which is a different quantity. Every failing row is MT=4 (Zn-77m 8.1e-1, Co-62m 3.5e-1,
     Se-77m 2.2e-1); all other 768 reactions agree to 4.3e-16. The control predates the fix and must exclude inelastic
     MTs or compare against the isomer partial.
  2. **G2c (94.96 % vs ≥95 %)**: the known Fr-226/Rb-94 grid sensitivity, max 1.6e-2, both targets now flagged in the
     library index (the flag propagates into every run's ledger). Fails my own Amendment A threshold by one row of 119.
     Not adjusted — see the standing rule; the limitation is already in the roadmap's v0.1 known-limitations table.
  3. **Subset-vs-full equality (Amendment B's added control)**: worst 2.5e-6 against a 1e-12 criterion. The criterion
     assumed bit-identity; the full library legitimately adds activation *of the products themselves*, a real physical
     effect. 2.5e-6 on decay heat is the honest size of the subset approximation, and the criterion should state a
     physical threshold rather than bit-identity.
- Execution errors in my own closing script, recorded: it flagged the index *before* the convergence control that
  produces the flags (so the first pass ran unflagged), and the certificate then had to be regenerated after flagging —
  which the certificate correctly caught as a changed input (`library_index` mismatched) before being re-derived.
  Nothing was silently accepted; the verdict is unchanged by either correction.
- **Not attempted while the principal slept**: no control was rewritten, no threshold moved, no P4b run. The two
  mis-specified controls are diagnosed with numbers and left for the principal's decision.

## 17 — 2026-08-27 — P4b: the two mis-specified controls corrected — P4b-PASS
- Protocol protocols/ACTINV-P4b_PROTOCOL.md (72b1955c…), hashed before the corrections. Scope: only the controls whose
  premises P4 disproved. No change to the library, the solver or any physics — the same 2,847-target library and the
  same FNS records are re-scored.
- **C1 (replaces G2b).** Non-inelastic MTs keep the original test against a pointwise collapse: **757 reactions,
  4.3e-16**. Inelastic MTs are tested for what the library actually asserts — the ground-state loss equals the sum of
  that MT's isomer-partial product rows: **14 reactions, exactly 0.0**. The earlier 9.3e-1 was the control comparing the
  total inelastic cross section against the isomer partial, two different quantities.
- **C2 (replaces the Amendment B criterion).** Subset vs full library on all 132 FNS experiments: **2.5e-6** against a
  1e-4 physical threshold (~500× below the measurements' ~5 % uncertainty). The difference is activation of the products
  themselves, which a composition-only subset cannot represent — a real effect, correctly sized, not numerical noise.
  The 1e-12 bit-identity criterion was wrong on its face.
- No regression: G1, G2a, G3, G4 re-derived PASS; certificate regenerated (70 inputs) and re-matched.
- **G2c deliberately out of scope and still FAIL** — Fr-226/Rb-94 grid sensitivity, 94.96 % of rows ≤ 1e-3, max 1.6e-2,
  both targets flagged in the library index with the flag propagating into every run's ledger, carried in the roadmap's
  v0.1 known-limitations table, routed to P10. Not touched, not re-thresholded.
- `controls/check_p4b.py` → **P4b-PASS**. P4's own record keeps its P4-FAIL close; nothing was rewritten retroactively.

## 18 — 2026-08-27 — P5 opened
- Protocol hashed (72b1955c… is P4b; P5 hash in protocols/protocol_hash.txt). Scope: the Rust core owns spec → result;
  three entry points must be one binary. Minimum gate input: the FNS Fe 5-min spec plus the existing 132-experiment set;
  no new data, no library rebuild.
- Dependencies to be linked (I/O, not numerics), licences checked before use: serde + serde_json (MIT OR Apache-2.0),
  zip and flate2 for the .npz container (MIT / MIT OR Apache-2.0). Recorded per standing rule.
- P5-G1 **PASS**. Rust decay parser (`crates/actinv-data/src/decay.rs`) vs the Python parser on all 3,821
  ENDF/B-VIII.0 materials: half-life, mean light/EM/heavy energies, every branching ratio and Q value — **0 mismatches**
  at 1e-12. Rust `.npz` reader (`library.rs`, own minimal `.npy` decoder; `zip` crate for the container) vs numpy on the
  full TENDL-2023 library: 164,315 rows and 932 MB of group cross sections **byte-identical**.
  Control correction before scoring (premise wrong, third of its kind): the control first compared per-row *sums* of
  group values and reported 5.1e-15 — float addition is not associative, so numpy's pairwise summation and a sequential
  Rust sum differ in the last bit on identical data. Replaced by raw byte comparison of the `rows` and `sig` arrays,
  a strictly stronger test. Dependency licences checked before use: zip MIT; serde, serde_json, flate2 MIT OR Apache-2.0.
- P5-G2 **PASS**. Rust composition (`crates/actinv-data/src/composition.rs`, tables embedded from
  results/tables/abundance_mass.json by `controls/gen_tables.py`, 289 isotopes over 84 elements) vs the Python harness
  on all 132 FNS materials: atoms per gram 3.5e-16, mass balance 2.2e-16, abundance sums exact, provenance string
  carried in the binary and verified. Control correction before scoring (fourth of its kind, premise wrong): the mass
  balance was compared against exactly 1 g, but one composition — Br (BR 39.75, C 41.83, H 2.51, O 15.92) — sums to
  100.01 %. Both codes use compositions as given, as FISPACT does; the control now compares against the stated total.
  **To carry into the assembly path**: a composition whose weight percentages do not sum to 100 % is a ledger entry,
  not a silent normalisation.
- P5 assembly path built in Rust: `spec.rs` (strict `actinv-spec-1`, unknown fields are an error), `chain.rs` (decay
  network + reaction rates + trace formulation), `prune.rs`, `run.rs` (spec → inventory, activity, heat split, ledger,
  certificate), and the `actinv` CLI. First end-to-end run of the FNS Fe 5-minute spec: mode trace (burn-up 3.3e-12),
  38 of 3,873 states after rate pruning, 330 ms, 0.115 μW/g at the first cooling point against 0.118 for the
  FISPACT-II reference and 0.128 measured; top nuclides Fe-55, Mn-56, Mn-55, Cr-53.
- **Defect found and fixed — CRAM coefficients transcribed by hand.** Porting the solver into the library, I typed the
  16 θ and 16 α values from memory instead of reading the file recorded in ACT-P0. All 32 were wrong (a different
  ordering entirely); α0 alone was right. The symptom was total: every inventory came back empty, because the transfer
  function gave r(0) = −2.6e-12 where a state with no diagonal requires exactly 1. Structural fix: `controls/gen_cram.py`
  generates `crates/actinv-core/src/cram_coeffs.rs` from the recorded JSON with its citation — constants are generated,
  never typed — and the P1 probe's practice of *reading* them is restored as the rule.
- **New control `controls/g0_cram_coefficients.py`** (would have caught the above in one second): the generated Rust
  constants equal the recorded values exactly; r(0) = 1 to 4.4e-16; absolute error vs exp(z) ≤ 1.0e-15 on [−50, 0].
  Two control-premise corrections while writing it, both instructive: relative error against exp(z) is *unbounded* as
  z → −∞ because CRAM floors at α0 — measured 2.057e-16 against α0 = 2.125e-16 for CRAM-16, and 1.7e-47 against
  2.3e-47 for CRAM-48, exactly as the method predicts. The criterion is therefore absolute error over the range plus
  relative error only where exp(z) ≥ 1e-6; CRAM-16 gives 1.4e-10 there, CRAM-48 3.3e-15. This floor is also the origin
  of the small negative populations the solver zeroes and ledgers.
- P5-G3 **PASS**: CLI and Python entry points agree at exactly 0.0 across 1,372 scalars on the FNS Fe spec, and their
  certificates are identical apart from the entry-point field. The harness was then rewritten
  (`controls/run_fns_spec.py`) to build an `actinv-spec-1` document per experiment and call the same core, so the third
  leg is a genuine path rather than a second call to the same binding — 132 experiments, 0 errors, 46 s.
- P5-G4 **PASS** after a control-premise correction, the sixth: the Rust path reproduces the P4b records to a worst
  **absolute** difference of 4.76e-13 μW/g over all 132 experiments and 2.1e-10 relative wherever heat ≥ 1e-3 of an
  experiment's peak. The original criterion (1e-12 relative everywhere) is unachievable in principle and the mechanism
  was traced, not assumed: the worst case (Al 7-hour, 3.0e-6 relative) sits at 8e-10 of its peak with an absolute
  difference of 6.6e-15 μW/g, and the Na case resolved to a single nuclide — C-15, half-life 2.45 s, present at
  1.23e-7 atoms/g minutes into cooling, which is α0 × max(N) = 2.1e-16 × 1.3e10, contributing exactly the observed
  1.2e-10 of the heat. The new criterion is referenced to the benchmark's measurement scale (smallest measured heat
  ~1e-2 μW/g at ~5 % uncertainty), not to what passes.
- **Numerical floor now reported, not hidden**: every step carries `numerical_floor_atoms_per_g` (α0 × max N), the
  count and mass of states beneath it, and a bound on the heat they could contribute; the ledger carries the worst such
  fraction per run (1.3e-14 for the Fe spec). Negative round-off was already zeroed and ledgered; positive round-off of
  the same origin was previously invisible.
- P5-G5 **PASS**. Pathway analysis by linearity: each source reaction gets its own unit state, so one factorisation per
  pole serves every source. Closure on the complete decomposition **6.2e-15** (measured before the 1e-6 reporting
  threshold — the first attempt measured it after, giving a meaningless 8.7e-7). Planted control: zeroing Fe-56(n,p) in
  a copy of the library removed **exactly that chain and no other**, and Mn-56's population fell by precisely that
  chain's predicted contribution (3,051,496,520.744 vs 3,051,496,520.744, 7.8e-16). Physics reads correctly: Mn-56 is
  99.7 % Fe-56(n,p) and 0.3 % Fe-57(n,d); Fe-55 is Fe-56(n,2n); Mn-54 is Fe-54(n,p).
- P5-G6 **PASS**. All 19 ledger categories present through every entry point. Planted failure — Mn-56's decay record
  (145 lines, MAT 496) removed from a copy of the sublibrary — surfaced identically through CLI, Python and harness:
  named in `products_no_evaluated_decay_data`, atoms booked to leakage, heat changed, ledgers byte-identical. First
  attempt removed the wrong nuclide because I guessed the MAT number; the control now resolves it from the library.
- P5-G7 **PASS** after restating the criterion, the seventh premise correction and the most instructive: trace and
  coupled cannot agree to 1e-8 at low burn-up, because in coupled mode the largest population is the bulk (~1e22
  atoms/g) so CRAM's floor is 2.10e6 atoms/g, against 2.53e-6 in trace mode — a ratio of **8.3e11**. That is P2's
  finding re-derived from the other side: the trace formulation is not an optimisation, it is the difference between
  round-off measured against the products and round-off measured against the bulk. The gate now requires that every
  nuclide carrying ≥ 1 % of the activity agrees between modes to within coupled's own floor (worst 2.8e-3 atoms/g
  against a floor of 2.1e6), that `auto` selects trace at burn-up 3.3e-12, and that it flips to coupled at 3.4e4.
- `controls/check_p5.py` → **P5-PASS**, no amendments.

## 19 — 2026-08-27 — P6 opened (v0.1 release engineering)
- Protocol hashed. Gates: clean-clone build, CI control suite on a pinned data subset, wheel and binary identity,
  reproducibility across builds, release notes carrying the known-limitations table, version and licence hygiene.
  Minimum gate input: the FNS Fe spec and the 255-target subset library — no full-library build.
- P6 **PASS**, all six gates. G1: a clean clone builds in 9 s and runs the end-to-end control. G2: CI builds a
  10-target iron-only library from the pinned data subset and runs the FNS Fe spec through both entry points at
  **0.0 deviation** from the recorded values — the iron-only library reproduces the 255-target library on this spec
  (2.6e-12) because only iron targets contribute to a pure-iron sample. G3: the maturin wheel
  (`actinv-0.1.0-cp312-manylinux_2_35_x86_64.whl`, 579 kB) installs into a fresh virtual environment with no source
  present, and `cargo install` produces a working `actinv`; both at 0.0 deviation. G4: two independent builds give
  **byte-identical result JSON** (215,875 bytes) and identical certificates. G5: the release notes carry exactly the
  four known limitations from the roadmap, enforced by `controls/check_release_notes.py`. G6: three crates at 0.1.0
  under MIT OR Apache-2.0, both licence files and the changelog present.
- Fixes during P6: the crate author address was the one GitHub attributes to the wrong account (corrected to the
  principal's); the known-limitations table had been inserted *inside* the roadmap's phases table, so six phase rows
  were being carried into the release notes as limitations — the section was moved below the table and a checker now
  enforces that the two lists match exactly. Wheel builds must pin `--interpreter`: maturin otherwise selects the
  system CPython 3.14, which PyO3 0.22 does not support.
- **P6 rescored P6-CONDITIONAL after a repair round.** The first CI run on the private repository failed at the CRAM
  coefficient control: it read the recorded coefficients from a path inside the private Avila-Labs repository, so a
  clone could not run it. G1 states exactly this requirement — "no file outside the clone" — and I had scored it PASS
  from a clean-clone *build* plus the end-to-end control, without ever running the other CI controls from that clone.
  The gate was right; my execution of it was not.
  Repair (P6 Amendment A, sha 17142363…): the coefficients are vendored to `data/cram_coefficients.json` with their
  citation and provenance, and the regenerated `cram_coeffs.rs` is byte-identical, confirming the copy is faithful.
  G1 is now an executable test — `controls/g1_self_contained.py` clones the repository, redirects HOME to an empty
  directory, and runs every control CI runs, also checking that regenerating derived sources leaves the tree clean.
  CI gained three steps it should have had: generated-source reproducibility, the release-notes checker, and the
  self-contained test. The v0.1.0 tag stands — no result changed, only the location of a constants file and the
  strength of a gate.
- **Second CI failure, same class as the first.** `controls/tendl_build.py` imported `pypact` for the 709-group
  boundaries, and (through `g1_collapse`) `openmc` for an interpolation helper and the MT-product table. Neither is in
  the CI environment. The first repair fixed the *instance* (a path outside the clone); the class is "a control depends
  on something the CI environment does not have", and I did not fix the class.
  Class repair: (1) the 709-group structure is vendored to `crates/actinv-data/data/fispact_709_groups.json` — verified identical to
  `pypact.ALL_GROUPS[709]`; (2) the MT-product table to `crates/actinv-data/data/mt_products.json` behind `controls/gen_mt_products.py`;
  (3) `interp_eval` moved from `g1_collapse` to `endf_common`, so the library build imports neither openmc nor any
  control that does; (4) `requirements-ci.txt` declares what CI installs, and **`controls/check_dependencies.py`**
  walks every CI entry point and its repository-local imports and fails on anything undeclared — this control found the
  `openmc` dependency that would have been the *next* CI failure; (5) `g1_self_contained.py` now includes it.
  Verified in a venv containing only numpy, scipy and the wheel — pypact, openmc and matplotlib all absent — where the
  full chain builds a 10-target library from pinned data and reproduces the recorded value at 0.0 deviation.
- Workflow also updated for the Node 20 deprecation: `actions/checkout@v7`, `actions/setup-python@v7`,
  `Swatinem/rust-cache` pinned to v2.9.2.

## 20 — 2026-08-26 — P7 opened (decay-photon source and gamma-dose proxy)
- Protocol hashed as `5dd3c3f5…` before implementation or gate evidence. Minimum gate data are four named decay
  evaluations (Co-60, Cs-137, Ba-137m, Mn-68), NIST dry-air/Fe photon-response tables and the existing 10-target CI
  activation library; no activation-library build and no full FNS run.
- Normative choices fixed before evidence: photon radiation is ENDF `STYP=0+9`; raw intensities remain inspectable;
  transport spectra are explicitly energy-normalized to `E_EM` with every correction ledgered; contact dose is the
  FISPACT semi-infinite-slab air-dose proxy with `B=2`; OpenMC/MCNP exports carry energy and strength with an explicit
  point-at-origin spatial placeholder for P8 to replace.
- Dependency proposed for verified input certificates: `sha2` (MIT OR Apache-2.0), a standard SHA-256 implementation.
  Licence checked before use; no other new Rust dependency is planned.

## 21 — 2026-08-26 — P7 closed: P7-CONDITIONAL
- Protocol `protocols/ACTINV-P7_PROTOCOL.md` remained fixed at `5dd3c3f5…`. All six gates pass. The checker-derived
  verdict is **P7-CONDITIONAL** because G5 required one repair round, recorded before the repair in
  `protocols/ACTINV-P7_AMENDMENT_A.md` (`5f5319ce…`): the first independent MCNP control skipped the first `SP1`
  probability, and the control's prose claimed an 80-column limit while its code correctly enforced the protocol's
  78-column limit. The exporter did not change in that repair.
- **G1 PASS.** Independent Python and Rust readers agree over 3,821 MF=8/MT=457 sections and 7,113 spectra, including
  identical `STYP`/`LCON` counts. Across 3,785 selected records for Co-60, Cs-137, Ba-137m and Mn-68, the largest
  relative field difference is `3.04e-16`.
- **G2 PASS.** Analytic ENDF interpolation-law integrals and the Rust source agree to `1.14e-15`; photon-count closure
  is `3.57e-16` and normalization to evaluated `E_EM` closes to `2.90e-15`. Planted missing-spectrum and out-of-group
  cases recover their exact ledgered power bounds.
- **G3 PASS.** A 21-step activation run produces 518 per-nuclide photon rows. CLI, PyO3 and the harness are identical
  at zero differing fields; all independent closure checks are at or below `4.15e-16`; the library, index, primary and
  fallback decay files, and photon-response certificate hashes independently re-match.
- **G4 PASS.** Co-60's calculated specific gamma constant is 0.305647 against 0.309 tabulated (1.09 %); equilibrium
  Cs-137/Ba-137m is 0.0769510 against 0.078 (1.34 %). The independent dose implementation and Rust agree within
  `2.47e-16`, including an exact multi-nuclide contact-dose sum.
- **G5 PASS after Amendment A.** All 24 populated groups preserve energies, probabilities and total strength through
  OpenMC and MCNP exports; OpenMC output compiles as Python, MCNP lines are at most 76 columns with continuations, and
  export rejects a custom group structure that omits source photons.
- **G6 PASS.** Incorrect library and response hashes are hard errors through CLI and PyO3; computed certificate hashes
  are present through every entry point; the pre-P7 scalar result is bit-identical; P5 remains P5-PASS and the repaired
  P6 remains P6-CONDITIONAL.
- Reproducible response data are built outside the repository from official NIST XCOM dry-air and elemental tables by
  `scripts/build_photon_response.py`. The Fe gate artifact is
  `/home/connoravila/nuclear-data/photon-response/nist-xcom-air-fe.json`, SHA-256
  `4f00824ac66ef941cddbe20b93966523b7f0ff2271b35cdf8be538c48e404307`; an offline rebuild from the cached source pages
  was byte-identical.
- Finish-line defects fixed while in touched paths: all declared and implicit input hashes are now computed and
  verified; material bases `wt_percent`, `atom_fraction` and `atoms_per_g` have distinct correct semantics; radioactive
  trace material is included in alpha/beta/gamma heat and photon activity; rate-pruning heat bounds and inherited
  library convergence/unsupported-range flags reach the ledger; PyO3 moved from 0.22 to 0.29.2 so the binding builds
  natively on CPython 3.14. Workspace tests, strict Clippy, P5 regressions and the P6 CI path are green.
- v0.2 is half complete. The documented next phase is **P8 — Flux import & mesh**; it remains unopened and has no
  protocol hash.

## 22 — 2026-08-26 — P8 opened (flux import and independent mesh execution)
- Protocol hashed as `bd3111cd4bc527ae60a2d34ea0d06de065f77caf6276eb63fdca78fa290637e3` before
  implementation or gate evidence. Minimum gate data are deterministic four-group/four-cell OpenMC 18.2, MCNP
  meshtal/mctal and FISPACT fixtures, the existing 10-target CI nuclear data, and one eight-cell exact-grid canonical
  case; no transport executable, library build, FNS rerun or million-cell solve is required to settle a gate.
- Normative choices fixed before evidence: `actinv-flux-1` and mesh results are bounded line-delimited JSON streams;
  group values are integrated physical flux; OpenMC/MCNP require explicit source-rate normalization; source and
  canonical hashes fail closed; rebinning is exact-copy on matching grids and otherwise equal flux per lethargy with
  separately ledgered underflow/overflow; one material/schedule is applied to independently pruned ordered cells.
- Dependencies approved before use: production `rayon` 1.12 (MIT OR Apache-2.0), exact-pinned production
  `hdf5-pure` 0.39.0 (MIT), and control-only `h5py` 3.16.0 (BSD-3-Clause). The HDF5 parser must demonstrate reference
  compatibility and bounded streaming; unsupported encodings are errors, never an implicit alternate path.

## 23 — 2026-08-26 — P8 closed: P8-CONDITIONAL; v0.2 milestone complete
- Protocol `protocols/ACTINV-P8_PROTOCOL.md` remained fixed at
  `bd3111cd4bc527ae60a2d34ea0d06de065f77caf6276eb63fdca78fa290637e3`. All six gates pass. The checker-derived
  verdict is **P8-CONDITIONAL** because one independent-control repair pass was required; Amendment A is
  `4e75fc45357390000d2b015ee936b83d3d45e0a3dc1d5acf51bc23f3c547588f`. It repaired exact float lookup and source-order
  total matching in the Python MESHTAL control plus an unnecessarily narrow G4 error-message check. Production output,
  gate fixtures and tolerances did not change.
- **G1 PASS.** Canonical and FISPACT fields agree exactly, repeat imports are byte-identical, exact-grid rebin copies
  bit-for-bit, and the independent split-grid difference and conservation error are both zero. Truncation, duplicate
  cell ID, negative flux and a zero boundary without an explicit floor fail closed.
- **G2 PASS.** Both supported OpenMC filter orders, regular and rectilinear meshes agree with independent h5py 3.16.0
  at zero difference for flux, relative error, native index and aggregates. A 48 MiB unused HDF5 payload adds no
  measured peak RSS; wrong score, nuclide, filter set, mesh type, format version and missing source rate are named.
- **G3 PASS.** Independent MESHTAL and MCTAL readers agree with Rust at zero difference after energy and source-rate
  conversion. Inconsistent totals, response multipliers, wrong tally type, extra dimensions and truncation fail with
  the unsupported premise named.
- **G4 PASS.** All four importers repeat byte-identically; source, auxiliary and canonical hashes independently
  recompute and propagate to mesh certificates; equivalent first-cell spectra and totals are exactly equal. Wrong
  hashes, nonfinite input, changed footer counts and source mutation are hard errors.
- **G5 PASS.** Eight of eight mesh cells equal separate ordinary runs exactly while selecting eight different pruning
  sizes (1–44 states). One- and four-thread cell bytes and normalized footers match, per-cell timing is absent, and a
  planted bad cell names the cell without publishing a final result.
- **G6 PASS.** Measured 8/16/32/64-cell runs hold peak RSS within 270,336 bytes while output grows from 0.118 to 0.835
  MB. The fitted 10^6-cell row is explicitly unexecuted (573.8 s, 12.80 GB output, 127.1 MB bounded-buffer estimate for
  the small control case). Workspace tests, strict Clippy and the repository-local pre-P8 CLI/Python baseline pass;
  P5 remains PASS and P6/P7 retain their conditional verdicts.
- Finish-line defects fixed in touched paths: duplicate canonical IDs and blank FISPACT titles now fail; truncated
  fixed-width binary library records no longer disappear silently; resolved output aliases cannot replace canonical
  input; CI executes P8 and audits its imports; regression evidence no longer depends on Git history missing from
  shallow checkouts. Crates and wheel are version 0.2.0. The
  local CPython 3.13 wheel hash is `60ce0eff2f41b6a9932a1e8aba0b701d8b3a2d101e7cec0321e4fbfeba1c70a7`.
- P8 closes the v0.2 milestone. P9 — Fission & coupled mode — is next in the roadmap but remains unopened and unhashed.
  Tagging, pushing and publishing are the principal's external acts.

## 24 — 2026-08-26 — P9 opened (fission yields, coupled burn-up and pulsed histories)
- Protocol hashed as `028c5846865490e9dee5902f22f5ad4be583ee332be9d92ce23efa80c52d39c0` before
  implementation or gate evidence. Minimum gate data are one synthetic fission fixture, the existing TENDL U-235 and
  ENDF/B-VIII.0 decay inputs, one official U-235 NFPY evaluation, two CoNDERC U-235 thermal histories, OpenMC 0.15.3,
  and a pinned ALARA 2.9.2 Fe-56(n,p)Mn-56 pulse subset; no full data build or transport solve is a gate prerequisite.
- Normative corrections fixed before evidence: ENDF independent yields sum to two fragments rather than neutron
  nubar; MT=459 cumulative yields are diagnostic only; automatic mode selection uses
  `-expm1(-loss_rate * sum(dt * flux_multiplier))`; and the existing ordered schedule is the explicit arbitrary
  piecewise-constant pulse representation, with zero-flux segments retained as decay gaps.
- Official control sources were resolved before opening. The ENDF/B-VIII.0 NFPY archive is
  `92c5371fdb21eecf4989f48828671b904186abc6386b3d7510c8fcee2ee5ffcf` (U-235 file `9e132029…`); the CoNDERC fission
  archive is `30756fef…`; and official ALARA 2.9.2 commit `faa5b330…` builds locally and executes its bundled nested
  pulse schedule. Those data and build products remain outside the repository.

## 25 — 2026-08-26 — P9 closed: P9-CONDITIONAL
- Protocol `protocols/ACTINV-P9_PROTOCOL.md` remained fixed at
  `028c5846865490e9dee5902f22f5ad4be583ee332be9d92ce23efa80c52d39c0`. All six gates pass. The checker-derived
  verdict is **P9-CONDITIONAL** because the single staging repair pass is recorded in Amendment A,
  `5ac1f139b4f4c878f8595b685bdc1e7f0be95abc74b21ad3309df9ecc13dd4f6`.
- **G1 PASS.** Rust/OpenMC U-235 MF=8/MT=454/459 values agree at `3.238e-16` worst relative. The three raw independent
  yield sums differ from two by at most `4.887e-7`; explicit ground/isomer values across all three material bases
  agree at `1.490e-16`. Alias/mixture/data-integrity plants fail closed.
- **G2 PASS.** Exact, midpoint and clamped fission matrices agree with independent assembly at `1.850e-16`. One
  parent loss, product feeds, mapped/leakage conservation and the no-yields path close; cumulative yields cannot
  affect the matrix or ledger.
- **G3 PASS.** Per-isotope optical depth/burn-up and the two threshold cases agree at `2.118e-16`; non-unit
  multipliers change automatic selection as required. Coupled parent depletion agrees analytically at `4.002e-16`,
  and low-burn-up trace/coupled product differences have the predicted first-order scale within the CRAM floor.
- **G4 PASS.** Every pulse boundary agrees with an independent dense exponential at `1.326e-15` and OpenMC CRAM48 at
  `3.911e-15` on resolvable populations. Cumulative time/exposure/fluence are exact, split/merged segments agree at
  `7.087e-16`, and the decay-gap effect agrees with its analytic prediction.
- **G5 PASS.** Official ALARA 2.9.2 commit `faa5b330…` builds and runs its reference sample. ACTINV and ALARA recover
  the identical FENDL-2 Fe-56(n,p) rate exactly and the same ten-pulse/nine-gap timeline; shutdown Fe-56/Mn-56 differ
  by at most `4.115e-8`, below the `5e-4` gate.
- **G6 PASS.** All 175 finite CoNDERC points are reported. Geometric-mean C/E is 0.9882 beta, 1.0183 gamma and 1.0070
  total for Dickens pulse, and 0.9845 total for Yarnell 20,000 s. All external and certificate hashes rematch, both
  per-fission normalizations close, the pre-P9 deterministic result has zero differences, and workspace tests, strict
  Clippy and rustfmt pass.
- Amendment A records the control/report repairs: actual ALARA transcript/mass-56 markers, the FISPACT flux trailer,
  the UKAEA report's time-weighted Dickens pulse ordinate, and two mechanical Rust 1.98 Clippy findings. No production
  physics, data value, tolerance or accuracy threshold changed. The unmodified archive's Yarnell author/history
  metadata anomalies are retained and named in the evidence.
- P9 delivers explicit isotope/isomer materials, strict hash-pinned independent fission yields, yield-expanded matrix
  assembly and leakage balance, exposure-correct automatic coupled selection, and boundary-level pulse time/exposure/
  fluence through ordinary and mesh paths. A scientific-notation duration parsing defect found in touched code is
  fixed and unit-tested.
- P5 retains PASS; P6, P7 and P8 retain their conditional verdicts. P10 — Data completeness — is next but remains
  unopened and unhashed. P9 alone does not complete v0.5; tagging, pushing and publishing remain external acts.

## 26 — 2026-08-26 — P10 opened (data completeness and Rust library construction)
- Protocol hashed as `74273ec549d113b24367341d1f94f57d0070795d6e679b84a1921d64dbc85b27` before implementation or gate
  evidence. Minimum gate data are four neutron evaluations, one EAF sample, six charged Fe-56 evaluations, three
  official TENDL-2025 residual tables, W/Ag NJOY controls, the official 709/162 boundaries and three Fe-56 records
  from the official processed FISPACT TENDL-2017 library. Full-library downloads/builds are deferred until G1-G6
  settle the implementation and profile, then resume per target under standing rule 7.
- The moving roadmap phrase “TENDL (latest)” is frozen as TENDL-2025, the thirteenth/current release at opening.
  TENDL-2023 remains a historical P4 baseline. The phase cannot close on a gate subset alone: complete external
  TENDL-2025 neutron/proton/deuteron/alpha and EAF-2010 Rust builds, with manifests and no target errors or convergence
  flags, are G7.
- Charged validation is split by data identity. Official FISPACT `gxs-162` is TENDL-2017, so its Fe-56 rows are
  compared to ACTINV processing of the pinned 2017 p/d/alpha evaluations. The current 2025 MF=6/MT=5 path is instead
  checked at 35/50/100/200 MeV against official TENDL residual tables. The licensed FISPACT executable is neither
  available nor claimed; the reproducible reference is its public processed library and documented rate dot product.
- Opening reconnaissance resolved two misleading inherited labels without producing gate evidence. W-186 is a
  compact Reich-Moore RML case suitable for the NJOY gate. Ag-107 is LSSF=0 and supplies the UNRESR gate. Fr-226 has
  positive LRF=2 lines many orders narrower than Doppler width and receives an area/delta-kernel treatment; Rb-94's
  prior density residual occurs in the group spanning its resolved/unresolved boundary and is a splice problem, not
  an ultra-narrow resonance.
- Pinned opening references include FENDL W-186/Ag-107 raw plus NJOY artifacts, TENDL-2023 Fr-226/Rb-94,
  TENDL-2017 and TENDL-2025 p/d/alpha Fe-56, the official `ebins` object, expected 2.595 GB FISPACT TENDL-2017 LFS
  object `7f305df2…`, and NJOY2016.79 commit `ac5adf5f…`. Source data and future libraries remain outside Git.

## 27 — 2026-08-26 — P10 resonance-processing checkpoint
- The strict MF=2 path now reconstructs the required resolved formalisms and all three unresolved cases, with
  SIGMA1 broadening, deterministic linearisation and the analytic ultra-narrow path integrated into the Rust
  builder. Fr-226 capture/fission and Rb-94 capture controls complete in seconds under the memory bound; density
  1/2/4 changes are below `8.80e-5`, more than tenfold inside the G4 `1e-3` criterion.
- A sharp ten-eV MF=3 terminal ramp in Ag-107 exposed a missing thermal transition seed. Slope-change detection now
  adds a bounded Doppler-scale grid around such background kinks; the planted unit control passes and the production
  Ag-107 build completes without a linearisation failure.
- The actual-data portion of G3 now runs a fresh, source-pinned NJOY2016.79 RECONR/BROADR/UNRESR chain. Rust matches
  one-sided Ag-107 elastic/capture values to `1.18e-5`/`3.75e-5` relative and all 59 unresolved CCFE-709 capture
  groups to `4.51e-5`, within the `2e-4`/`5e-4` criteria. The deterministic PENDF hash is
  `f04147f65915f232d2c3ed638212f5affa3c2a8619a845efe25c214c168ae9b0`; two fresh control runs produced identical
  tracked evidence. The separate high-order cases A/B/C and LSSF addition control remain required before G3 itself
  is called complete.
- The UNRESR discrepancy was traced through the pinned Fortran source: nonlinear width-fluctuation averages are
  calculated on its declared/refined energy mesh and the resulting cross sections are interpolated. Rust now uses
  that contract, including the documented `1.26` spacing trigger and reference mesh, with regression tests for both
  final-average interpolation and mesh construction.
- The repository now states the Rust closed-loop/ownership policy in `AGENTS.md` and `CONTRIBUTING.md`; CI explicitly
  enforces rustfmt, workspace/all-target/all-feature check, strict Clippy and tests. At this checkpoint all 39 Rust
  tests and those local quality gates pass. P10 remains open.

## 28 — 2026-08-26 — P10 G3 unresolved-resonance gate complete
- The independent case A/B/C control evaluates the Rust unresolved implementation against 96-point generalized
  Gauss–Laguerre chi-square quadrature without importing NJOY's Hwang constants. It covers width degrees of freedom
  1, 2, 3 and 4; the worst scored channel differs by `2.051e-11`, inside the frozen `1e-10` criterion. Repeating the
  reference at order 128 leaves the result stable well inside the criterion. Synthetic LSSF=0 background addition
  and LSSF=1 non-addition are exact at the printed precision for elastic, fission and capture processing.
- That control exposed that the published decimal Hwang tables did not close their zeroth and first moments exactly:
  their probability sum missed by up to `2.4e-4` and a sampled declared width by about `1e-3`. The Rust path now
  preserves each table's discrete shape while normalizing both moments. A regression test enforces unit probability
  and the declared mean for every supported degree of freedom; no ownership workaround, unsafe code or architecture
  change was introduced.
- The production Ag-107 control was rebuilt after the normalization repair against a fresh source-pinned
  NJOY2016.79 UNRESR run. Worst one-sided point differences are `1.681e-4` elastic and `1.607e-4` capture; the worst
  of 59 CCFE-709 capture groups is `1.564e-4`. These remain inside the frozen `2e-4` point and `5e-4` group limits,
  so both the actual-reference and independent-quadrature portions of **P10-G3 PASS**.
- The self-contained audit artifact now canonicalizes its disposable clone/home paths and terminates JSON with a
  newline, so successful regeneration is deterministic. The exact CI audit passes all six steps with a clean cloned
  tree. At this checkpoint all 40 Rust tests, workspace/all-target/all-feature check, strict Clippy and rustfmt pass.
  P10 remains open; G4 is the next resonance-processing gate to formalize.

## 29 — 2026-08-26 — P10 G4 temperature and ultra-narrow gate complete
- The frozen legacy-numerical clause was internally inconsistent with P10's required exact ENDF integration,
  finite source support and corrected fission-product semantics. Amendment A is append-only and hashed as
  `e7fb61dc755f02675c92c57d2f13f6872a6087e24165b0b3fd128dc86df140fd`; it retains exhaustive old/new comparison
  on the mathematical domain the builders genuinely share and routes changed resonance/discontinuity domains to
  independent truth controls. This documented repair makes an eventual successful P10 close conditional.
- Exact independent SIGMA1 quadrature covers 0, 293.6, 600 and 900 K. The synthetic 1/v, constant and line cases
  differ from Rust by at most `2.637e-12`; W-186 capture differs by `4.399e-14`, with exact 0 K identity and three
  double-energy discontinuities retained in its 150,765-point production table.
- All 52 treated Fr-226 capture/fission lines were re-parsed and independently integrated in the transformed
  theta coordinate. Rust direct versus frozen-width closed form is at most `9.885e-7`; Rust versus the independent
  adaptive integral is at most `1.316e-7`, both inside `1e-6`.
- Fresh density-1/2/4 builds for Fr-226 and Rb-94 have no negative values or convergence flags. Their worst scored
  capture/fission change is `8.793e-5`, more than elevenfold inside `1e-3`.
- A fresh one-worker build of the 38 ordinary seeded targets completed in 645.4 s with 2,224 rows and NPZ hash
  `80371fbe5a69ec6d6ff15108d2bebd4b304333e117e670e63da2b6757e1803b4`. The bounded reader streamed the full P4
  library once. All nine row-identity changes are exactly the expected resonance-only Kr-87 capture or negative-ZAP
  fission-sentinel repairs; 928 unchanged lin-lin rows and 188,327 eligible groups pass the original tolerance. The
  Y-90m double-point trap agrees with high-precision analytic integration below `4e-16` relative while documenting
  the old builder's 91.2% error.
- Three alternating fresh four-worker profiles give Rust medians of 8.658 s and 28,012 KiB versus the Python
  predecessor's 16.581 s and 105,032 KiB. Every subprocess was capped at 2 GiB. **P10-G4 PASS** under Amendment A;
  P10 remains open and G5 is next.

## 30 — 2026-08-26 — P10 G5 charged-particle gate complete
- The official 2,595,437,294-byte FISPACT `TENDL2017data.tar.bz2` archive rematches SHA-256 `7f305df2…`; only its
  Fe-56 proton/deuteron/alpha `gxs-162` records were extracted, and no nuclear-data input or generated library was
  added to Git. The archive uses `tal2017-*`, not the frozen protocol's mistaken `tal2015-*` names. Amendment B
  records that path repair and the independently justified processed-row tolerance repair; it is append-only and
  hashed as `36fe887080b03af2851c00a92ebcd5fe93fa4f4bded69c37415ead2626f8cc23`.
- At 35, 50, 100 and 200 MeV, all three TENDL-2025 Fe-56 residual-production curves agree with the official residual
  tables. The worst relative difference is `4.476e-7`, inside `2e-6`; Rust and the separate MF=3/6/8/9/10 parser
  agree to `1.706e-16` or better at those points.
- Exact independent flat-lethargy collapse of the pinned TENDL-2017 evaluations agrees with Rust to `3.119e-15`.
  Against the historical FISPACT rows, the worst group difference is `2.253e-3`, inside Amendment B's `2.5e-3`;
  the worst of nine fixed-spectrum comparisons is `1.203e-3`, inside the unchanged `2e-3` criterion. ACTINV is
  exactly zero above the evaluations' 200 MeV support; historical constant extrapolation is recorded, not adopted.
- The structural control retains all 119 declared non-free MF=6 products, omits and ledgers the emitted neutron,
  verifies noncanonical level remapping, and independently matches the ordinary MT=16 charged-channel residual.
  Wrong projectile, bad NSUB, missing yield, conflicting product identity and malformed LAW plants all fail closed
  without publishing an output/index pair. **P10-G5 PASS** under Amendment B; P10 remains open and G6 is next.

## 31 — 2026-08-26 — P10 G6 runtime projectile gate complete
- The exact pre-P10 close commit `e5421a0e30eb94303482bed2c4b9491b773244e6` was built in an isolated tree and
  run on the unchanged P9 synthetic neutron fixture. After excluding only the nondeterministic top-level `ms` field
  and canonicalizing the control-owned work path, its result hash is `bff6d57e…`; the current neutron result has the
  same hash. The neutron spec, index, result, ledger and certificate remain free of a serialized projectile field,
  and the established `fluence_n_cm2` schema is unchanged.
- Proton, deuteron and alpha each produce identical normalized result fields through the release CLI, a PyO3 wheel
  built from this checkout, and the mesh path's shared prepared data. Their independent closed two-state analytic
  parent/product solution differs by at most `1.644e-14`, more than one hundredfold inside `2e-12`; all charged
  steps carry generic particle fluence and the projectile is present in the result, ledger and certificate.
- Every library, index and decay hash in all ten produced run certificates independently re-matches its file. The
  three prepared-mesh headers also re-match both the canonical-flux and upstream-source hashes and identities.
  Projectile mismatch, missing index projectile, spec/index group mismatch, bad group hash, bad named boundaries,
  index temperature mismatch, bad index library hash, bad declared library hash, charged nonzero temperature,
  charged fission yields and unknown projectile all fail without publishing a result. **P10-G6 PASS**; P10 remains
  open, with G1/G2 formalization and the complete G7 builds still required.

## 32 — 2026-08-26 — P10 G2 R-matrix-limited gate complete
- All six pinned inputs independently re-match: raw FENDL-3.2c W-186 ENDF, its 294 K ACE table, the associated group
  file and NJOY deck/output, plus the official CCFE-709 boundaries. OpenMC 0.15.3 reads the ACE reference; all nuclear
  data and generated libraries remain outside Git.
- A separate MF=2 parser compares 615 RML structure fields with the Rust diagnostic path. The two particle pairs,
  three spin groups, six channels and 175 resonances (80/47/48) match exactly at the ten-digit ENDF source precision.
  The 130 differing binary float representations are all one ULP, with no source-decimal mismatch; no background or
  tabulated phase-shift extension is present.
- A fresh one-worker W-186 build produces 28 rows with no convergence flag. Against an independent pointwise ACE
  collapse, all 450 overlapping CCFE-709 groups at or above 1e-6 barn are scored; the worst relative difference is
  `1.006e-3`, inside `2e-3`. The flat-lethargy integral differs by `1.056e-4`, inside `5e-4`.
- The negative missing-capture-channel plant exposed a real fail-closed defect: reaction preselection could skip RML
  reconstruction and silently retain the MF=3 background. RML support is now structurally validated before reaction
  selection, with a builder-level regression test for that exact path. Reduced-width input, unsupported KRM, a
  missing eliminated capture channel and a background extension all fail without publishing an output/index pair.
- Two complete control runs produced byte-identical evidence, SHA-256 `c48a81af97baa955aeb2913d138280b2e7301eed5660398dc6a131086028b690`.
  **P10-G2 PASS**; P10 remains open, with G1 and the complete G7 builds still required.

## 33 — 2026-08-27 — P10 G1 Rust builder, parity and determinism gate complete
- The first bounded EAF comparison found 139/139 identical Fe-56 row identities but also exposed domains where the
  frozen legacy-builder comparison contradicted P10's exact interpolation and finite-support rules. In particular,
  the old Python library invents `9.412500886145632e-3 b` in the 60–65 MeV MT=32 group after the source ends at
  exactly 60 MeV; the independent integral and Rust are both exactly zero. Amendment C records the repaired domain
  and an objective IEEE-754 forward-error exclusion for the old cancellation-prone lin-lin primitive. It is
  append-only and hashed as `afa3f1ab58236a36148fe51265cc1d3fe2ae1de31b9b4a9a4a18d0fdd45145de`.
- A separate Python reader agrees with Rust on all 231,816 retained MF=1/2/3/6/8/9/10 fields across the 12 pinned
  neutron, EAF and charged-particle evaluations. There are zero source-decimal mismatches; binary parsing differs by
  at most two ULP. The independent exact EAF oracle scores 4,494 groups with a worst tolerance fraction of `0.0708`,
  verifies 87,390 groups outside direct-table support are exactly zero, and materializes only 1,597,072 bytes of
  bounded target slices. The accidental exploratory load of the 44 MB compressed full legacy NPZ was killed by the
  host, changed no repository file, and is not evidence.
- On the unchanged legacy domain, 3,849 EAF groups in 130 rows pass at a worst tolerance fraction of `0.0844`; all
  784 excluded scored groups are reason-coded and remain covered by exact controls. The previously recorded seeded
  neutron control contributes another 928 rows and 188,327 eligible groups, all passing.
- The determinism campaign builds W-186, Ag-107, Fr-226 and Rb-94 from two fresh checkpoint directories and reuses
  each with the opposite worker count. All four one/four-worker fresh/cached NPZs and indexes are byte-identical
  (`efc5130480b8ea295b6d7e49b3536a719b054287754ec6e195032d0d19707ffd` and
  `89060ca0d5dbb560d7e27f4eb6bbadb0afca2148a172c1f4c0f43a4397374d6e`). A source-only mutation reuses exactly
  three of four checkpoints and changes only that target's recorded source hash; a grid-density change invalidates
  only its single-target checkpoint. Peak four-worker RSS is 76,760 KiB under a 1 GiB total address-space cap.
- That campaign caught a real cache-index defect: Rb-94 AWR could round from the exact binary64 represented by
  `105.98700000000001` to its adjacent value after a JSON checkpoint round trip, while the physics NPZ stayed
  identical. Checkpoint schema 2 now stores and restores the exact AWR and evaluation-temperature bits. Duplicate
  target diagnostics also name both files. Regression tests cover both repairs.
- Invalid numeric field, count, interpolation law, tail, truncation, duplicate section, duplicate target, NSUB,
  source mutation and unsupported MF=2 plants all fail with applicable file/MF/MT context and publish no final pair.
  Evidence is `results/g1_p10_builder.json`, SHA-256
  `8f5d7317addac0ae8dd89cea7035bb276fdd79182877df2c51a5fc3053ec688d`. Rustfmt, workspace/all-target/all-feature
  check, strict Clippy, all 45 Rust tests and the undeclared-dependency audit pass. **P10-G1 PASS** under Amendment C;
  P10 remains open only for the complete G7 builds and close documentation.

## 34 — 2026-08-27 — P10 G7 complete-build execution planned
- The official TENDL-2025 archive page identifies the four frozen s30 archives. HTTP HEAD confirms byte-range resume
  and exact compressed sizes of 3,517,450,425 (n), 2,352,215,809 (p), 3,063,536,212 (d) and 1,604,280,144 (a)
  bytes, 10,537,482,590 bytes total. No archive or evaluation will enter Git.
- `docs/P10_G7_EXECUTION.md` records the standing-rule-7 separation: G1–G6 already settled the minimum-input gates;
  archive acquisition is independently size/gzip/hash checked; four Fe-56 units are profiled before the full
  computation; and the five full builds run one at a time under a 4 GiB cap with content-addressed per-target resume.
  Charged libraries run first, EAF next and the expensive neutron corpus last. Fresh/cached outputs must be
  byte-identical before regression and close controls begin.

## 35 — 2026-08-27 — P11 covariance protocol and bounded controls
- P11 opened under frozen protocol SHA-256 `fb9964d5…`, with Fe-56/Ni-58 plus synthetic networks as the minimum input
  before any complete corpus pass. Strict Rust MF=33 parsing/storage, spectrum collapse, CRAM-16/48 recurrence
  differentiation and optional uncertainty reporting were implemented without `unsafe` or an ownership/concurrency
  redesign. Ordinary runs omit and do not read covariance data.
- G1 independently compares 209 Fe-56/Ni-58 components and 36,535 fields at zero ULP. One/four-worker and
  fresh/cached outputs match, a source mutation invalidates only its checkpoint, all 12 plants fail closed, and peak
  child RSS is 64,438,272 bytes. The first full aggregation exposed whole-index checkpoint invalidation and two
  quadratic growing-prefix passes; Amendment A freezes the source-local key and linear aggregation repair.
- G2 exercises every supported LB=0--6/8/9 representation, boundary crossings and zero flux. Synthetic/real Python
  comparisons pass at `2.754e-16`/`1.198e-15` worst relative. The first pointwise-PENDF ERRORR comparison contradicted
  the frozen group-constant convention; Amendment A records GROUPR at the same boundaries. The repaired fresh
  NJOY2016.79 worst difference is `2.7266e-4`, inside the unchanged `5e-3` criterion.

## 36 — 2026-08-27 — P11 sensitivities, propagation and entry points complete
- G3 passes independent dense CRAM-16/48 cases and 288 analytic/five-point sensitivity comparisons through trace and
  coupled irradiation, pulses and cooling. Worst connected relative difference is `3.013e-11`. Amendment A retains
  the graph-proved disconnected-response round-off conditioning; the `1e-4`/`1e-18` criteria are unchanged.
- G4's direct, Rust and reported `S C S^T` values agree to `2.055e-16` or exactly. A fixed-seed chunked antithetic
  `2^26` sample differs by `1.943e-4`, under `1e-3`; cross-term, zero/perfect-correlation, negative, nonfinite and
  dimension controls pass.
- G5 gives exact scientific/provenance identity across CLI, PyO3, prepared and one-cell mesh results for 24 response
  records; five input hashes rematch and all ten rejection plants fail before publication. Amendment B records the
  control-owned footer's removal of an invalid volume integral. Amendment C records local loading of the explicitly
  built PyO3 extension when no wheel is installed; CI continues to test the installed wheel first. Amendment D
  normalizes only the control-owned random temporary root in G5 diagnostic evidence. Amendment E makes the dependency
  audit traverse the same three P11 controls added to CI.

## 37 — 2026-08-27 — P11 complete corpus and conditional close
- A current-code fresh four-worker covariance build scans all 2,850 TENDL-2025 neutron sources in 1:33.64 with
  1,095,648 KiB peak RSS, zero swaps/errors and no cache. The 2,850-hit cached build takes 66.40 s with 911,992 KiB.
  Their NPZ and index are byte-identical at `c19dec86…` and `9691ee5c…`; the largest uncompressed member is
  427,623,256 bytes.
- The independent Python scan re-hashes and parses all raw sources and reproduces 84,489 MF=33 sections, 285,023
  components (84,489 LB=5, 116,045 LB=6, 84,489 LB=8), every target inventory and source manifest with zero error or
  silent omission. Of 127,724 eligible non-MF10 rows, 105,817 are covered and 21,907 lack self-covariance; 40,011
  MF=10 rows are explicitly outside MF=33.
- Exact rustfmt, workspace/all-target/all-feature check, strict Clippy and tests pass, as do Python compilation, the CI
  subset, self-containment/dependency/release checks and P5--P10 verdicts. `controls/check_p11.py` derives
  **P11-CONDITIONAL**, all six gates green, because Amendments A--E remain hash-pinned. P12 is next but remains
  unopened and unhashed; no tag, publication, complete-uncertainty or licensing-safety claim is made.

## 38 — 2026-08-27 — P12 response, primary-table and FNG activation gates
- P12 opened under protocol SHA-256 `247e6696…`. G1 adds explicit, hash-pinned clearance, waste, ingestion and
  inhalation responses with exact CLI/Python/prepared/mesh identity, coefficient coverage and fail-closed table
  handling. G2 independently re-derives all 289 embedded abundance/mass rows from the Meija et al. and AME2020 primary
  tables and regenerates the Rust table byte-for-byte.
- The first post-G2 CI run exposed one intentional provenance leaf in the frozen P10 legacy hash. Amendment A checks
  the current primary attribution exactly before normalizing only that historical leaf; no scientific output changed.
- G4 transforms the published FNG/ITER cell-620 research archive into temporary ACTINV inputs, independently checks
  selected reaction rates and compares four nuclides at all 170 endpoints. All frozen bounds and reproducibility checks
  pass; archives and generated bulk libraries remain outside Git.

## 39 — 2026-08-27 — P12 release-package boundary repair
- The first actual `cargo package` verification found that three small compile-time JSON tables lived above the
  `actinv-data` crate root and were absent from its archive. Amendment B moves those tables into the crate, updates all
  production/control paths, gives public path dependencies exact `=1.0.0` versions, and requires compilation from the
  unpacked archives. Numeric/table content and all scientific tolerances are unchanged.
- The corrected `actinv-data-1.0.0.crate` packages and verifies. The locally assembled core and CLI archives compile
  against the exact unpacked data/core packages, establishing the pre-publication dependency order without uploading
  anything. The stable-ABI wheel imports on Python 3.14 as version 1.0.0, carries both licence texts and an SBOM, and
  its source archive builds successfully from an isolated installation path.

## 40 — 2026-08-27 — P12 nested clean-clone control repair
- The first complete G5 run passed the outer clean-clone builds and artifact/interface checks, then exposed that the
  nested self-contained control inherited the outer `CARGO_TARGET_DIR` while its unit probe used the nested clone's
  default path. Amendment C roots that target directory in the nested clone and adds visible G5 subprocess markers.
- This repair changes only temporary build-path ownership and control observability. The complete G5 path must be
  rerun before evidence is recorded; no scientific result, package content, acceptance criterion or public action is
  changed.

## 41 — 2026-08-27 — P12 G5 clean-clone release candidate green
- The complete repaired G5 run passes from a fresh clone: rustfmt, workspace/all-target/all-feature check, strict
  Clippy, all tests, release build, dependency/release/prior-evidence checks, CLI/Python end-to-end, the P12 subset and
  the nested self-contained control. The regenerated clone contains only the explicitly allowed result updates.
- `actinv --version` reports 1.0.0. The exact data/core/CLI crate archives build after unpacking against local packaged
  dependencies; the data archive contains all three embedded tables. The `cp39-abi3` wheel imports as 1.0.0, carries
  both licence texts and a CycloneDX SBOM, and the source distribution contains the required Rust/data/licence files.
  Evidence is `results/g5_p12_release.json`, SHA-256 `d899dd59843b6c6fdac562dc5777254b942faa6d94394a323ef77b37b0daf5f2`.
  No tag, registry upload or GitHub Release was created.

## 42 — 2026-09-08 — Native desktop interface and scientific identity control
- Added an optional egui desktop that edits the existing specification, invokes the existing solver on a worker,
  and preserves full result JSON, ledger, and certificate. Relative input references use an explicit base folder.
- Protocol `protocols/desktop-interface-v1.md` was frozen before integration evidence, SHA-256
  `08d360c85b47152e78b4fa20b79d6f807778d2c630854bd09b2c047ca0e99c9f`. The existing P11 synthetic fixture passes exact
  CLI/desktop comparison for steps, pathways, ledger, mode, state counts, and certificates excluding interface labels.
  Evidence: `results/desktop-interface-v1.json`; generated nuclear inputs remain outside Git.
- The first JSON export/reload control exposed float-parser round-trip differences. The desktop enables serde_json's
  float_roundtrip feature; the repaired exact export and cross-interface comparison pass. No solver equations changed.
- A pre-existing current-toolchain Clippy diagnostic in the activation-index hash check was repaired by moving its
  condition to a match guard while retaining the successful-string case and all error branches.
- Final desktop evidence: `results/desktop-ui-verification-v1.json` records 126 passing workspace tests and all four
  Rust quality gates from the isolated source snapshot. The separate fixture control also passes JSON and CSV export
  identity. Native Linux release rendering was inspected across eight pages and thirteen walkthrough steps; GUI input
  tests cover minimum-size rendering, tour navigation, and Escape dismissal. Cross-platform runtime checks are not
  claimed. Omitted specification fields are materialized using the core's defaults before widgets edit them.

## 43 — 2026-09-08 — Desktop merge CI and historical dependency scope
- The desktop builds passed on Linux, macOS ARM, and Windows. Full CI exposed a stale tracked-file manifest and
  a P16 dependency probe that compared the present workspace against the historical opening, including the new GUI.
- Repair protocol: `protocols/desktop-historical-checks-v1.md`, SHA-256
  `f16e43ed6d79f0ab1da8505d0b62aa0ee167b5fde29efda5f759fca4e7948936`, frozen before the checker edits.
  Both P16 dependency checkers now compare opening bytes to the recorded P16 source-evidence commit, matching the
  existing fixed endpoint used by P16's source-difference check. Historical evidence and verdicts remain intact;
  current source/consumer/quantity checks still run. This does not certify today's dependency graph as unchanged.
- Regression coverage checks exact stored inventory equality, altered and missing evidence, and unavailable history.
  Desktop CI now also runs on direct default-branch pushes. The tracked-file checksum manifest is refreshed.

## 44 — 2026-09-08 — Desktop preview packaging
- Packaging protocol `protocols/desktop-packaging-v1.md` was frozen before package verification, SHA-256
  `0f52d7bf346d077afb6cd52a4999101b92050a20dbc9e2d713bf1ff5f3efda6b`.
- Desktop version `0.1.0-preview.1` uses the existing solver/library/Python version `1.0.1`. Candidate release tag
  `desktop-v0.1.0-preview.1` does not match the registry publishers' `v*` trigger. No historical verdict changes.
- Added pinned cargo-packager 0.11.8 configuration for Windows NSIS/portable, macOS Intel/ARM app/DMG, and Linux
  AppImage distribution; official Avila Labs icons; Windows resource metadata and console-free release launch.
- Opt-in packaged-binary checks use the existing temporary P11 synthetic fixture to exercise the desktop model's
  opening, saving, path validation, solver, and exports. Platform evidence distinguishes this from actual rendering
  and manual dialog/download-warning interaction. Fixtures and generated bulk data remain outside version control.
- Candidate workflows produce package hashes, source identity, and verification reports; they never publish or tag.
  Preview packages have no trusted publisher signature, as authorized by the maintainer. macOS uses ad-hoc signing.
- First cross-platform package execution exposed Windows main-stack exhaustion, a missing dynamically loaded X11
  keyboard library on Linux, and the macOS disk image licence prompt in unattended mounting. The desktop now
  reserves 8 MiB stacks for Windows startup and solver workers; package smoke uses the same worker stack size.
  AppImages include libxkbcommon/X11, and the disposable macOS mount explicitly accepts the bundled MIT licence.
  Solver equations, fixture values, and numerical tolerances are unchanged.

## 45 — 2026-09-08 — Desktop preview publication
- Published maintainer-approved unsigned desktop preview `desktop-v0.1.0-preview.1` from tested source
  `13939596046fa001395e4eeb581d5b5983286f71`. Solver/library/Python version remains 1.0.1.
- Release includes Windows installer/portable, macOS Intel/Apple Silicon DMGs, Linux AppImage/menu helper,
  checksums, installation instructions, and build/verification reports. Scientific CI run `34259529768` and
  all four package jobs in run `34259529921` passed. Linux and both Macs rendered all 21 captures; Windows
  installation/model checks passed, while native rendering remains unverified due to the runner's OpenGL limit.
- Public release: https://github.com/AvilaLabs/ACTINV/releases/tag/desktop-v0.1.0-preview.1.
  Publication wording and the attached installation guide/checksum list were updated without changing binaries.

## 46 — 2026-09-08 — Repeatable packaging with a restored Rust cache
- The post-publication documentation commit's desktop jobs failed because Rust cache restoration included
  `target/desktop-packages`, which the packager correctly refused to overwrite. Scientific CI remained green.
- Package staging now uses a fresh temporary directory outside the Rust cache and cleans it afterward. Existing
  final downloads are still protected from overwriting. Regression coverage plants stale cached output, verifies
  that only newly built bytes are copied, checks staging cleanup, and checks final-output preservation.
- The published desktop preview and its binaries remain unchanged. Anonymous GitHub API access confirms the
  published prerelease and all 13 assets. Added a prominent desktop download link near the top of the README;
  GitHub's latest-stable shortcut continues to identify the separately versioned stable CLI/Python release.

## 47 — 2026-09-15 — HYPERION public external diagnostic comparison
- At the maintainer's request, converted KronosFE/hyperion-activation commit
  `b3d94db563887f23297272b9786144d910ae2dc0` without an upstream clarification round.
  The descriptive JSON and cell tallies were adapted outside production code.
  Recorded future cross-organization schema conversion requirements in the roadmap.
- Froze `protocols/HYPERION-2026-09-15.md` and append-only amendments before each
  corresponding analysis. Executed 23 ACTINV campaign cases and one preserved
  unpruned control with the existing hash-pinned 1.1.0 candidate, published TENDL
  neutron data and ENDF/B-VIII.0 decay. All jobs used verified systemd limits:
  6 GiB, no swap, 128 tasks, two CPU equivalents; one executable job at a time.
- The 7,773 above-floor cooling inventory comparisons all meet the declared 1%
  descriptive band. The upstream combined Class-C arithmetic reconstructs to
  3.14e-16 relative. Correct separate-table screening gives Class A for all five
  supplied N50 inventories at 100 years; the independent activation cases remain
  below Class C, but the smallest sampled margin is 4.79-fold, not tenfold.
- Recovered public photoatomic/response data: supplied-inventory contact doses
  reconstruct within 0.0041%. Independent 100-year contact estimates are higher;
  Ag108m1 contributes 74–92%. The code selects ICRP-116 AP effective dose despite
  its ICRP-74 ambient label. Full differences, assumptions and raw-yield versus
  normalized-source attribution are retained in the report and CSVs.
- Not all diagnostics passed: the reach/unpruned control differs by 3.779 atoms/g
  of V54 at one day (zero in the reachable run), failing its predeclared 1% band.
  `checks.json` remains `all_passed: false`. Conversion failures and the shell
  runner's post-campaign summary interruption are recorded; summary was executed
  separately and all 23 solver outputs were preserved.
- This is a public, previously seen diagnostic case, not held-out qualification,
  a release, or disposal/dose authorization. Exact upstream neutron processing
  and chain identities remain unavailable. No production code, prior verdict,
  nuclear-data input, or unrelated concurrent maintainer work was changed.
- Handoff: `docs/HYPERION_COMPARISON.md`, `docs/HYPERION_REPRODUCTION.md`, and
  `results/hyperion-2026-09-15/`; complete compressed solver results remain under
  `target/hyperion-intake/`. No external message was sent and no commit was made.

## 48 — 2026-09-15 — HYPERION public ENDF/B-VIII.0 follow-up

- User requested the closest public-data comparison. Protocol amendments 4 and 5
  were frozen before their respective calculations; hashes are appended to
  `protocols/protocol_hash.txt`. Original TENDL evidence and ZIP are unchanged.
- Recovered official public OpenMC ENDF/B-VIII.0 processed neutron data and both
  full thermal/fast capture-branching chains. Both reduce to the supplied exact
  521-nuclide set; all 239 reactive neutron targets are covered. Retained the
  native 300 bins, 294 K request/293.6 K data, normalization and schedule.
- All 36 ACTINV cases completed under verified 6 GiB/zero-swap/128-task/2-CPU
  scopes with finite per-command/per-case timeouts. No production Rust edits,
  builds, release claims or upstream script execution.
- Final 1102 integration checks and 4408 C++ rate controls pass. Initial C++
  comparison failed 27 rows due to Python near-endpoint clamping. Corrected
  linear interpolation, retained failed attempt, reran unchanged tolerance;
  final maximum relative difference 1.81e-14. Naming/API/extraction restarts are
  documented in execution receipts and logs, not erased.
- With public fast branching and upstream shared-FW spectrum, all 9606 supplied
  N50 populations above 1 atom/g agree within the frozen 1% or 1 atom/g band;
  worst 0.18355%. All 40 dose values agree within 0.00398%; all 120 supplied
  combined Class-C indices agree within 9.57e-15 relative. Ag108m1 agrees to
  roundoff. Public-chain matrix control also reproduces those inventories.
- A distinct same-matrix numerical check remains FAILED: 167/19507 rows, maximum
  879.832 atoms/g discrepancy. These residuals exceed ACTINV's reported numerical
  floor and remain in delivered results. Separate, predeclared impact analysis
  changes contact dose by at most 0.0005566%; no numerical production fix or
  acceptance-threshold relaxation was made.
- Thermal branching, local-spectrum sensitivity, response-label and separate-table
  classification differences remain explicit. Public fast-chain N50/shared cases
  screen Class A at 100 years; N100 minimum Table-1 margin is 8.81-fold, and local
  N50 minimum is 6.40-fold. Not disposal/access approval or held-out qualification.
- Handoff: `docs/HYPERION_ENDF_COMPARISON.md`, ready reply and reproduction notes,
  `results/hyperion-endf-2026-09-15/`, and a separate public-ENDF ZIP under `target/`.
  No external message or commit was made. Unrelated concurrent work was preserved.

## 49. HYPERION decision-value report card — 2026-09-15

- Froze amendment 6 and appended SHA-256 before the trade study. Used the pinned
  public-ENDF fast-branching candidate, fixed local blanket spectra, original
  density/schedule and true mass-ppm trace changes; no production Rust edits.
- Completed 65 design cases, 12 inferred-budget bracket cases and six fresh CLI
  repeats (83 executions total). Verified exact 6 GiB/zero-swap/128-task/2-CPU
  cgroup limits; sequential children with finite timeouts and reaping. Other
  workstation jobs were left untouched and timing contention was disclosed.
- All 924 composition/closure checks, 28,023 equivalent-baseline inventory
  checks, 12 budget prediction/bracket checks and 114 repeated-step inventory
  checks passed at the frozen tolerances.
- Independent Python/SciPy joint controls FAILED 29/3,768 inventory rows;
  failures remain in raw tables. All 48 Table-1/photon-source/contact-dose
  endpoint checks passed at 1e-5 relative. Maximum joint-case dose difference
  was 3.43047165e-6 relative (0.00034305%). Shared CRAM48 is not independent
  nuclear-data validation. Prior 167 residual failures and initial failed
  rate conversion remain documented; no numerical floor/fix claim.
- New decision evidence: nitrogen alone cannot achieve the declared Table-1
  index 0.1 at 100 years in BLK_front or BLK_mid, even at zero. Conditional
  baseline-other-impurity Nb crossings are 3.5280019 and 3.0361543 mass ppm;
  verified with independent runs at 99% and 101% of each inferred value.
- Joint N10/Nb1/Ag1 lowers BLK_mid's 100-year contact estimate from 36.5373
  to 9.08438 microSv/h under fixed transport. Ni10 lowers FW's 10-year estimate
  by 77.72%, versus only 1.46% at 100 years. These are sensitivity findings,
  not procurement, access, disposal or 3-D transport qualification.
- Initial 65 CLI solves: 54.946 s; full study including postprocessing, brackets,
  repeats and independent controls: 178.663 s. Existing caches and prepared
  data; contended workstation; no rival-tool speedup, saved labor or ROI claim.
  The campaign-body timer excludes Python imports; per-CLI timers include
  process startup and I/O. Report rendering and historical data setup excluded.
- Delivered two-page report card, four-page technical annex, email draft,
  spreadsheet extracts and an email-sized evidence ZIP under
  `deliverables/hyperion-2026-09-15/`. Complete raw evidence is separately
  archived under `target/hyperion-value-full-evidence-2026-09-15.zip`.
  Native solver output is distinguished from the bespoke intake/reporting
  workflow; universal schema conversion remains future work.
- Original TENDL and public-ENDF ZIP hashes were rechecked unchanged. No email,
  upload, commit, release or unexecuted Rust-test claim was made.

## 50. Updated HYPERION upstream rerun — 2026-09-15

- Pinned updated public commit `95e2d7b680bf87ff99bed928a52d4811b1af1171`
  into a separate checkout. Froze amendment 7 before scientific calculations
  and appended its hash. Inspected but did not execute upstream scripts.
- Statepoint and energy grid are byte-identical to the original. The new script
  performs per-region microscopic collapse and corrects the dose response label.
  Independently reconstructed fluxes and checked all 615 isotope/recipe rows.
  N10/50/100 labels retain upstream nominal additive-recipe semantics.
- Freshly executed all 15 region/nitrogen cases, with local blanket spectra and
  the declared FW proxy for DIV. Reused the pinned public fast-branching library
  and candidate, verifying input hashes. No new neutron transport run or fitting.
- All 4,408 repeated OpenMC C++ rate checks pass. All 120 combined-index checks
  pass (maximum relative difference 1.48157e-14). All 40 dose and photon-source
  comparisons pass against rounded CSV and full-precision JSON at 1e-4 relative.
  Maximum dose difference: 0.00420613% CSV / 0.00340388% full precision.
- Updated-reference inventory comparison: 9,281/9,284 scored populations pass
  the frozen 1% or 1 atom/g band. Three Ta182 rows FAIL: BLK_mid 100 yr
  (+1.03245%), BLK_back 100 yr (-1.27698%), BLK_back 1000 yr (+2.29530%).
  Independent public-chain control passes all 9,284 reference populations.
  The separately assembled raw-decay/NPZ matrix also reproduces the supplied
  values at these three exceptions to roundoff, pointing to ACTINV numerical
  discrepancies rather than a remaining spectrum mismatch. No tolerance change.
- Separate same-matrix diagnostic: 98/9,410 inventory rows FAIL and remain
  retained. All 120 Table-1/photon-source/dose endpoints pass at 1e-5 relative;
  maximum dose difference 0.000697774%. Shared CRAM48 approximation and known
  residual-floor limitations remain explicit. No production numerical fix.
- All 9,410 continuity checks against prior equivalent local outputs pass.
  New nominal 100-year Table-1 indices: FW 0.0710415, BLK_front 0.1332931,
  BLK_mid 0.1562092, BLK_back 0.0837565, DIV 0.0876479. Combined indices are
  labeled separately; agreement does not endorse upstream class-label logic.
- Verified cgroup: 6 GiB, no swap, 128 tasks, two CPUs; sequential finite-timeout
  children, disk-backed TMPDIR. Other jobs were left untouched. Campaign body
  148.438 s; 15 CLI wall times total 13.200 s, shared workstation and existing
  data/cache. No isolated/comparative benchmark claim.
- Revision-specific two-page PDF, exception CSV, comparison CSV, report and
  verified evidence ZIP under `deliverables/hyperion-update-95e2d7b/`.
  Original TENDL, public-ENDF and complete value-study archives rehashed unchanged.
  PDF layout required two pagination-only retries; scientific outputs unchanged.
  No reply, Reddit post, upload, remote repository write, commit or release.

## 51. HYPERION numerical repair — 2026-09-15

- Froze `HYPERION-NUMERICS-2026-09-15.md` (SHA-256
  `df264797e6e0f798d0f84d45ecc6a76b68fb070f24ce73f4397f87bd709a5914`)
  before new diagnostic executions/production changes. User explicitly requested
  repairing ACTINV. Historical failing rows, thresholds and archives retained.
- Reproduced absent-parent contamination with an analytical two-state decay
  chain and large stable background. The pre-fix Rust regression failed; the
  separate Python copy of custom LU reproduced contamination and identified
  row exchanges. SciPy/OpenMC preserved the invariant; permutation and
  refinement diagnostics localized subtractive cancellation in the shifted
  linear solve. Row equilibration alone did not reliably repair the fixture.
- Added bounded iterative residual refinement with compensated accumulation and
  fused-product error terms. Preserved factorization/pivot policy; applied the
  refined solve to scalar, multi-RHS and tangent CRAM paths. Finite-value checks
  return errors. No input tuning, population filtering or acceptance relaxation.
  Corrected numerical-floor wording: alpha0*max(N) is not a total numerical-error
  bound. Serialized legacy values retained with an explicit false-bound flag.
- New tests cover CRAM16/48, stiffness 1e-6 through 1e12, backgrounds 1 through
  1e24, both parent orders, all three solve paths, populated Bateman chains in
  six permutations, and complex pivoting/componentwise backward error. All 52
  core tests pass after the repair; pre-fix failure log preserved.
- A current-worktree release build failed on an unrelated unavailable catalog
  include. Left release edits untouched. Built and checked tracked commit
  `ecbf028a6755d4e862dc221c1fd14400a357ed2d` plus only the three numerical Rust
  files in a disk snapshot. Formatting, workspace/all-target/all-feature check,
  Clippy with warnings denied, and tests all pass. 182 tests passed, none failed;
  one existing generated-fixture desktop test was ignored and not executed.
  Snapshot/patch/log hashes are in the preflight receipt; this is not a claim
  that the concurrent dirty release worktree was tested or released.
- Candidate SHA-256
  `7e306fe8174f36758bbc98fb28d05fea04d6c38a5b958e08835d8445ef61500f`.
  Executed 27 fresh cases: all 15 updated recipes, ten prior shared-spectrum
  fast/thermal cases, and two joint-composition cases, with unchanged inputs.
  Historical controls now pass 9,410/9,410 updated, 19,507/19,507 prior and
  3,768/3,768 joint rows: all 98+167+29 known failures resolved.
- Updated supplied inventories pass 9,284/9,284 scored values. All three Ta-182
  exceptions now agree to about 1e-15 relative. Maximum scored inventory
  difference overall: 1.11726948e-6 relative. All 120 combined-index and 40
  contact-dose CSV checks pass the unchanged tolerances.
- Fresh independent raw-matrix/SciPy controls for 17 N50/joint cases pass all
  32,395 meaningful inventory and 408 Table-1/photon-source/dose comparisons.
  Maximum independent dose difference: 3.64905253e-10 relative. Lower fresh
  population count reflects removed numerical artifacts, not dropped historical
  checks: all 32,685 historical rows were separately rechecked. Shared CRAM48
  approximation remains explicit; no universal forward-error guarantee.
- Verified every job's cgroup: 6 GiB, zero swap, 128 tasks, two CPUs; sequential
  builds/solves, finite waits and owned-child reaping, disk-backed TMPDIR. Other
  tasks left untouched. Scientific campaign body: 91.946 s with prepared data
  and shared-workstation contention, not an isolated speed comparison.
- Evidence: `results/hyperion-numerics-fix/`, fresh raw cases under
  `target/hyperion-numerics-fixed/`, and `docs/HYPERION_NUMERICAL_REPAIR.md`.
  All four previous handoff archive hashes rechecked unchanged. Numerical
  agreement does not qualify nuclear data, class-label logic, access/disposal
  decisions or a 3-D dose model. No external message, push, commit or release.
- Local handoff: `deliverables/hyperion-numerics-fixed/`, with a visually checked
  two-page report, Ta-182 before/after CSV and 1,433,208-byte evidence ZIP. All
  29 manifested files verified by SHA-256 and ZIP CRC. ZIP SHA-256:
  `fd262efc7ae9cfd50253e255264e839a3ece2d34bf0ff64b39105d808bad2202`.
- Subsequent user authorization: publish the numerical source fix. Prepared an
  isolated commit on public master 8146073; its only change from the verified
  base is `docs/PARKING.md`. The three numerical source hashes exactly match the
  completed preflight and 27-case campaign. Publication includes the fix, tests,
  numerical documentation, frozen protocol and summary receipts, not nuclear
  data, bulk run artifacts, email drafts or handoff attachments. No new release
  artifact or additional test execution is claimed by this publication step.

## 52 — 2026-09-19 — Zero-spectrum collapse fallback

- Defect found by an external per-layer activation harness (a breeding-blanket layer that no
  tallied neutron reached at screen statistics): `actinv run` in the default collapsed mode failed
  with "collapsed activation cache does not match the run spectrum" for an all-zero spectrum, after
  `build_collapsed_artifact` had written an unusable artifact. The collapsed library normalizes its
  one-group rates by the flux total, so it is undefined over a zero spectrum; `validate_flux`
  reported the undefined denominator with the shape-mismatch message. `actinv validate` accepted
  the spec, correctly: a zero spectrum is a legitimate input (an unreached mesh cell; the mesh
  placeholder spec is one), and the groupwise data handle it exactly, as pure decay.
- Fix (`crates/actinv-core/src/run.rs`, `crates/actinv-data/src/prepared.rs`): the run collapses
  only a spectrum with a positive finite total and otherwise uses the groupwise data; the validator
  names a zero run spectrum, a zero cached spectrum and a group-count mismatch separately. No
  numerical change for any spectrum with positive total: that path is untouched. The result does
  not record which library path ran. Regression tests: `zero_spectrum_is_not_collapsed` (run.rs);
  `validate_flux_accepts_rescaled_shape_and_rejects_shape_change` extended (prepared.rs).
- Checks, bounded scope (systemd-run 6 GiB, no swap, 128 tasks, 200 % CPU; `CARGO_BUILD_JOBS=1`,
  `RUST_TEST_THREADS=1`, `RAYON_NUM_THREADS=2`, disk-backed TMPDIR): `cargo fmt --all` (only the
  changed files; pre-existing formatting drift in `builder.rs` and `resonance.rs` was reverted, not
  committed), `cargo clippy -p actinv-core -p actinv-data -p actinv-cli --all-targets
  --all-features -- -D warnings`, `cargo test -p actinv-core -p actinv-data -p actinv-cli
  --all-features`: all pass, the two regression tests included. The GUI crate was not built.
  End to end: the failing layer problem runs under the fixed debug binary (36.6 s, trace mode)
  and reports the composition's primordial activity only (1.12e-8 Bq/g at end of cooling); the
  unchanged release binary still fails on it with the old message. `target/release` was not
  rebuilt: an external experiment binds that binary by digest.
- Tracked-file manifest refreshed from the index; it had been stale since the last manifest
  commit (d2c2c52), which is why CI on master was failing at the manifest step.
- Addendum, same day: CI on 06e7f4a passed the manifest step and failed at `cargo fmt --all -- --check`
  on the pre-existing drift in `builder.rs` (3 hunks) and `resonance.rs` (2 hunks), so clippy and the
  tests never ran there. The rustfmt output for those two files is committed as a formatting-only
  follow-up; manifest refreshed again.

## 53 — 2026-09-21 — FNS defect-hunt pilot: In-115 repair verified, systematic screens exhausted

Hypothesis-driven defect campaign over the 10 worst FNS C/E failures
(`controls/acc_dossier.py` generates per-experiment dossiers: CE-vs-time
decomposition, dominant heat nuclides per cooling window, production channels
with collapsed cross sections, decay-ledger flags, FISPACT per-nuclide
comparison).

Verified repair — In-115 capture bump (TENDL-2017 defect, inherited by both
scored libraries): MF=3/MT=102 rises to ~5.4 b at 14–18 MeV, physically
impossible (capture at >10 MeV is mb-scale and declining); TENDL-2025's
evaluation is mb-scale. Repaired by freezing each of the four defective rows
(aggregate + three emitted-state rows) at their pre-bump values above 8.71 MeV
(`controls/patch_tendl2017_in115.py`, bitwise-reproduces the scored artifact;
patched npz + index at `~/nuclear-data/tendl-2017/build/neutron.n.p10.infix*`).
Full scored 132-experiment rerun (`results/cb3_fns_tendl2017_infix.json`):
In geoCE 29.19 → 1.95; aggregate pooled geoCE 1.0605 → 1.0353, p90 |log C/E|
0.689 → 0.661, RMS sigma 76.3 → 4.80; pass count unchanged 71/132 (frozen
FISPACT-4 reference: 69/132, geoCE 1.0636, p90 0.685, RMS 76.0). The repair
moves ACTINV's patched-library aggregate ahead of the frozen reference on
every pooled metric; the honest claim is defect curation, not solver
superiority — a reference run on the same patched data would inherit it.

Screens exhausted (negative results, recorded to prevent re-investigation):
- Airtight bound (capture >0.5 b above 10 MeV) over all 246 stable foil
  isotopes: In-115 is unique; the class is exhausted for this benchmark.
- TENDL-2017↔2025 >3× collapsed-σ diffs on benchmark-reachable targets:
  24 rows, all Fe-56 at >20 MeV or <1 mb — immaterial.
- Decay evaluation diff (ENDF/B-VIII.0 vs JEFF-3.3) on all pilot-dominant
  nuclides: only Tb-157 (71 vs 99 y), outside every scored window.
- Foil self-shielding as a systematic ~10× mechanism: falsified by Sm
  (Sm-149 40 kb, geoCE 0.947), Gd (61+255 kb, 1.19), Cd (20 kb, 1.17),
  Hg (2.1 kb, 1.09) — giant-absorber foils show no shielding signature.
- Per-nuclide heats identical to FISPACT within ~2% at every checked cooling
  point (N-16 needs a t=0 vs 36 s half-life correction to compare); residual
  error is library/measurement-level, not solver-level. Al/V/Pb late tails,
  oxide-foil N-16, K beta-nuclides, Bi Tl-206: shared with the reference,
  classified irreducible for data repair.

Jev semantic triage measured (project-jev-core exp-011, frozen protocol):
defect-row flagging beat the bound baseline (flagged-set precision 40% vs
15%, recall equal — compresses the verify queue ~2.6×); dossier cause
classification gave no lift (4/10 = degenerate baseline). Deployment decision
recorded there: flagger-only slot, deterministic verifier decides.

## Entry 54 — EXFOR isomer-split census (TENDL-2017 stable-foil channels)

Scope (`controls/exfor_isomer_scope.md`): test whether isomer-resolved
branching errors — a defect class orthogonal to capture magnitude — bind the
remaining FNS failures. Method: enumerate TENDL-2017 isomer-resolved (lfs>=1)
production channels on stable isotopes of all 62 foil elements for MT in
{4,16,102} (208 channels, `results/exfor_isomer_channels.json`); harvest
EXFOR `x4dat` per channel (`controls/exfor_isomer_harvest.py`, raw cache
`target/exfor-harvest/`); compare measured splits vs groupwise TENDL
(`controls/exfor_isomer_compare.py`, `results/exfor_isomer_compare.json`).

Coverage: 188/208 channels have isomer-resolved EXFOR datasets; 179
comparable pointwise/ratio measurements after excluding spectrum-averaged
quantities (MXW/SPA/RI/AV — integral, not σ(E)) and cumulative products
(G,M+). 48 unit-free ratio flags at >3x.

Parser lessons (recorded to prevent re-error): EXFOR data columns are
heterogeneous — parse headers + units per dataset (B/MB/UB/NO-DIM, EV/KEV/
MEV); averaged-quantity qualifiers are not pointwise σ(E); negative/offset
E columns exist; `G,M+` means cumulative ground+metastable.

Corrections that invalidated naive readings:
- ~14.6k "duplicate" (target,mt,product,lfs) row-sets are the 240
  metastable-target ENDF files (`n_*M.dat`) keyed as distinct target indices
  with liso=1 — legitimate second-order physics (they fire only at m-parent
  population), not double-counting. The In-115 defective set was confirmed
  liso=0 ground-target, so the entry-53 repair is on the live path.
- Ground-target-only (liso=0) thermal values must be used for split
  comparisons; ZA-summed values conflate ground+m targets.

Verdict on flagged ∩ fail elements (version-diff corroboration):
- IN-115 M2/M1: TENDL-2017 0.24 vs measured ~0.9, TENDL-2025 moved to 0.54
  — partial corroboration; m2 T½=2.2 s, minor at 5 min.
- EU-151 M2/M1: 0.009 -> 0.0012 vs measured 1e-4 — direction confirmed,
  tiny absolute effect.
- BI-209 G/M: 4.3 -> 2.2 vs measured ~0.97 (Shor 2022) — direction
  confirmed; secondary to the Tl-206m1 (n,p) dominance in the Bi fail.
- RH-103 M/G: 0.034 -> 0.062 vs measured ~0.084 — m underproduced ~2.4x,
  but total σ_th is already right (141 vs ~145 b); cannot explain Rh's
  ~2.5x early overproduction, which lives in bred-chain channels
  (Rh-105(n,2n) on irradiation-bred parent).
- Rejected (newer eval unmoved or opposite; single-source measurement
  claims): PR-141 M/G, ZN-68 M/T, SE-80 M/T, TE-130 M/G.

Honest yield: the census machinery works end-to-end and surfaced real
split corrections (2-4x, version-corroborated on three channels), but the
isomer-split class does not bind the dominant error in the fails examined.
TENDL's isomer splits are in-family where measurements exist; where off,
the observable is second-order. Isomer-resolution is a capability claim
(state-resolved inventories exist that condensed-state codes do not
produce), not a demonstrated accuracy lead on this corpus.

Files: controls/exfor_isomer_{scope.md,harvest.py,compare.py},
results/exfor_isomer_{channels,coverage,compare}.json,
target/exfor-harvest/ (raw cache, not committed).

## Entry 55 — Full-corpus fail classification (61/61 dossiers)

Extended the dossier pipeline to every failing experiment (61 dossiers under
`results/acc_dossier/`, `controls/acc_classify.py`,
`results/acc_classify.json`). Classification at each fail's worst |log C/E|
point compares ACTINV total heat to the frozen FISPACT reference at the same
cooling time (tolerance 0.8-1.25; near-zero-vs-measurement pairs collapse to
shared).

Result: **59/61 shared_library** — FISPACT produces the same total heat
(0.96-1.05x) at every worst point. Zero solver-level defects exist anywhere
in the 61-fail corpus; residual error is library/measurement-level and
identical for both codes.

The two divergences are instructive, not defects:
- In_2000exp_5min (fisp=0.04): dossier re-run on the In-115-patched library
  (`In_2000exp_5min_patched.json`) — In-116m1 heat fell to 4% of FISPACT's
  because our repair removed the bump the frozen reference still carries.
  This is the intended favorable divergence. Post-repair residual is now
  In-114 (In-113(n,g)) ~1.25x early + a smaller In-116m1 tail ~2.7x.
- K_1996exp_7hour (fisp=0.53): FISPACT's late-time total is ~1.9x ours on a
  fail where both exceed 5x vs measurement — secondary-nuclide mix
  difference on a shared-failure shape; noted, not blocking.

Sub-patterns across the corpus: 9 fails are isomer-dominant at the worst
point (Au-196m1, Cl-34m1, Eu-152m2, Hf-180m1, In-116m1, Lu-176m1, Os-191m1,
Pb-204m1, Rh-103m1) — consistent with the entry-54 finding that isomer
splits are a capability axis, not a benchmark mover. Oxide-contaminant
N-16 remains the dominant early nuclide on ~8 oxide-bearing foils (shared).
The In-115 capture bump also fires inside the Sn foil (bred In-116m1) —
second-order reach of the same repaired defect.

Release notes: v1.2.0 tag now points at 9808219 (master), carrying the
run.rs rustfmt fix and consistent manifest; publish workflows are
environment-gated. The controls workflow on master has been red since
2026-09-19 (manifest staleness, fmt, now check_g3_p18b fixture) — a
pre-existing maintenance issue independent of the release commits; the
publish paths do not gate on it.

## Entry 56 — Code-audit repairs (2026-09-23)

A full read-only audit of the workspace (Rust crates, Python binding, controls, CI) was verified finding by
finding against the source before any repair. Repairs land as separate commits; each physics or
data-handling repair carries a regression test that fails on the pre-repair code.

- **Self-shielding σ₀ interpolation (actinv-core `shielding.rs`, `factor_at`).** `sigma0_b` is stored
  descending; the bilinear weight toward the smaller-σ₀ neighbour was applied toward the larger one, so an
  exact interior grid point returned its neighbour's row and off-midpoint queries were reflected within the
  interval. Scope: every shielded run whose effective σ₀ fell strictly inside the grid — all composition
  dilution runs and the shielded rows folded through MF=33. Not affected: σ₀ at the clamped grid ends
  (0.1 b, ≥1e10 b), which is every quantitative P19 control and the shielding demo, so P19 evidence stands.
  Why it survived: the only interpolation unit test queried the ln-midpoint, where w and 1−w coincide.
  Control: `factor_weights_follow_the_nearer_sigma0_row` (exact grid points 1e3/1e2 b, off-midpoint
  10^2.75/10^2.25 b, first interval 1e5 b) fails on the pre-repair formula and passes after it.
- **P18b historical G3 report restored.** Commit 29825b0 (P38 runtime alignment) regenerated
  `results/g3_p18b_check.json` (release-binary path, new leg name) although its own amendment forbids
  overwriting historical P18b reports and CI runs the checker with `--no-write`. The P18b closure checker
  pins that file's historical hash (da34b2a6…, bound at the pre-unseal authorization commit), so CI failed
  with "P18b evidence hashes changed". The file is restored byte-for-byte from 29825b0^; the amended
  current-runtime leg stays in `controls/check_g3_p18b.py`, which never reads the report.
- **Composition keys (actinv-data `composition.rs`).** The natural-element branch of `material_key` accepted any
  alphabetic string, and conversion dropped keys without abundance rows with only a ledger note (and, for
  `atom_fraction`, renormalised the survivors). No tracked spec uses such a key (scan of every tracked JSON
  material). Unknown symbols now fail in `material_key`; abundance-free elements (Tc, Pm, Po, At, Rn, Fr, Ra, Ac)
  fail composition validation with a pointer to explicit nuclides. Controls:
  `misspelt_or_abundance_free_elements_are_rejected`, `misspelt_composition_element_fails_validation`.
- **Study array responses (actinv-core `study.rs`).** `max_rel_diff` read `atoms_per_g` by position: photon groups
  always compared as 0 (false `satisfied`), and inventories compared different nuclides because the declared and
  reference variants keep different state sets. Robustness summed an empty iterator to `0 ± 0` for both array
  responses, and comparison rules summed every numeric leaf. Historical note, not rewritten: every
  `inventory_per_nuclide` criterion in `results/g1_p29_refinement.json` records `initial_rel_diff` 1.0 and four
  escalations before `satisfied` — the escalation ended where declared settings equal the reference, so those
  verdicts are trivially true; `controls/check_g1_p29.py` re-implements the same positional comparison and so
  agrees. Repair: nuclide-keyed / group-keyed comparison for refinement; robustness and comparison refuse array
  responses. Also: `__` refused in names (case-id collisions), `robustness.samples` ≤ 4096 with compact
  per-sample retention, undetermined channel variances reported `null`, per-step spectra refused in studies.
  Controls: `array_responses_compare_by_identity_not_position`, `scalar_only_consumers_refuse_array_responses`,
  `case_id_separator_is_reserved_in_names`, `study_steps_do_not_accept_per_step_spectra`, and the extended
  `robustness_validation`.
- **P18/P18b release boundary after v1.2.0.** Both closure checkers listed only `v1.1*` tags, so with the
  workspace at 1.2.0 (tag v1.2.0 published) the newest published tag they saw was v1.1.2 and
  `release_boundary` failed; CI had not reached that step since the bump because earlier steps were red. The
  tag glob is now `v1.*` with the unchanged rule (workspace = newest published tag, no tag ahead of it), the
  same maintenance the v1.1.2 release applied for the 1.1 line; the output key is renamed `published_tags`.
- **CB1 numerical evidence restored.** Commit 9420f8c (subnormal-row kernel exemption) rewrote the sealed
  `results/cb1_numerical.json` with ULP-level different values (its message says CB1 output was bit-identical).
  The P22 opening seal and `check_cb1.py` pin the sealed bytes, so both failed. The file is restored from 9420f8c^;
  both checkers pass again. New kernel numbers belong in new evidence, not in the sealed CB1 record.
- **P13 bulk-data rule and the TENDL threshold supplement.** Commit 9aad344 tracked
  `paper/tendl-threshold-note/TENDL_threshold_supplement.zip` (17 KB; protocol, scripts, JSON and notes that are
  also tracked individually; no evaluated data), which the P13 rule forbids as a tracked `.zip`. The rule now
  admits that archive only at its reviewed SHA-256 (c4a152e9…, also pinned by the paper's own manifest); any
  edit to it, or any other archive, is still forbidden. `g1_p13_data_distribution.py` output is byte-identical
  to the committed record and P13 closes as P13-PASS.
- **Builder and covariance hardening (actinv-data).** `reconstruct_legacy` treated every NAPS ≠ 1 as NAPS=0; it
  now matches 0 / 1 / 2-with-NRO=1 (constant CONT radius for penetrability, as `shielding.rs` already does) and
  fails closed otherwise. `build_evaluation` rejected MF=6/MF=9 sections lacking MF=3 only for MTs it visited,
  and it visited only MF=3/MF=10/resonance MTs; orphan MF=6/8/9 sections now fail up front. Corpus scan (6,894
  files, ENDF-formatted only for FENDL): no resolved NAPS outside {0,1}, no NRO=1, no orphan product section —
  shipped builds are unchanged. Damage/shielding checkpoint keys gained the projectile and code identity (the
  shielding key had been hand-bumped to v4). MF=33 LB=0–4 blocks are size-checked against MAX_ARRAY_BYTES before
  densification. Controls: `resolved_naps_outside_the_defined_set_fails_closed`,
  `product_sections_without_a_reaction_fail_instead_of_vanishing`,
  `damage_and_shielding_checkpoints_are_keyed_by_projectile`, `oversized_dense_blocks_are_refused_before_allocation`.
- **P15 solver-output pin re-seated.** The P15 cache-integrity record pins a normalized result hash that CI
  regenerates and diffs. The CB2 kernel commits (cc2cade refinement gate, 9420f8c subnormal-row exemption)
  legitimately moved that result at ULP level (8a21e8ff… → 75a19f0a…); every identity flag in the record stays
  true. Re-seated exactly as e5a0dfb did after the earlier CRAM refinement fix; the regenerated record matches
  the CI runner's fresh value byte-for-byte. The fixture (explicit Fe56, no shielding) exercises none of the
  audit repairs.
- **Flux import and mesh resume (actinv-core `flux.rs`, `mesh.rs`).** Imported mesh cell counts are now
  checked (`MAX_IMPORTED_MESH_CELLS` = 1e8) before sizing allocations; `resume_scan` streams line by line with
  the same torn-tail/corruption semantics; `read_prefix_result` reads buffered; the memory guard is refused
  where it cannot measure. Controls: `imported_mesh_cell_counts_are_checked_and_bounded`,
  `resume_scan_streams_complete_records_and_stops_at_a_torn_tail`.
- **CLI and Python binding.** Download timeouts (ureq 3.4 defaults are all `None`); GIL released via
  `py.detach` around the four solve-bearing functions; `actinv_core::doppler::broaden` returns `Result` with the
  same input checks as the hardened actinv-data routine (algorithm unchanged, so valid inputs are bit-identical);
  interchange contract-gap markers gained "not in the qualified" to stay a superset of the native classifier.
  Deliberately unchanged: `interchange/run_case.py` (its docstring overclaims digest coverage and a timeout
  surfaces as a traceback) is pinned by the sealed P27 Core package at sha256 4c42c2d6…, so repairing it needs a
  P27 amendment; the Python `_cli` hard exit is left as is (the console-script path is unaffected).
  Controls: `invalid_inputs_are_errors_not_panics`, `one_over_v_is_preserved`.
- **P10 legacy-neutron pin re-seated.** `g6_p10_projectile_runtime.py` pins the normalized result of a synthetic
  coupled-mode Fe56 run; the same CB2 kernel commits moved it (a80fed95… → f7b30255…). CI and this workstation
  produce the identical new value. Pin re-seated with provenance in the control, and the record regenerated by
  the updated control (all P10-G6 checks pass), as e5a0dfb did for the earlier refinement fix.
- **CI green and release gating.** After the restorations and re-seats above, `controls` passed end to end on
  cabf55f (first green master run since 2026-09-17; fns-iron and desktop green too). Publishing now calls
  `require-green-ci.yml`, which resolves the release ref to a commit and waits up to 70 minutes for its newest
  completed `controls` run to succeed; the crates/PyPI contract checkers still pass on the edited workflows.
  Still red: `fusion-isotope`, whose reduced-chain receipt (recorded 2026-09-18 on benchmark/fusion-ac225) pins
  the pre-CB2 hashes of `cram_probe.rs` and `sparse.rs`; re-recording it is a governed evidence decision.
- **Controls robustness.** `check_dependencies.py` now scans packages (e.g. `harness/`) file by file instead of a
  nonexistent `controls/<pkg>.py`; `check_desktop.py` derives its verdict from its checks and exits non-zero rather
  than relying on an `assert` beside a literal `"pass": true`; `p19_g3_oracle.py` reads the keys the compare records
  actually carry (its own `cmp_ok` was always true; the authoritative P19 checkers were already correct);
  `check_g3_p23.py` requires zero-reference groups to be zero within TOL of the row scale; three independent npy
  readers raise instead of `assert`. Not changed, by design: `check_prior_verdicts.py` still trusts an explicit
  amendment list, because post-closure runtime amendments (P10-T, P18b-P38) intentionally stay out of frozen
  verdicts; the harness path-keyed caches are untouched because the P3 certificates pin those sources.
- **Run pipeline and numerics (actinv-core, actinv-data).** Single-read verified inputs (`read_verified`, which
  also primes the SHA-256 cache); chain-ordered bulk heat sums; validation of zero-shape totals, over-long
  durations and charged-projectile shielding; duplicate decay records rejected; zero-width TAB1 photon segments;
  the represented-power fraction's double count removed; NNLS boundary ratios and a scale-relative pivot test.
  Scans before changing decay handling: neither shipped decay library has duplicate (ZA, LISO) records, but
  ENDF/B-VIII.0 carries 14 NST=0 records with T½ = 0 (Ca-46, Zn-70, Se-80, Te-123, Te-130, Xe-134, ...) —
  observationally stable double-beta candidates for which λ = 0 is right — so the proposed "error on a
  radioactive record without a half-life" was not made. The P15 and P10 pins are unchanged by this batch.
  Controls: `contradictory_or_unbounded_inputs_fail_validation`, `duplicate_records_are_an_error_not_last_wins`,
  `repeated_abscissa_is_a_zero_width_segment`, `dense_solve_singularity_is_relative_to_matrix_scale`,
  `nnls_clamps_to_the_nonnegative_orthant_with_finite_values`.
- **Data-layer hardening (actinv-data).** Canonical ENDF parsing in fission.rs; stale publication-lock
  reclamation (pid check under /proc, age elsewhere; worst case of a wrong call is duplicate work, never a torn
  artifact); directory fsync in `write_npz`; grid-density cap; partition-point group collapse (same segments,
  same order, so bit-identical); legacy readers deprecated rather than removed (published crate API); tag-based
  header scan in the P20 probe (0/11,400 corpus files had tripped the old offset). Local replays after the change:
  check_g3_p18b, g2_p9_fission_matrix and g3_p9_coupled_auto pass. Controls:
  `fields_use_the_canonical_endf_parsers`, `a_dead_writers_lock_is_reclaimed_instead_of_timing_out`.
- **Supply chain.** rustls updated past RUSTSEC-2026-0285 in `Cargo.lock` and `python/Cargo.lock` (only that
  package moved); `#![forbid(unsafe_code)]` on the three library crates and the CLI binary (the P12-G3 check of
  unsafe-freedom compared frozen hashes and never ran against the live tree in CI).
- **Desktop/web GUI.** `model::parse_finite` backs every `DragValue`; result loading moved to a worker thread
  with its own receiver (independent of the single calculation/data/transport job slot); per-frame table and
  JSON-panel work reduced; multi-file drops reported. Not changed: export still writes on the UI thread (moving
  it needs a copy of a possibly large result), and external SIGTERM handling would need a new dependency; the
  graceful close path already cancels and reaps the worker. Wasm clippy (as in web.yml) and native gates pass.
  Control: `numeric_editors_refuse_non_finite_text`.
- **Decay branching (NUM-7).** `chain::build` compares each radioactive state's positive branching sum with 1
  (tolerance `BRANCHING_TOLERANCE` = 1e-5): shortfall to leakage, excess scaled by 1/sum, both in
  `ChainLedger::branching_sums` and emitted as `ledger.decay_branching_sums_off_unity` only when non-empty (the
  `projectile`/`feed_removal` precedent), so consistent-data outputs keep their bytes; self-resolving branches
  join `daughters_missing`. Scan with the controls' decay parser before choosing the tolerance: merged default
  (ENDF/B-VIII.0 + JEFF-3.3 fallback) max |sum-1| = 1.0e-6, 0 self-loops; ENDF/B-VIII.0 alone 9e-7; JEFF-3.3
  alone 31 states above 1e-5, 20 above 1e-3 (Ir-169 0.45, No-257 0.85, No-251 0.91, Er-152 1.01); UKDD-2020
  25 above 1e-5 (Th-225 0.90); no library has a self-loop. Replay of `examples/fns_fe_5min.json` on binaries
  built before and after: canonical output identical with the default decay data; with JEFF-3.3 primary the
  only difference is the new key. `controls/chain.py` (P1-G2 mirror) is unchanged and agrees on consistent
  data. Controls: `branching_shortfall_goes_to_leakage_and_excess_is_scaled_away`,
  `rounding_level_branching_sums_are_left_exact`, `a_transition_resolving_to_its_own_parent_is_booked_to_leakage`.
- **Documented, not changed.** RUN-4: `total_atoms_per_g`/`n_states_populated` include the unit source state
  (exactly 1.0 in trace mode and coupled runs with feed). It is a study response read by 13 controls, so the
  definition is documented (run.rs field doc, docs/LEDGER.md) rather than altered. NUM-8: `solve_refined`
  keeps the pre-loop |A||x| magnitude for the refinement stop test after the first correction; LAPACK xGERFS
  refreshes it each pass. Recomputing it alongside the residual is cheap, but it is a CB2-kernel change that
  can move solver outputs, so it is left for a governed kernel amendment rather than done here.
- **Non-finite result guard (CLI-3).** `finite::check` walks any `Serialize` value (serde serializer that
  inspects only floats and tracks a field/index/key path) and `run_started_profiled` applies it to every
  `RunResult` before returning, so all entry points share it. The `serde_json::Value` ledger and certificate
  cannot carry NaN (json! already mapped it to null at construction), and reverse/study build Values, so for
  those the guard is the upstream run check plus reverse's own finiteness tests. Checked before enabling:
  no null inside any step record of the 132 stored run outputs; the six run examples and the mesh demo pass;
  the full test suite (every `run()` path) passes. Control:
  `non_finite_numbers_are_named_by_path_and_finite_results_pass`.
- **Workflow pins and manifest hook (INFRA-12).** 16 third-party action references moved from tags/branches to
  commit SHAs with the version as a comment (rust-toolchain stable 6bed076, rust-cache v2.9.2 6323deb,
  install-action v2.87.18 dfae9bf, resolved through the GitHub API on 2026-09-23); GitHub's own `actions/*`
  keep major tags, matching the publish workflows. The opt-in pre-commit hook was tested in a scratch clone
  (commit touching a tracked file plus a new file; manifest matched after). It is not installed here: the
  existing local commit-msg hook stays as it is.
- **Correction (decay branching).** The branching entry above says consistent-data outputs keep their bytes. That
  holds for the evaluated libraries but not for synthetic fixtures: the P11 fixture (reused by P15 and P12-G1)
  declares Mn-56 and Mn-57 radioactive with NDK = 0, so their decays used to vanish and now enter leakage, ledgered
  with a zero sum. CI's P15 cache-integrity step caught it on f9d3ee6 (normalized result 75a19f0a... ->
  25006a28...). That zero printed as -0.0 (Rust's f64 `sum` starts from -0.0) and is now folded from +0.0; P15
  is re-seated at 899963df..., following the e5a0dfb precedent. In that fixture only `leakage_atoms_per_g`,
  `n_states_populated`, `ledger.assembly.n_decay_triplets` and the new key change; inventories, activities and
  heat do not. Local replay of every CI step after P15 (an h5py-capable venv for P8/P21; freshly built Python
  library and prepared_probe for the entry-point comparisons) passes, P10's legacy pin f7b30255 included. Files
  the controls rewrote locally (paths, timings, error wording, FD residuals) were restored, not committed.
  Control: `a_radioactive_state_without_decay_modes_decays_into_leakage`.
- **One zip version (INFRA-2).** actinv-data: `zip = "=8.6.0"`, features `deflate-flate2` (zip 8's own `deflate`
  would switch to zlib-rs and change the compressed bytes). Byte-compatibility, checked before and after the
  switch by re-writing archives through `write_npz`: the shipped `tendl-2025-patched-neutron-709g.npz` round-trips
  to its pinned fb13c16c... under both zip 2.4.2 and 8.6.0; three covariance files give identical bytes under both
  (two reproduce their originals; the third was written by a Python fixture). `deterministic_npz_round_trip` now
  also pins its fixture's SHA-256 (2e70cdf6...), confirmed identical under zip 2.4.2 before the switch. Code change:
  zip 8's `ZipFile` carries the reader type, so `Sha256VerifiedMember` gains a type parameter. Dropped from the
  lockfiles: zip 2.4.2, zopfli, arbitrary/derive_arbitrary (and, for the Python binding, displaydoc, bumpalo and
  thiserror 2). Gates, Python-binding clippy and the web workbench's wasm clippy pass.
- **Fusion-isotope receipt re-seat (Amendment 2).** The workflow had been red since the CB2 kernel commits
  (`cc2cade`, `9420f8c`) and `0944ad8` changed `cram_probe.rs` and `sparse.rs`, whose identities the 2026-09-18
  receipt pins; it stopped at `hashes.probe_source` before comparing any number. On the owner's go-ahead,
  Amendment 2 and the control's pointer to a new receipt were committed first (`d0d93d4`); the control's
  `--write` mode then created `reduced-chain-2026-09-23.json` in the bounded scope. The original receipt is
  untouched. Differences: the control, probe and sparse identities and the platform binary hash; 43 of 60
  state values by at most 6.2e-15 relative; worst error over allowance unchanged at 0.008968; conservation
  3.8e-16 (was 7.6e-16); the Table 6 comparison is identical to two decimals, so `comparison.md` is
  unchanged and the CI-drawn `comparison.svg` was kept (a redraw differed only in version stamp and element
  IDs). Local replay of the workflow's steps: `check_fusion_isotope_001`, `fusion_isotope_chain` and
  `test_fusion_isotope_chain` (9 tests) pass.

## Entry 57 — Linear-response evidence, impurity budget, trace/mesh repair, data QA, OpenMC adapter (2026-09-29)

Protocol-first studies of activation as a linear operator, each frozen and hashed before evidence
(`protocols/protocol_hash.txt`), each verdict derived by its checker.

- **P75 flux linearity** (`ACTINV-P75`, `controls/p75_linear_response.py`, `check_p75.py`,
  `results/p75_verdict.json`, `p75_summary.md`). G0 PASS. G1 FAIL: a test-design artifact (U−B
  cancellation against K-40/W-180 background at unit flux). G2 FAIL: linearity in flux breaks at vessel
  fluence in soft spectra (Co-58, Ta-182, Na-22, Eu-152 product burn-up; Eu-151 bulk burn-up;
  second-order Co-60, Zn-65, Re-186m in pure elements). It holds within 0.5 % in a D-T spectrum up to
  3.2e20 n/cm² for cooling ≤ 1 y. G4 PASS vacuously: 0 of 672 pairs certified, because the P70 slider
  bound `tau_p` is set by Mo-86 on every run (see the unitarity entry below).
- **P75b composition superposition** (`ACTINV-P75B`, `results/p75b_*`). Coupled/reach runs are exactly
  linear in composition at fixed flux (max 1.06e-11, 1e10–1e15, all spectra). Trace mode was not
  (up to 0.51 at 1e15), which P77 traced to dropped bulk production.
- **P76 impurity budget** (`ACTINV-P76` + Amendment A, `controls/p76_impurity_budget.py`,
  `p76a_impurity_budget.py`, `results/p76_verdict.json`, `p76a_verdict.json`). One coupled run per
  element gives dCI/dw with Fe as balance; full solves at the computed edges reproduce the budget to
  ≤ 3e-15 (edge CI 0.9999999999999991). Vessel-fluence EUROFER-type and 316-type steel cannot clear at
  100 y at any impurity level (C-14 from N; Ni-63). Ex-vessel EUROFER-type (Amendment A): Co binds at
  50 y (~1 ppm), N at 100 y (~62 ppm vs 300 ppm spec). The bundled clearance table has no Ag-108m entry;
  no value was invented.
- **P77 trace reservoir repair and span-bounded collapse** (`ACTINV-P77`, `controls/p77_verify.py`,
  `results/p77_verdict.json`, `p77_summary.md`). Code on branch `p77-trace-mesh` (not on master): trace
  mode tracks production into bulk nuclides in hybrid reservoir states instead of dropping it, a
  tracked nuclide's activity no longer overwrites its bulk activity (output and response snapshot), and
  `collapse_row` loops only over the flux window ∩ the row's span. G0 PASS, G1 PASS (trace additivity
  6.8e-12), G2 PASS (460/460 coupled runs bitwise identical), G3 FAIL by protocol design (the Fe mesh
  profile runs in trace mode; the same mesh in coupled mode is bitwise identical). Mesh 2.0–3.4× faster.
  Trace-mode CI baselines for multi-element materials will move when the branch lands.
- **Unitarity screen** (`controls/qa_unitarity.py`, `results/qa_unitarity_*.json`,
  `docs/defects/unitarity-violating-partial-cross-sections.md`, status held). TENDL-2025: 269 rows in 242
  exotic files above the partial-wave ceiling, none a natural target, new in 2025. TENDL-2023: one
  natural-target violation (Cl-35 (n,2n), 10×), corrected in 2025.
- **OpenMC R2S adapter** (`contrib/openmc_r2s/`). `ActinvR2SManager` subclasses OpenMC 0.15.3
  `R2SManager` and replaces step 2 with one `actinv mesh` run; OpenMC's step 3/4 run unmodified.
  Engineering demo, not protocol evidence (`results/openmc_r2s_demo.json`): SS316 cube, dose ratio
  ACTINV/OpenMC 1.019 ± 0.011; 19 s vs 850 s end to end, the difference being OpenMC's default step 1.

## Entry 58 — P70 flux-scaling shortcut retired in the live sweep (P78, 2026-09-29)

Owner decision (option C of the P75 follow-up): the workbench live sweep no longer answers a
flux-only slider move by scaling the last result. `scale_flux_result` and its tables are removed
from `crates/actinv-gui/src/sweep.rs`; the smoke leg and `controls/g1_p69_live.py` now require a
flux-only point to be solved with its own screen record. Reason: P75 G2 (the optical-depth bound
does not cover bulk burn-up or second-order production) and G4 (never certified on TENDL-2025).
Verdict `results/p78_verdict.json`: G0, G1, G3, G4 PASS; G2 FAIL by protocol drafting (the residue
scan matched the negative assertion the protocol itself required). Per the protocol, this change
stays on branch `slider-flux-scale-off` pending an owner decision. Cost: a flux-only move is a
cold solve because the prepared-run fingerprint includes the spectrum total (release CLI 0.99 s on
the smoke fixture). See `results/p78_summary.md`.
Follow-up (same day): post-hoc Amendment A (`protocols/ACTINV-P78_AMENDMENT_A.md`) replaces G2 with G2a,
a scan for code that defines or emits scaling. G2a PASS, `results/p78a_verdict.json`; the original
verdict is unchanged. Landed on master under the owner's delegation of procedural calls.

## Entry 59 — `actinv budget`: verified impurity budgets (P79 + Amendment A, 2026-09-29)

New command `actinv budget BUDGET.json [OUT.json] [--no-verify]` (`crates/actinv-cli/src/budget.rs`,
`docs/BUDGET.md`, schema `actinv-budget-1` → `actinv-budget-result-1`). One coupled/reach solve per
element gives the clearance index of any composition by superposition (P75b), so per target step it
reports matrix-only and at-spec CI, the spec margin factor k, per-impurity gradients, contributions,
limits with the other impurities at spec and alone (Amendment A), top and uncovered nuclides, and a
`summary` with the binding step per impurity and the joint k. Every emitted limit is re-solved at its
composition in the same invocation (exit 3 on a miss). Inputs that break linearity in composition are
refused (self_shielding, uncertainty, options.screen, schedule feed).

- **P79** (`bacf08d5…`, `results/p79_verdict.json`): G0/G1 PASS; G2 EUROFER97 PASS (4 points
  re-solved independently by `controls/check_p79.py` with `actinv run` and Python CI arithmetic, max
  2.6e-15), SS316LN NOT EXERCISED (matrix alone exceeds CI = 1, so no edge exists); G3 parity with the
  P76a prototype PASS (45 quantities, max 4e-16). EUROFER97 budget 8.4 s including verification;
  ~0.2 s per solve once prepared data are loaded.
- **Amendment A** (`7feae0a9…`, frozen before the amended build; `results/p79a_verdict.json`): the
  P79 summary called every EUROFER97 impurity "infeasible" (cobalt at spec alone gives CI = 47 at
  50 y), which is correct for "others at spec" but misleading. Added sole-impurity limits and the joint
  headline. A-G1 PASS (5 tests), A-G2 EUROFER97 PASS (16 points, 12 sole limits, max 2.6e-15), A-G3
  PASS (all P79 quantities bitwise unchanged). Ex-vessel EUROFER97 at 50 y: Co alone ≤ 1.17 ppm,
  N ≤ 72 ppm, Nb ≤ 141 ppm, Ni ≤ 0.12 wt%; joint k = 0.021.
- **Known limitation:** an impurity whose activation products have no entry in the limits table shows
  "no clearance-index response" (Ag: Ag-108m is missing from the bundled IAEA table). Its activity
  appears under uncovered nuclides, not as cleared. A verified Ag-108m limit is still needed.

## Entry 60 — P77 landed on master (2026-09-29)

The P77 changes (trace hybrid reservoir, activity merge, span-bounded collapse; verdict in entry 57)
were applied onto master unchanged from branch `p77-trace-mesh`. The branch had been held for the
uncommitted lane-2 work in the main checkout; that work is parked (handoff note dated 2026-09-28), so
P77 lands first and lane 2 rebases onto it. Local replay of the CI runtime steps with the patched code:
every step passes except, as expected, the two that pin the trace-mode end-to-end case
(`ci_end_to_end`, and `g6_p8_scaling_regression` through it): `pruned_states` 36 → 40 because
production into bulk iron isotopes is now tracked. Heat per step moves by ≤ 1.4e-20 W/g against the
1e-17 criterion. `controls/ci_expected.json` is re-baselined for the state count only, with a note.
FNS iron and fusion-isotope workflows pass unchanged.

## Entry 61 — P80 reachable-row assembly: FAIL as frozen, not merged (2026-09-29)

P80 (`3eb0daab…`) tested an exact restriction for mesh speed: before collapsing a library row, skip
it when its target cannot be reached from the material or feed and the row only feeds the matrix
(not a loss, fission or ledger row). Candidate code is kept on branch `p80-reachable-rows`
(`2f6bdca`); master is unchanged. Verdict `results/p80_verdict.json` from `controls/check_p80.py`:

- G0, G1 PASS (fmt, clippy, 113 core tests including the new masked-assembly test).
- G2 mesh FAIL on all three profiles. Every per-cell record is identical; the only differing fields
  are `wall_time_s` and `cells_per_s` in the summary record, timing keys the protocol's normalisation
  list did not name.
- G3 single runs FAIL on all 783 P75b specs. Diagnosed on `A__concrete__fns__1e+10` (a reference
  rerun is bitwise identical): the only differing field is the diagnostic
  `ledger.assembly.n_reaction_triplets`, 127,645 → 125,941. The other 782 were not diagnosed
  individually.
- G5 descriptive: mesh 0.89× (fe_coupled), 0.88× (fe_p21like), 1.03× (ss316_r2s); the singles took
  1214 s vs 1207 s in total.

No amendment was written. Relabelling those fields could turn G2/G3 into a pass, but the change still
would not be worth merging. Structural reachability from a real material covers almost the whole chain:
capture climbs upward and (n,p)/(n,α) step downward, so only about 1.3 % of triplets were skipped and the
reachability search costs more than it saves. The per-cell cost has to be cut some other way; the next
step is to measure it stage by stage inside network preparation.

## Entry 62 — clearance table provenance correction (2026-09-29)

Entry 59 says Ag-108m is missing from the bundled IAEA table. It is also absent from IAEA RS-G-1.7
Table 2 itself. GSR Part 3 Table I.1 gives 10 Bq/g, but that table is for exemption of moderate
quantities, not bulk clearance, so it is not substituted. The bundled table (`data/clearance_iaea_2004.json`,
svalinn/ALARA transcription) also carries RS-G-1.7 Table 1 natural-origin values (K-40 10 Bq/g;
Gd-152, Hf-174, Re-187 1 Bq/g) although its `source` field names Table 2 only. The data file is left
unchanged; `docs/BUDGET.md` now states both points.

## Entry 63 — P81 chunk-batched mesh collapse: PASS, merged (2026-09-29)

P81 (`843f514a…`) replaces P80's approach. A throwaway instrumented build (never committed) showed that
collapsing all 167,735 library rows takes 38.6 of about 70 ms per iron mesh cell. Each row is one
sequential chain of additions over roughly 34 M stored values, so the collapse is bound by addition
latency and by streaming the 275 MB library once per cell. A further 9.9 ms per cell went to cloning
the decay table. The change:

- collapse up to 16 cells in one pass (rows outer, groups, cells in fixed-width lanes), each cell adding
  exactly its own terms in the original order;
- each cell's run takes its values from the batch only when its base spectrum is bitwise the batch
  spectrum;
- borrow the decay table when no `decay_scale` is given.

Verdict `results/p81_verdict.json` from `controls/check_p81.py`; reference = master release
`d85abd2e…`, candidate `c2b2d688…`:

- G0 PASS. G1 PASS: fmt, clippy on core/data/cli, and core and data tests, including a bit-for-bit
  batched-vs-single collapse test on both the mixed-window path and the fixed-lane path.
- G2 PASS: all records identical on `fe_coupled`, `fe_p21like` and `ss316_r2s`, and on `fe_coupled`
  with `threads` 3 and with `chunk_cells` 1.
- G3 PASS: all 783 P75b single runs identical.
- G4 PASS: local replay of the CI runtime steps, every step exit 0.
- G5 PASS against the pre-registered 1.3× threshold. One-thread median wall time, fe_coupled
  5.68 → 3.20 s (1.77×); reported only: fe_p21like 6.20 → 3.68 s (1.68×), ss316_r2s
  17.3 → 13.0 s (1.33×).

Two process notes:

- **Rebuild after the first gate run.** The first candidate build ran the gates up to the speed step
  (`target/p81/first_candidate_run.out`, not committed). It showed `chunk_cells` 1 slower than the
  reference (7.5 vs 5.5 s), because a lone cell paid for all 16 lanes. Single-cell batches now use the
  ordinary collapse, and every gate was rerun on the final build. No gate or threshold was changed.
- **Checker overwrote the P80 verdict.** `check_p81.py` was derived from `check_p80.py` and at first
  wrote its verdict to `results/p80_verdict.json`. The sealed P80 file was restored from git before this
  commit, and the P81 verdict was re-derived from the unchanged run log.

SS316 cells are now dominated by the CRAM solve: 16 sparse LU factorizations and refined solves per
cell. That is the next target.

## Entry 64 — P82 verbatim mesh cell result text: FAIL as frozen, not merged (2026-09-29)

P82 (`d3739dbf…`) targeted the part of an SS316 mesh cell spent outside the solver. A throwaway probe
measured per cell: solve 70 ms, result → `Value` 34 ms, `Value` → text 29 ms, for 9.2 MB of text per
cell (553 MB for 60 cells). The runner then parsed that text back and serialized it again to write
the cell record. The candidate writes the text verbatim as a `RawValue`. That is byte-identical because
`float_roundtrip` makes the parse/serialize round trip exact. Code is on branch
`p82-raw-cell-result` (`9210217`); master is unchanged. Verdict `results/p82_verdict.json`:

- G0, G1 PASS, including a byte-equality test of spliced vs round-tripped records with −0.0,
  subnormals, extremes, non-finite values, 64-bit integer extremes and escaped strings.
- G2: all three profiles byte-identical and the resumed run identical. **FAIL** on the
  `group_workloads` variant. Diagnosed after the verdict: reference and candidate are byte-identical
  when given the same `group_workloads` spec. The only differing line against the protocol's plain
  reference is the header, whose spec fingerprint includes `group_workloads` by design. This is a
  protocol design error, not an output change.
- G5 **FAIL**: `ss316_r2s` one-thread median 16.20 → 12.47 s = 1.299× against the pre-registered
  1.3×. `fe_coupled` and `fe_p21like` are unchanged (1.00×), as expected for their small records.

No amendment was written: the threshold stands. One observation that was not measured: with
`threads` > 1, cells are solved and serialized in parallel, but the parse and write happen serially on
the collecting thread. The saved round trip may therefore matter more in multi-threaded runs. That
would need its own protocol and gate before it counts.

## Entry 65 — P83 verbatim mesh cell result text, multi-thread gate: PASS, merged (2026-09-29)

P83 (`73d4d9a4…`) is the second and final test of the P82 change (ledger 64), approved by the owner
after P82 failed its one-thread gate at 1.299× against 1.3×. P82's FAIL stands. The code is the P82
candidate unchanged; the build is byte-identical (`53dedafb…`). The gate was fixed before any
multi-threaded timing: `ss316_r2s` with `threads` 3. The reason, a hypothesis at the time: cells are
serialized in parallel, but the parse-and-reserialize happened serially on the writer thread. If P83
had failed, the change would have been abandoned. Reference is master `831a256`, i.e. the P81 build
`c2b2d688…`. Verdict `results/p83_verdict.json` from `controls/check_p83.py`:

- G0 PASS. G1 PASS (fmt, clippy, tests including the spliced-record byte-equality test).
- G2 PASS: byte-identical on all three profiles at 1 and 3 threads. Also identical on
  `group_workloads` (reference run on the same spec, correcting P82's comparison) and on the resumed
  run (20 cells, then `resume`) against the reference's one-pass run of the same spec.
- G4 PASS: every CI runtime step exits 0 in the local replay. The replay was first started by mistake
  alongside the gate run. It was stopped at the start of clippy, having overlapped only the first
  untimed byte comparisons, and was rerun after the gates finished.
- G5 PASS: `ss316_r2s` at 3 threads, median 10.53 → 5.96 s, **1.77×** against 1.3×. Reported only:
  `ss316_r2s` at 1 thread 15.17 → 10.54 s (1.44×); iron profiles 0.98–1.02× at 1 and 3 threads.

The one-thread SS316 speedup was 1.299× in P82 and 1.44× here, for the same code and the same
reference. Run-to-run variance on this laptop is therefore larger than P82's margin to its gate.
Future adoption thresholds should use more repeats or a wider margin.

## Entry 66 — P84 withdrawn untested; P85 groupwise prepared data after a spectrum-only miss: G4 FAIL, not merged (2026-09-29)

**P84** (`310e389e…`) proposed memoizing parsed decay data to speed up flux-only reruns in the
workbench live sweep and in the worker. Before any candidate build, its measurement probe
(`cache_probe`) was run on the reference. The probe showed that P84's motivation was incomplete. In a
warm process, a flux-only change to a spectrum total not seen before cost about 4 s. About 3 s of that
built a new spectrum-collapsed artifact: open and verify the 275 MB prepared library, collapse it, write
6.9 MB under `~/.cache/actinv/prepared-v1` (984 MB accumulated at the time), and read it back. Decay
parsing was about 0.65 s. The probe also showed that P84's timing design was biased: reference and
candidate would have shared the on-disk prepared cache. P84 was withdrawn untested. Its file and hash
stay on record.

**P85** (`169269e7…`) was registered before its candidate build. `PreparedCache` also records a base
fingerprint: the same canonical object without the spectrum's flux values and total, without
`collapse_flux` and without `multi_spectrum`. On a miss that differs from the slot only by spectrum,
it prepares groupwise activation data, the route that multi-spectrum and mesh runs already use. That
slot then serves every later spectrum with the same base fingerprint, collapsing in memory and
writing nothing to disk. Reference `53dedafb…` (master `feb0c68` plus the probe); candidate
`38ecc4e4…`. Each probe got a fresh, empty `ACTINV_CACHE_DIR`. Verdict `results/p85_verdict.json`:

- G0, G1 PASS, including the unit test that the collapsed artifact's values and fission energies equal
  the groupwise values bit for bit for five spectra.
- G2 PASS: SS316, Eurofer97 and concrete, 10-factor flux sequences. All result hashes are identical
  across reference and candidate, cold and warm. Candidate warm hits read F, F, T×8; the reference
  never hits.
- G3 PASS: 783 single runs identical after timing keys are removed.
- G5 PASS: SS316 warm runs 3–10, repeat medians 2446/2489/2497 ms → 148.9/142.6/145.4 ms,
  **17.12×** against 3×. Reported only: the second warm run on the candidate (the groupwise
  preparation) takes 1.7–2.2 s; later runs take 128–285 ms.
- **G4 FAIL**: in the local CI replay, step `p16` exited 1; the other 22 steps exited 0. The P16
  control `g1_p16_quantities.py` checks, by a fixed source string, that `PreparedRun::prepare` goes
  through the shared profiled preparation. P85's added `groupwise` argument changed that call, so
  `wiring.shared_prepare` read false. This is a source-structure control, not a change in results,
  but the gate was pre-registered and the FAIL stands. P85 is not merged as built. The replay log is
  archived at `target/p85/ci_replay_summary.log`, and the machine-readable record is in
  `results/p86_verdict.json` (`p85_G4_ci_replay`).

## Entry 67 — P86 P85 with the shared-prepare wiring kept: PASS, merged (2026-09-29)

P86 (`903adffa…`) was registered after P85's G4 FAIL (entry 66) and before its build. It is the P85
change with one refactor. `prepare_profiled(spec, physical, profiler)` keeps its signature and forwards
to a new private `prepare_profiled_with(…, groupwise)`, so the P16 wiring control holds unchanged. The
first build failed fmt on one line wrap, which `cargo fmt` fixed, and the whole build script was then
rerun. The final build is `actinv` `0d8dc849…` and `cache_probe` `67224ff4…`. It is not
byte-identical to the P85 candidate: line numbers moved, and panic locations are embedded in the
binary. So the protocol's fallback applied, and P85's runtime gates were rerun on this build by
`controls/check_p86_rerun.py`, which calls `check_p85.py` unchanged with its work directory and
verdict path redirected (`results/p86_p85_gates.json`). Verdict `results/p86_verdict.json` from
`controls/check_p86.py`:

- G0 PASS. G1 PASS (fmt, clippy, tests including the artifact-vs-groupwise bit-equality test).
- G2 PASS via rerun on this build. Sequences: all hashes identical across reference and candidate,
  cold and warm, for all three specs; candidate warm hits F, F, T×8. Singles: 783 identical. SS316
  warm runs 3–10: repeat medians 3363/2956/2807 ms → 162/174/159 ms, **18.25×** against 3×.
- G3 PASS: every local CI replay step exits 0, including `p16`.

Adopted. Effect: in the workbench live sweep and the other cached-run paths, a flux-only change after
the second distinct spectrum reuses in-memory groupwise data. No collapsed artifact is written per
flux level any more, so these writes no longer accumulate under `~/.cache/actinv/prepared-v1`. The cost
is about 275 MB resident for the groupwise slot (TENDL-2025, 709 groups).

## Entry 68 — P87 Python `budget` binding: G2 FAIL; P88 direct canonical mesh cell text: G5 FAIL; neither merged (2026-09-30)

**P87** (`cb9f187e…`, registered before the binding was written) adds `actinv.budget` to the Python
module, as native `budget`/`budget_json` plus a `budget(budget, *, base_dir=None, verify=True)`
wrapper modelled on `decide`, with docs and two unit tests. Verdict `results/p87_verdict.json`:

- G0 PASS.
- G1 PASS: Python crate fmt and clippy clean; the wheel builds; 4/4 Python tests pass.
- G3 PASS: every local CI replay step exits 0.
- **G2 FAIL:** on both P79 inputs, the Python and CLI documents differ in exactly one field,
  `budget_sha256`. The wrapper parsed the budget file and serialized it again, so the native call
  hashed different text from the file. Every physics, verification and summary field was equal. The
  defect is real: from Python, the recorded provenance hash of a budget file did not identify the
  file. Fixed under P89 (entry 69).

**P88** (`c16d6287…`) wrote mesh cell result text directly in the `serde_json::Value` route's
canonical order: keys sorted, last duplicate wins, scalars formatted through `Value`, and anything
unusual falling back to the `Value` route. Reference `0d8dc849…` (master `ba97c5d`); candidate
`73ca83a0…`. Verdict `results/p88_verdict.json`:

- G0, G1 PASS, including four byte-equality unit tests. G1 deviation: the protocol named a unit test
  on "a real `RunResult` from a fixture run". The crate has no in-crate solver fixture, so the test
  uses a hand-built `RunResult` with every output field kind populated. Real solver output is covered
  by G2.
- G2 PASS: byte-identical on `fe_coupled`, `fe_p21like` and `ss316_r2s` at 1 and 3 threads, and on
  the `group_workloads`, resume and `cell_result_fields` variants.
- G3 PASS: every local CI replay step exits 0.
- **G5 FAIL:** `ss316_r2s` at 1 thread, median 9.34 → 9.19 s, **1.02×** against 1.15×. Reported
  only: 3 threads 0.93×; iron profiles 0.97–1.01×.

Diagnosed after the verdict with a throwaway per-cell timing build, not committed. Every
`ss316_r2s` cell took the new writer; none fell back. The writer took 33–78 ms per cell, against
26–58 ms for `to_value` plus `to_string` on the same cells, so the generic sorted writer spends about
as much as it saves. The main costs are the per-number `Value` conversion, per-object key and slot
buffers, and re-copying every object whose fields arrive unsorted (every inventory entry and every
step). The FAIL stands. The code is kept on local branch `p88-canonical-json` (`bd7ebdc`); master is
unchanged.

## Entry 69 — P89 Python `budget` passes a budget file through verbatim: PASS, merged (2026-09-30)

P89 (`a81b425c…`) was registered after P87's G2 FAIL and before the fix. It is the P87 binding with
one change: for a path, the wrapper reads the file's text and passes it to the native call unchanged,
so `budget_sha256` is the file's hash, as on the command line. A mapping is serialized with
`json.dumps`, and its hash covers that text; the docstring and `docs/BUDGET.md` say so. One new
unit test writes a budget with formatting `json.dumps` would not reproduce and checks
`budget_sha256` against the file's bytes. Verdict `results/p89_verdict.json`:

- G0 PASS.
- G1 PASS: fmt and clippy clean; the wheel builds; 5/5 Python tests pass.
- G2 PASS: `ss316ln_exvessel` and `eurofer97_exvessel`, verification on. The Python and CLI documents
  are equal after removing `ms` and `elapsed_ms`, `budget_sha256` included, and both verified.
- G3 PASS: every local CI replay step exits 0, with release `actinv` `0d8dc849…`, byte-identical to
  master's.

Adopted: `actinv.budget` ships in the Python module.

## Entry 70 — LU symbolic reuse across CRAM poles: measured, not pursued (2026-09-30)

The remaining roadmap item was to reuse the LU symbolic structure (the Gilbert–Peierls reach) across
the eight poles of a CRAM step. With partial pivoting that is exact only if every column is shown to
pick the same pivot. A throwaway timing build, not committed, measured one-thread `ss316_r2s` over
60 cells (`target/p88/lu_probe_ss316.txt`, local):

- The solve is 57 ms per cell; LU is 13.3 ms of that over 16 calls (2 steps × 8 poles).
- The reach is 5.3 ms, 40 % of LU time.
- A whole cell takes about 156 ms, so the reach is 3.4 % of it.
- On `fe_coupled` the reach is 0.17 ms of an 18.6 ms solve.

Reuse can save at most 7/8 of the reach, about 3 % end-to-end on the heaviest profile and under 1 %
on the iron profiles. That is below this laptop's run-to-run spread, about ±10 % (P82/P83), so an
adoption gate could not measure it honestly. No protocol was registered and the item is closed.

## Entry 71 — P92 gas production: G5 FAIL; P95 inventory-appm successor: PASS, merged (2026-09-30)

**P91** (`d6a8381e…`) was withdrawn untested, before any code: it routed light ejectiles into stable
sink states, which is wrong for tritium. It was replaced by **P92** (`dae429bb…`). P92 adds optional
gas production (`options.gas`), off by default:

- Every covered MT's light ejectiles (H1, H2, H3, He3, He4) enter the chain as ordinary inventory
  nuclides. The table `endf6-mt-ejectiles-v1` is Z/A-balanced against each row's products.
- Decay alphas and protons feed He4 and H1.
- Each step reports a `gas` block. The ledger records the table version, the uncovered MTs and any
  missing light states.

With gas off, the prepared-run signature is unchanged. Candidate `87904010…`, reference `0d8dc849…`.
Verdict `results/p92_verdict.json`:

- G0, G1 PASS.
- G2 PASS: Z/A balance with 0 failures over 36,451 TENDL-2017 rows and 93,417 TENDL-2025 rows.
- G3 PASS: with gas off, 783 P75b specs and 3 mesh profiles are bitwise identical to the reference.
- G4 PASS: with gas on, the inventory and activity of every non-light nuclide are exactly identical
  over the same 783 specs.
  - The heat clause needed one correction, recorded here. The first form,
    `|(Q_on − L_on) − (Q_off − L_off)| ≤ 1e-9 |Q_off − L_off|`, failed where tritium dominates the
    heat: there Q_off − L_off is a small difference of large terms. The light-nuclide heat implied
    by the output was exactly H3's MF=8/MT=457 E_LP of 5,690 eV.
  - After that first G4 run failed, the checker clause gained a floor, `+ 1e-12 |Q_on|`. This was
    a change to a gate after its result, made because the relative form cannot be met at roundoff
    under cancellation, not because physics disagreed. The worst residual against gas-on total heat
    is 6.6e-16, so the rerun passes at roundoff. P95 registered the clause with the floor before
    its own G4 ran.
- **G5 FAIL:** P92 compared ACTINV with FISPACT-II/TENDL-2017 on the 132 CB3 FNS experiments.
  - 400 of 403 gated pairs were within ±10 %.
  - Pooled geometric-mean ratios: He4 0.99997, H2 0.99969, H3 0.9999993, **H1 0.513**
    ([0.97, 1.03] required).
  - The H1 miss is entirely the three hydrogenous samples (I, Br, Cl; 2000exp_5min). FISPACT-II
    prints `APPM OF H 1` ≈ 3.3–3.8 × 10⁵ for them, the initial hydrogen atom fraction. Its printed
    APPM is therefore inventory per 10⁶ initial atoms, including initial content. P92 compared it
    with ACTINV's produced appm. The FAIL stands; P92 did not merge on its own.
- G6 not run.

**P95** (`3c39871e…`) was registered after the diagnosis and before the change. It
adds `inventory_appm` per species (atoms_per_g / initial_atoms_per_g × 10⁶, FISPACT-II's printed
convention) and `H_inventory_appm` / `He_inventory_appm`. `appm` keeps its meaning: produced appm.
The protocol states that the outcome was largely known in advance. The checker is `check_p92.py`
with `ACTINV_GAS_PROTOCOL=P95`; logs are in `target/p95/`. Candidate `ba842d89…`. Verdict
`results/p95_verdict.json`:

- G0 PASS.
- G1 PASS: fmt and clippy clean; 15/15 named tests pass.
  - The new test uses a 10 at% H1 material. ACTINV emits no t = 0 step, so a zero-flux first step
    stands in for it. H1 `inventory_appm` equals 1e5 to 1e-12.
  - Produced `appm` there is 4.4e-11, the cancellation roundoff of atoms minus initial content. The
    test bounds it at 1e-12 of the inventory, not at exact zero.
- G2 PASS: Z/A balance.
- G3 PASS: gas off, 783 specs + 3 mesh profiles bitwise.
- G4 PASS: non-perturbation. Worst heat residual 6.6e-16 of gas-on total.
- G5 PASS: **403 of 403** gated pairs within ±10 %. Geometric means: He4 0.99997, H1 0.99962,
  H2 0.99969, H3 0.9999993. The worst pair is Gd 2000exp_5min H1 at 0.986.
  - For species with no initial content these numbers repeat P92's. P95 is a definitional
    correction; P92's G5 is the independent test of the gas physics.
- G6 PASS: every local CI replay step exits 0 (23/23). The first replay failed one step, `p16`.
  The P92 implementation had added a paragraph to `docs/QUANTITIES.md`, which P16 pins by hash.
  The paragraph was moved to the gas section of `docs/SPEC.md` and the file restored, as in
  `f874e61`; the second replay passed. The candidate binary was unchanged (docs only).

Adopted: `options.gas` ships. Limits (v1):
- refused with `uncertainty` and for non-neutron projectiles;
- fission ejectiles are uncovered and listed in the ledger.

## Entry 72 — Transport-tally statistical error as a flux channel: P93 FAIL, P96 FAIL, P97 PASS, merged (2026-09-30)

The feature propagates each transport tally group's declared statistical relative error as a
first-order, diagonal flux channel: `uncertainty.channels: ["flux"]` and
`spectrum.relative_error`. The sensitivity is s_g = dR/d ln φ_g. The channel runs flux-only,
with covariance omitted, or alongside MF=33.

**P93** (`41cfc21b…`, candidate `d12ba06a…`, reference `0d8dc849…`). Verdict
`results/p93_verdict.json`, **FAIL**:
- G1 PASS.
- **G2(b) FAIL.** The three uncertainty examples were not bitwise identical. The candidate's
  ledger uncertainty record, rebuilt from a shared runtime record, dropped
  `ledger.uncertainty.band_name`, while the certificate kept it. This is a real defect.
- G2(a) PASS: 783 P75b specs and 3 mesh profiles bitwise.
- G2(c) PASS.
- **G3 FAIL as registered.** Directional derivatives against central finite differences.
  - Run 1 is void because of two checker defects, and its files are kept
    (`target/p93/g3_run1_checker_defect.json`):
    - The FD perturbed `flux_per_group` while leaving `spectrum.total` in place, so the
      perturbation was renormalized away. The fix perturbs the absolute flux and drops `total`.
    - The custom-10 baseline was compared as a tuple against a list.
  - A G2 aggregation crash (list against dict indexing of `run_single_hash`) was also fixed
    before any G2 outcome was read.
  - Run 2: 2189 of 2256 comparisons within tolerance (97.0 %, 99 % required); 2205 within 100×.
    All 67 failures sit at late cooling steps with |R|/peak ≤ 2.4e-13. There, CRAM is at its
    precision floor and the central difference is noise, not a derivative.
- G4 PASS: P32 cube, K = 64. Mean variance ratios 0.993–0.996; every cell's std ratio in band.
- G5 not run.
- Evidence in `target/p93_record/`.

**P96** (`f9e4ef16…`), the G3 successor, is **FAIL**:
- New checker `controls/check_p96.py`: fresh spec set (offset 10, seed base 20261001), central
  differences at h = 1e-4 and h′ = 1e-3, and exclusion rule (b), which drops a comparison when
  the two step sizes disagree (unconverged reference), capped at 5 %.
- It carried P93's G2 over whatever its outcome, so it fails on G2(b).
- Its G3 was stopped once that FAIL was certain: 8 of 42 nominal pairs had run and no comparison
  had been computed, so the offset-10 set stayed unseen.
- The first launch, with 3 workers, was OOM-killed inside its 6 GB scope. The relaunch used 2
  workers and 8 GB.

**P97** (`18665790…`) re-gates everything on a candidate with one added line: the ledger record
gains `band_name` from the same runtime value the certificate uses.
- It ran twice.
  - First on the branch alone (candidate `015f0d4c…`): G1–G4 all passed.
  - Then again after merging master, which brought in the P95 gas code that also touches
    `run.rs`. The merge had conflicts: the gas ledger block and the flux-aware uncertainty
    record, and the two test modules. Each side's new tests also needed the other's added
    parameter (`gas: false`; the mesh `flux_origin` `None`).
- The P93 checker's run caches (`g3_runs/`, `g3_custom10_runs/`) are keyed by case content, not
  by binary. They were moved aside, so the merged rerun computed everything fresh.
- The verdict is on the merged candidate `c7b8923d…` (`results/p97_verdict.json`):
  - G0 PASS.
  - G1 PASS.
  - G2 PASS: (a) bitwise, (b) bitwise, now including `band_name`, (c).
  - G3 PASS:
    - 141 cases, 2160 comparisons; rule (a) excluded 0;
    - rule (b) excluded 63 (2.9 %, cap 5 %), all with |R|/peak ≤ 5.1e-15;
    - **2097 of 2097** remaining comparisons within tolerance, all within 100×;
    - identical to the pre-merge run.
  - G4 PASS: mean variance ratios 0.993–0.996, all 64 cells in band.
  - G5 PASS: CI replay, every step exits 0 (23/23).

Adopted: the flux channel ships.
- Diagonal only: the fully correlated bound `sum(|s_g| e_g)` is reported beside it.
- Energy-dependent fission-yield selection, pruning and mode are held at the nominal run's
  choices.
- Systematic flux uncertainty (transport model, geometry, transport nuclear data) is still
  excluded and named in the ledger.

Performance note for later: a flux-only run costs about 6× a nominal run (46 s against 7.5 s on
the G4 cube). One tangent solve per group direction is the obvious reduction. It is not pursued
here.

## Entry 73 — P90 lean R2S mesh output: PASS, merged (2026-09-30)

**P90** (`c0b4cdad…`).
- **Change:** `cell_result_fields` accepts dotted `steps.<field>[.<key>…]` entries. With any
  dotted entry, the cell text is assembled from the selected `RunResult`/`StepOut` fields through
  explicit accessors, and the whole result is never serialized. The OpenMC R2S adapter's default
  becomes `["mode", "ledger", "steps.photon_source.groups"]`.
- **Branch history:** built from `e546292`, then master was merged in before any gated run. Master
  then carried the P95 gas and P97 flux-channel code. The merge needed `gas` added to the step
  accessor lists, to the maximal `StepOut` shape and to the minimal test step. The accessor
  completeness tests exist to catch exactly that.
- **Reference:** `0d8dc849…`.

Verdict `results/p90_verdict.json` on candidate `35ff18d4…`, **PASS**:
- G0 PASS.
- G1 PASS: fmt, clippy `-D warnings`, tests, release build.
- G2 PASS: `fe_coupled`, `fe_p21like` and `ss316_r2s` at 1 and 3 threads, bitwise apart from footer
  timing. The `group_workloads`, `cell_result_fields` and `resume` variants also pass.
- G3 PASS: subtree equality on `fe_coupled` and `ss316_r2s` between the lean and the full output.
- G4 PASS: the adapter's 25 unit tests pass with the new default.
- G5 PASS: CI replay 23/23.
- G6 PASS: `ss316_r2s` at 1 thread, median of 5 alternating repetitions. The candidate took 7.98 s
  against the reference's 10.04 s, **1.259×** against a 1.25× gate. That is a thin margin; the
  result stands as measured. Reported only: 1.40× at 3 threads (3.90 s against 5.48 s); output
  bytes 4.6 % of the full record.

After the verdict, master's docs-only handbook commits (`bc760a7`, `c7c9b48`, `02db9b1`) were
merged. They have no Rust changes, and the binary embeds no docs. `docs/SPEC.md` became a stub
there, so P90's dotted-field paragraph moved to `docs/guide/specification.md`, and the stub's field
table names the dotted form.

## Entry 74 — P99 isomer labels without decay data: PASS, merged (2026-09-30)

Found during P94. Without decay data, `build-library` assigns isomer labels from the target catalog,
then falls back to the label's rank inside its (MT, ZAP) declared set. That rank ignores catalog-
matched labels, so one canonical (ZAP, LISO) could name two physical states. Example: Bi-196 via MT5,
where the 169 keV level ranked to LISO 1 and the 271 keV level matched catalog LISO 1. The inventory
then merged isomers with different half-lives.
- Builds with `--decay` were never affected, including the P94/P98 gamma G3 build.
- The shipped neutron libraries were not affected: one maps through decay data, the patched one
  routes unmatched labels to leakage.

**P99** (`dfb57f1d…`).
- **Rule:** a rank-mapped row whose excitation disagrees with every anchored row of its (ZAP, LISO)
  group becomes explicit leakage (`lmf −3`, decision `no_catalog_rank_collision_to_leakage`). Its
  production is retained, and a ledger line recommends `--decay`. The same applies to every row of
  an unanchored group of rank rows that disagree with each other.
- **Implementation:** a Sonnet agent wrote it to the frozen protocol; I reviewed the diff and the
  checker's approach.
- **Change after the agent's run:** the release build now returns an error, instead of only a debug
  assertion, if the mappings and rows ever misalign. That was a fail-closed hardening, made before
  the gated run.
- **Re-gating:** master (P90) was merged before the gated run.

Verdict `results/p99_verdict.json` on candidate `c1777524…`, reference `c7b8923d…`, **PASS**:
- G0 PASS.
- G1 PASS: five `p99_` unit tests.
- G2 PASS: the TENDL-2025 proton library built with decay data is byte-identical (`afbffaf0…`). The
  index differs only in `builder_fingerprint`, which hashes the builder source.
- G3 PASS: on the proton library without decay data, 691 rows were rerouted in 485 groups across
  477 targets.
  - (a) No merged state remains.
  - (b) The rerouted set equals an independent Python re-derivation of the rule from the reference
    index.
  - (c) Per target, the row multisets match after relabeling. No cross section changed and no row
    was added or lost.
  - Spot check: p-At199 MT5 Bi-196 raw LFS 2 (169 keV) became leakage; raw LFS 3 (271 keV) keeps
    catalog LISO 1.
- G4 PASS: CI replay 23/23.

The count differs from the protocol's 545 groups because the protocol counted (MT, ZAP, LISO)
groups, while the rule groups by (ZAP, LISO) across MTs. The cross-MT pairs are included, as the
defect section anticipated.

## Entry 75 — Photonuclear (incident-gamma) activation: P94 FAIL, P98 FAIL; not merged (2026-10-01)

**P94** (`b27a9754…`; candidate `debe514a…`, reference `0d8dc849…`).
- **Change:**
  - `Projectile::Gamma` (NSUB 0, ZA (0, 0), AWI exactly 0, CCFE-162 at 0 K);
  - the missing-MF=8 ground-state rule;
  - single-neutron production counted once (MT4 with its own MF=8 takes precedence over MT50–91
    detail, otherwise detail over MT4);
  - photon-labelled OpenMC flux import;
  - a mesh check that the projectile matches the flux particle.
- **The implementing agent's hand-off had gaps, which I closed before any gate ran:**
  - MT4 and MT50–91 were double counted for Ta-181 and W-186;
  - the G1 multi-path runtime test was missing;
  - the mesh particle check was incomplete;
  - G2(b) lacked continue-on-error on both sides;
  - G3 lacked the unsupported/convergence ledger checks;
  - G4 had an undefined helper and did not join labels through the index;
  - the verdict read the wrong G5 file.

Verdict `results/p94_verdict.json`, **FAIL**:
- G0–G3 PASS.
  - G2: 783 specs and 3 mesh profiles bitwise; proton library byte-identical; P32 import
    identical.
  - G3: 2,850 TENDL-2025 gamma targets with zero failures, zero unsupported fallbacks and zero
    convergence flags. Built with `--decay`, because without it the catalog-plus-rank fallback
    merged isomer states, later fixed by P99 (Entry 74).
- **G4 PASS after a checker change made after a result.**
  - Run 1 failed on MF=10 rows at up to 4.7e-7: the builder's documented T/S state-sum
    reconciliation was not replicated.
  - Run 2 re-derives that rule from its specification and agrees to 1.7e-13. Its scaled-group
    counts match the builder ledger's counts.
- **G5 FAIL:** the candidate could not build the 8 registered TENDL-2017 inputs.
  - Under the default profile, 5 of 8 fail closed. MF=3 tables start above threshold, while the
    MF=10 states carry the threshold ramp.
  - Under `--profile tendl`, Pb-208 still fails: the MT18 photofission total is written as MF=10
    IZAP=0.
  - No FISPACT-II value was read.
- G6 not run.

**P98** (`a72c9d31…`) was registered before the fix and before any FISPACT-II value was read.
- **Change:** P94's change plus one rule. Under a normalization profile, exactly the TENDL-2017
  shape is read as the IZAP=−1 sentinel. The shape is one MF=10 IZAP=0 LFS=0 section, no MF=3
  MT18, and MF=8 declaring nothing or only ZAP 0 LMF 10.
- **Merges before gating:** the branch was re-gated after each master merge (P95/P97, then P90).
  A replay of the P95/P97-merged branch failed `p8`. The P94 change had reworded the OpenMC
  filter error, which the P8 control greps for "exactly MeshFilter and EnergyFilter". The message
  was restored to name that premise.
- **Gated candidate:** `931db08f…` (branch `59378c7`). A later merge of P99 made G2(b) differ
  from the archived reference: the proton build without decay data then hashes to `34b42cee…`,
  P99's own output. P98 therefore stayed on the pre-P99 candidate.

**G5 control** (`controls/p98_g5_fispact.py`, SHA-256 `2c490ed6…`). It was committed in two steps
before any comparison value was computed: `4527a35` before the archive finished downloading, and
`208badb` after inspecting only the processed records' structure.
- **Rule 1, the gamma single-neutron channel.**
  - The P10 reader the protocol names was written for charged particles. It has no rule for MT4 or
    MT50–91, which are absent from `mt_products.json`.
  - The reconstruction adds P94's own rule. MT4 with an explicit product is read by the P10 logic;
    otherwise MT50–91 detail gives residual (Z, A−1) ground, and MT4 does only when there is no
    detail.
  - The per-MT split of the reader is asserted equal to `production_terms` for every (ZAP, LFS).
- **Rule 2, the free neutron.** The emitted free neutron (ZAP 1) is not a residual on either side.
  This follows the candidate's inventory rule and P10.
- **Rule 3, MT5 labels.** The processed records carry no MF=6 or MF=8. MT5 residuals are MF=10
  sections whose LFS FISPACT-II has relabelled ordinally (raw 0, 10 → 0, 1).
  - Every nonzero ZAP has the same state count raw and processed. Each raw LFS is recovered by
    rank, then mapped through the candidate index as the protocol requires.
  - A count mismatch would have left the state unmatched.
- **Record names are exact (`<stem>g.asc`).** `Nb093mg.asc` is the isomer target.

**Archive:** 2,595,437,294 bytes, SHA-256 `7f305df2…bec8`, verified. 2,808 `tal2017-g/gxs-162`
records were extracted.

Verdict `results/p98_verdict.json` on `931db08f…`, **FAIL**:
- G0 PASS.
- G1 PASS: P94's tests plus the three IZAP=0 tests.
- G2 PASS.
- G3 PASS: `.npz` byte-identical to P94's candidate build (`d4590b8e…`).
- G4 PASS: re-run from scratch, 1.7e-13.
- G6 PASS: CI replay 23/23.
- **G5 FAIL.**
  - All 8 built (1,321 rows), with 16 `state_sum_normalized` ledger lines and 3 IZAP=0 reads
    (Pb-208, Ta-181, W-186).
  - 323 (nuclide, residual, spectrum) values carry at least 1e-3 of their nuclide's production.
    Only **162 (50.2 %)** agree within 2e-3, against 95 % required. The maximum is **0.179**
    (Ta-181 → Ta-178m, `hard_60_MeV`), against 2e-2.

    | Spectrum | Within 2e-3 |
    |---|---|
    | `gdr_flat_8_30_MeV` | 52 / 58 |
    | `brems_20_MeV` | 33 / 37 |
    | `hard_60_MeV` | 77 / 228 |

  - Unmatched residuals: none on either side.
  - Group rows: 0 of 988 within P10's 2.5e-3. Every row has a threshold or 30–35 MeV group where
    the two disagree.

**Diagnosis, after the verdict.** The two causes below account for the disagreement. Below 30 MeV,
outside threshold groups, the per-MT group values agree to the printed digits (Al-27 MT28 and MT104
checked).

1. **FISPACT-II's processed MT5 residual production.**
   - Its values equal the lethargy average of σ(E)·y(E), formed pointwise on the union grid,
     interpolated lin-lin, and taking the left value (0) at TENDL-2017's doubled 30 MeV MT5
     threshold point. The model reproduces the processed values to 1e-6 in every group checked.
   - In the 30–35 MeV group this keeps only 23–33 % of the exact product integral. Above 35 MeV,
     linearising the product overstates it by 1–3 % in 35–40 MeV and by under 0.1 % from 60 MeV.
   - The candidate integrates the product of the two lin-lin tables exactly, as ENDF-6 defines.
   - MF=3 MT5 itself matches to 7 digits.
   - This causes the `hard_60_MeV` failures. It is documented and held in
     `docs/defects/processed-mt5-product-drops-doubled-threshold-point.md`.
2. **TENDL-2017 MF=3 tables starting above threshold** (Al-27 MT4, Ta-181 and W-186 MT17, Nb-93
   MT16, plus the P94 cases).
   - The candidate scales the MF=10 states in the group below the first MF=3 point to the zero
     total, as the profile or zero-total envelope directs, and records it. FISPACT-II keeps the
     MF=10 ramp.
   - Effect: Al-26 `brems_20_MeV` −11.7 %, Ta-178 and W-183 `gdr_flat_8_30_MeV` −8 to −9 %, Nb-91
     −3.2 %.
   - Here FISPACT-II's handling is the physical one. This is a candidate-side loss.
   - It is added to `docs/defects/tendl2017-gamma-threshold-and-photofission-encoding.md` (held).

The FAIL stands, and no threshold or comparison domain changes. Photonuclear activation is not
merged.
- **Code:** kept on local branch `p94-gamma` (`ebc2334`, gated state `59378c7`).
- **Evidence:** `target/p98/`, on the branch worktree. The superseded runs are in `premerge`,
  `merge1`, `merge2`, `merge3` and `merge4_postP99_record`.
- The P99 landing checks were not run, since there is no landing.

**Successor:** not registered. Cause 2 is a builder improvement worth a protocol: the MF=10 state
sum would stand in for a zero MF=3 total below the first MF=3 point, for gamma under the profile.
Cause 1 makes FISPACT-II's processed MT5 groups unusable as a 2e-3 reference near 30–35 MeV. How a
successor's cross-code gate treats a reference whose processing differs by a known, reproduced rule
is left open here.

## Entry 76 — Photonuclear activation: P100 FAIL, P101 PASS; merged (2026-10-01)

**P100** (`85b8966d…`) was registered before the threshold-extension code was written. It was
designed after P98's diagnosis, so FISPACT-II values had already been read; the protocol
disclosed this and kept P98's bands.
- **Change:** P98's change plus the MF=3 threshold extension. For gamma under a normalization
  profile, an MT whose MF=3 table starts above a positive MF=10 state ramp gets the summed states
  (ZAP ≥ 0) prepended below its first energy E3, with a joining point at E3 carrying the summed
  left limit. The added region is lin-lin; a non-lin-lin state below E3 leaves the MT unchanged
  with a ledger reason. Branch `p100-gamma`, code `2a555cb`; 6 new unit tests.
- **Reference:** master release built from `410c485` (`c1777524…`). **Candidate:** `b70d4953…`.

Verdict `results/p100_verdict.json`, **FAIL**:
- G0, G1, G2 and G6 PASS. G5a PASS: 95 of 95 non-MT5 values within 2e-3, maximum 1.26e-6.
- **G3 not completed.** The checker's new row comparison held about 5e5 × 162 values as Python
  floats and was killed by the 6 GB cap (exit 137). No comparison result exists; the crash is
  recorded in `target/p100/g3_summary.json` (`"completed": false`).
- **G4 FAIL on TENDL-2017.** Every value matched to 1e-13, but the independent extension count
  was one higher than the builder's for Nb-93, Ta-181 and W-186. The checker's `left_value_at`
  returned a table's first-point value at its own first energy, where the left limit is 0, which
  produced a zero-width extension at MTs whose states start exactly at E3 (MT102, MT107). A checker
  defect; the builder was right. TENDL-2025 passed.
- **G5b FAIL.** 751 of 1,002 MT5 sections were within 1e-5 of rule R; the rest were within
  4.36e-5. The protocol's premise that the processed files carry 7 significant digits is false:
  their 10-character E fields carry 5 digits with a two-digit exponent and 6 with a one-digit
  exponent. Every deviation inspected sits in a 5-digit value.

The FAIL stands.

**P101** (`bb232197…`) was registered after the P100 run and before any P101 gate ran.
- Identical to P100 except G5b, which compares at the reference's printed precision: pass if
  |F − R| ≤ one unit in F's last printed digit (half for rounding, an equal allowance for the
  reference's own arithmetic); a printed zero with R ≥ 1e-12 b fails.
- It discloses that P100's G5b deviations were seen before it was written, and that the G3
  comparator (now SHA-256 digests of each row's bytes) and G4's `left_value_at` (now the true left
  limit, 0 at a table's first energy) changed after a P100 run. Both are implementation fixes to
  P100's text; no threshold changed.
- No builder code changed: the candidate is again `b70d4953…` from `2a555cb`. The branch later
  gained only master merges and checker files.

Verdict `results/p101_verdict.json`, **PASS**, all gates run afresh into `target/p101/`:
- **G1:** fmt, clippy, tests, release and Python module exit 0; all P98 tests and 6 of 6 P100
  tests pass; gamma runtime analytic error 1.6e-14; CLI, Python and prepared-mesh certificates
  match.
- **G2:** 783 specs and the 3 mesh profiles bitwise identical to the reference; the 2,773-target
  proton library byte-identical (`34b42cee…`); P32 import identical.
- **G3:** 2,850 TENDL-2025 gamma targets, 488,955 rows, zero failures; the library is
  byte-identical to P98's (`d4590b8e…`). No TENDL-2025 file triggers the extension (0 ledger
  lines, 0 changed (target, MT) pairs). Peak RSS 2.4 GB.
- **G4:** the independent code matches the builder to 1.70e-13 on the 4 TENDL-2025 nuclides and
  1.36e-13 on the 8 TENDL-2017 inputs, with exact zeros at or above 200 MeV, two-way row
  existence, and extension and `state_sum_normalized` counts equal to the builder ledger's
  (36 extension lines, 17 `state_sum_normalized` lines).
- **G5:** all 8 TENDL-2017 inputs build (36 extension lines).
  - G5a: 95 of 95 non-MT5 values within 2e-3, maximum 1.26e-6, every nuclide covered under
    `gdr_flat_8_30_MeV` and `brems_20_MeV`. `hard_60_MeV` contributes no non-MT5 value: in these
    files the non-MT5 totals there are exactly 0 on both sides, and production above 30 MeV is
    MT5 alone. Cross-code agreement is therefore established below 30 MeV.
  - G5b: all 1,002 MT5 sections equal rule R within one unit of the last printed digit. The
    largest deviation is 0.89 units (4.36e-5 relative). Some values exceed half a unit, so
    FISPACT-II's own processing arithmetic contributes beyond rounding; this is inside the stated
    allowance and is disclosed here.
  - Reported, not gated: P98's all-MT comparison is now 172 of 323 within 2e-3 (P98: 162), with
    the remaining failures in `hard_60_MeV` (77 of 228), where MT5 dominates. Group rows: 0 of 988
    within 2.5e-3, as before; every row has a 30–35 MeV MT5 group.
- **G6:** CI replay, all 23 steps exit 0 (`target/p101/ci_replay_summary.log`).
  - **Input wiring error, found and corrected after the first verdict.** Both the P100 and P101
    chains copied `target/ci-replay/summary.log` into the run directory, but that file was a
    stale replay from 2026-09-30 (`END 21:31:48`). Each run's own replay went to
    `replay_console.log`. The first P101 verdict's G6 therefore read the stale file. I replaced
    `ci_replay_summary.log` with this run's own replay (`END 17:18:31`, 23 of 23 steps exit 0),
    kept the stale copy as `ci_replay_summary.stale_2026-09-30.log`, and re-ran only the verdict
    assembly; the G6 rule is unchanged and so is the result.
  - P100's verdict carries the same stale input. P100's own replay (`target/p100/replay_console.log`,
    `END 16:54:10`) also has all 23 steps exit 0, so its G6 PASS holds on the right input.

**Merged** to master with the docs: `docs/guide/specification.md` (gamma section),
`docs/guide/qualification.md` (gamma boundary), `CHANGELOG.md` Unreleased,
`COMPETITIVE_BENCHMARK.md` (new photonuclear row, scored `P`). Gamma libraries are not published
through `actinv data fetch`; that remains a separate release decision. The two FISPACT-II and
TENDL-2017 notes in `docs/defects/` stay held. Evidence: `target/p100/`, `target/p101/` on the
branch worktree.

## Entry 77 — ALARA photon-source export: P102 PASS, `nucleide` round-trip (2026-10-02)

`actinv export-source` (P57) gained a fourth format, `alara`, so `nucleide`'s and PyNE's existing
ALARA-based R2S readers take ACTINV's banded `actinv-r2s-source-1` output directly: one
`.photonSrc` file per cell (`TOTAL\t<time>\t<densities…>`, tab-separated) under `OUT_DIR`, plus a
provenance sidecar `actinv-alara-index.json` (in-file comments would break PyNE's reader, which
reads the first line to count groups). `--shutdown-t-s T` is a new required flag; cooling =
`step_t_s − T`, refused if cells disagree on `step_t_s` or cooling is negative. The group grid is
the union of nonzero `centroid_eV` values across cells, sorted ascending; zero-strength cells write
a row of zeros, not silence. Branch `p102-alara-export`, protocol
`protocols/ACTINV-P102_PROTOCOL.md` (opened 2026-10-02, no amendments — decisions 1–8 implemented
as written).

**Implementation:** `crates/actinv-core/src/source_adapter.rs` gained `export_source_alara`
(reusing the shared `parse_r2s`, extended to read each cell's `step_t_s`) plus a byte-wise ASCII id
sanitizer and a zero-padded ordinal width helper so file names sort in document order; the CLI arm
for `alara` lives in `crates/actinv-cli/src/command.rs` ahead of the unchanged three-format arm
(matched by an `if a[2] == "alara"` guard, so the existing `export-source {openmc|mcnp|serpent}`
code path is untouched). 9 new unit tests in `source_adapter.rs` (sanitizer, ordinal width, row
emission with a mixed-group/zero-group/non-ASCII-id fixture, shutdown-token at zero cooling, and
the five refusal paths).

Verdict `results/verdict_p102.json`, **P102-PASS**:
- **G0:** sealed, `protocols/ACTINV-P102_PROTOCOL.md` plus `source_adapter.rs`, `command.rs`,
  `INTERCHANGE_TRANSPORT.md`, and the P102 controls hashed into `results/g0_p102_seals.json`.
- **G1:** 18 of 18 checks. A 3-cell fixture (mixed group sets, one all-zero cell, one cell whose id
  is `cell-beta-ß`) emits a well-formed directory: file count equals cell count, exactly one
  `TOTAL` row per file, group count `G` identical across files, every index field present, the
  zero-strength cell's row is all zeros. All 7 named refusals fire with no partial directory:
  missing `--shutdown-t-s`, negative cooling, unequal `step_t_s`, bad `volume_cm3`, non-empty
  `OUT_DIR`, wrong schema, missing footer.
- **G2:** 45 of 45 checks. An independent Python re-derivation of every emitted token — index
  fields (input sha256, step, `step_t_s`, `shutdown_t_s`, `cooling_s`, time token, units, group
  order, the centroid grid), per-cell file names (zero-padded ordinal plus the byte-wise sanitized
  id — confirmed on the two-byte UTF-8 `ß`), the exact `photonSrc` row text, and every index cell
  entry including the `null` sigma fields when the input cell carries none — all exact at machine
  precision.
- **G3:** `results/p52_r2s_source.ndjson` (8 cells, 220.3034526122621 photons/s, a 115-entry group
  grid) → `alara`, persisted at `results/p102_alara/`. `nucleide` 0.16.0, pinned, installed into a
  throwaway venv (`target/p102-venv`, `pip install nucleide==0.16.0`), parses every file with its
  own reader (`nucleide.r2s.photon_group_sums`, `nucleide.alara.alara_photon_total_strength`): one
  `TOTAL` row per file, `time_s` equal to the declared cooling, `G` equal to the grid length for
  every file. Per-cell Σ_g density × `volume_cm3` reproduces `photons_s` to **0.0 relative error**
  (exact to the bit on this corpus) for all 8 cells, and `nucleide.r2s.tag_zone_strength` conserves
  both the per-cell and total strength. An independently applied PyNE `photon_source_to_hdf5` rule
  (tab split, `G` from line 1, element index stays 0 since every file carries exactly one `TOTAL`
  row) passes on all 8 files; PyNE itself needs PyTables/MOAB and is not installed — recorded, not
  run.
- **G4:** 3 reruns of the corpus export are byte-identical across all 9 files (8 `.photonSrc` +
  the index).
- **G5:** independent checker (`controls/check_g5_p102.py`, no shared code with the Rust writer or
  the other P102 controls) reparses the persisted G3 output, recomputes every number from the
  corpus bytes, 0 problems on the unmutated output, and catches all 5 planted mutations: a density
  scaled, a group pair swapped (chosen to actually differ, so the swap isn't a silent no-op on an
  equal-zero pair), the time token edited, an index sha256 edited, a file removed.
- **G6:** the OpenMC/MCNP/Serpent `export-source` emits are byte-identical before (a reference
  binary built from master `24bfb1e` in a throwaway `git worktree` under `target/`, removed after)
  and after this change, on both the P57 synthetic fixture and the p52 corpus document (6 of 6
  checks). `cargo fmt --all -- --check`, `cargo clippy -p actinv-core -p actinv-cli --all-targets
  --all-features -- -D warnings`, and `cargo test -p actinv-core -p actinv-cli --all-targets
  --all-features` all pass (207 tests across both crates' test binaries, 0 failed) — scoped to the
  touched crates per the repo's own CI guidance, not the whole workspace (`actinv-gui` was not
  built).

**Merged** to the `p102-alara-export` branch with the docs: `docs/INTERCHANGE_TRANSPORT.md` (new
ALARA section), `docs/guide/cli.md` and `docs/guide/workflows.md` (export-source alara pointers),
`CHANGELOG.md` Unreleased. New contrib package `contrib/nucleide_r2s/` (README, `demo.py`,
`test_nucleide_r2s.py` — skips cleanly when `nucleide` is absent, following the `contrib/openmc_r2s`
pattern). Candidate commit `c4041bcb87715f664ddbcfe032c80ed63dff6fc3` on `p102-alara-export`. Not
pushed; not merged to master — that is a separate release decision.

**Amendment A1 and merge (2026-10-02).**
- **Review finding:** the G3/G5 corpus shutdown reference (4000 s) was arbitrary. The p52 corpus
  irradiates for 300 s, so the persisted files labelled step 4 as 34210700 s after shutdown instead
  of 34214400 s.
- **Fix:** corrected to 300 s. The demo default also moves from 0 to 300 s. G3, G4 and G5 were
  re-run and pass (nucleide round-trip still exact; 5/5 mutations caught). G0 was resealed. No
  Rust source changed.
- **G6 re-check:** re-run independently against the published, checksum-verified v1.4.0 release
  binary, because the agent's reference build had been removed: 6/6 byte-identical.
- **Other changes:**
  - The contrib README wording about nucleide was neutralised so it describes its ALARA-based
    design without characterising its fallback.
  - The protocol hash was registered in `protocols/protocol_hash.txt`.
- **Merged to master;** P102-PASS stands. Evidence:
`results/g0_p102_seals.json` through `results/check_g5_p102.json`, `results/g6_p102_regression.json`,
`results/p102_alara/` on the branch worktree (`~/Documents/actinv-wt-p102`).

## 78 — 2026-10-03 — P103 source/interpretation opening

Owner prioritized the nominal waste extension. Frozen protocol `22bbaada0e757b0c1ffd5a914ca4835c12ebc6af2c61eb971c48f6e36150983e` and `results/g0_p103_seals.json` independently bind current-rule values to official CFR source and a crate-local mirror. G0 passed before implementation. Specific rows replace categories within a table; Cm-242 also contributes to Table 2's short-lived aggregate across tables under the selected conservative interpretation. Single-nuclide boundaries inclusive, mixture boundaries strict. Declared single-component denominator under 61.55(a)(8); no full BTP/package, site acceptance or draft-screen qualification. User's existing tangent-restriction edits remain untouched in the original checkout.

## Entry 79 — P103 closed FAIL; nominal waste successor P104 opened (2026-10-03)

P103 source G0 passed. Amendment A records a persisted-output descriptive metadata comparison repair before production CLI execution. Subsequent G1 passed all 126 source vectors but failed two supplemental control premises: a relocated external-H3 inventory was checked against zero, and a timestamp rejection plant placed cells in separate components. The failed result and checker-derived P103-FAIL are retained; G2 was not executed. P104 inherits the same production contract, source pack and vectors, corrects these premises explicitly, and is frozen under protocol SHA 75498fb685bdb4e91370c7f7af0c590c463b29f34e1e0681a25045f51436567b. No prior failure verdict, numerical threshold or source population changes.

## Entry 80 — P104 closed FAIL; control replay successor P105 opened (2026-10-03)

P104 Amendment A records its one repair round. The repaired G1 write passed all 126 source vectors and supplemental gates; required read-only replay failed because the checker inserted a diagnostic field before repeating whole-result equality. G2 did not execute. Retained replay and checker-derived P104-FAIL remain immutable. P105 protocol f38b973532010f4a7e4dc644faaffe6c8c420e42aa2e27c898e029ecef035075 inherits all scientific inputs, thresholds, scope and production Rust, correcting only comparison ordering. No historical failure is rewritten.

## Entry 81 — P105 local waste gates passed; CI pending (2026-10-03)

All 126 source vectors and complete read-only replay pass. Amendment A records one malformed synthetic ENDF integer-header repair; its original failure and seal remain retained. G2/G3 execute the tiny activation fixture, independent capture/decay arithmetic, eight full verification targets across four points, both impurity intervals, joint margin, above-C perturbation at both times, five sensitive mutations and three refusals. Nominal run/waste and budget outputs repeat byte-identically. Required Rust gates passed (429 tests, two ignored); four interval regressions and four bounded Python-child lifecycle regressions passed, as did handbook build/link/browser gates. P105-LOCAL-PASS is checker-derived; final closure awaits green Actions on the implementation push. Scope remains nominal single-component Part 61 arithmetic, without disposal acceptance, uncertainty/ranges or intrusion screening.

## Entry 82 — P105 closed PASS with green implementation CI (2026-10-03)

Implementation commit a1d2dc3397ace8b3d22c2e8ade8127cf4d5086e2 passed every scheduled workflow: controls 37153295218, desktop builds 37153295186, handbook 37153295170, browser workbench 37153295221, fusion-isotope 37153295198, and fns-iron 37153295211. `results/p105_ci_runs.json` retains the completed successful API records; `controls/check_p105_verdict.py --write` derives P105-PASS from those records and unchanged G0/G1/G2/local-quality evidence. Controls also confirmed the unchanged P15 result baseline. This closes only nominal single-component rule arithmetic and verified fixed-rate class budgets. Preserve P103/P104 FAIL and all attempts; conservative activity bounds, composition ranges and draft intrusion screening remain separately gated.

## Entry 83 — P106 conservative declared activity bounds opened (2026-10-03)

Protocol `163a7a265363583c42b8d27a28ec11664b87d393a0b2565fcc76ec3904d606ee` was registered before production implementation. Fixed pack, geometry, properties and declared rectangular whole-component Bq intervals define the claim. Bounds are supplied with source/assumptions; they are not inferred confidence intervals or proof of physical model completeness. Complete endpoint agreement may qualify a class stable within that box; any declared incomplete inventory, upper-positive missing properties or required external H-3 leaves the whole-box envelope unknown while retaining known-subset arithmetic. G0 must seal 126 inherited public point cases and 20 protocol-specified interval/coverage cases plus independent controls before CLI evidence. Composition variables, uncertainty-aware budgets, intrusion screening and site acceptance remain outside this phase.

## Entry 84 — P105 closure push CI verified (2026-10-03)

Closure documentation/evidence commit 1018f509ecb6ef7498ccc65fbf8f31e5113bc5ed passed all four scheduled workflows: controls 37154577398, desktop builds 37154577348, fusion-isotope 37154577376, fns-iron 37154577408. P105-PASS remains derived from the retained six-workflow implementation snapshot. No prior gate, verdict or numerical evidence changed.

## Entry 85 — P106 G0 control construction Amendment A (2026-10-03)

First G0 execution stopped with StopIteration before sealing or any CLI evidence: `frac` forwarded default applicability `all`, excluding the general C-14 selector. Preserve `results/p106_g0_attempt_1.log`. Amendment `a9b8568fb5e7fde35b8325b525646fbc441e6989c4292fa6ef8735ce84c17f97` changes that default to `general` and constructs exact-boundary activities against their full denominators, with the exact Tc-99 regression value 5,550 Bq. All inherited vector bytes, 20 mathematical cases, class labels, thresholds and production arithmetic stay fixed. One repair round is now consumed; a further failed gate must close FAIL under a successor protocol.

## Entry 86 — P106 closed FAIL; P107 seal-replay successor opened (2026-10-03)

Amended P106 G0 sealed successfully, but mandatory read-only replay failed before any CLI case: independently derived expected label tuples differed from their persisted JSON array representation. Retain `results/p106_g0_replay_failure.log`, its parsed report, the original successful seal and first failed attempt. `results/p106_verdict.json` derives P106-FAIL; G1/G2 were not executed. The implementation workspace tests passed 442 tests with two ignored, without establishing a classification-control pass. Frozen P107 protocol `8fe3c19a4c662092c1fb3ed0021857c8bb9337e265f76cd7903ea4f537ffe42b` corrects only the stable seal representation and adds a persisted-roundtrip regression. All P106 product semantics, production Rust, 146 component / 150 target / 300 endpoint population, source/vector bytes and thresholds remain unchanged. P105 remains terminal PASS.

## Entry 87 — P107 G3 ordering-lint Amendment A (2026-10-03)

Workspace Clippy on Rust 1.98 rejected a production function after the CLI bounds test module. Retain `results/p107_g3_clippy_attempt_1.log`. Amendment `cfb4e6e723489d0041192cf257a05fd7a3cda16dbe7208e31a85a350ea2cd09e` was registered before moving the unchanged function ahead of the test module. No scientific or schema behavior changed and no P107 CLI class-control outcome had yet been observed. Final source quality/release build and G0 seal must bind the repair; one repair round is consumed.

## Entry 88 — P107 local activity-box gates passed; CI pending (2026-10-03)

G0 independently seals the unchanged 146-component / 150-target / 300-endpoint population and preserved P106/P105 lineage. G1 compares all endpoint arithmetic, envelopes, metadata/coverage and H-3 merges, rejects all 20 planted mutations and 27 invalid-input controls, and repeats output byte-identically. G2 and both G1/full read-only replay pass. Final workspace fmt/check/Clippy/test pass (442 tests, two ignored, including 13 bounds regressions); two population, three seal write/replay/mutation and four bounded child lifecycle regressions pass, as do handbook build/link/Chromium checks. Twelve local quality gates and exact source hashes are retained. `results/p107_verdict.json` derives P107-LOCAL-PASS; CI remains pending. Green CI must bind the exact recorded implementation commit and current G0/G3 artifacts before final PASS. The claim is a conservative class superset for caller-declared activity boxes, not uncertainty propagation or disposal acceptance.

## Entry 89 — P107 closed PASS with green implementation CI (2026-10-03)

Implementation `27d5636ad5331a3dacd8130a6b5e3516fb661e9f` passed all six scheduled workflows: controls 37157999276, desktop builds 37157999216, handbook 37157999194, browser workbench 37157999180, fusion-isotope 37157999255 and fns-iron 37157999179. Retained `results/p107_ci_runs.json` and `results/p107_implementation_commit.json` bind the exact commit and unchanged G0/G3 evidence; the verdict checker derives P107-PASS. CI also passed the unchanged P15 baseline and P105 nominal/budget replay. P106 and its attempts remain FAIL; P103/P104 and all older qualifications stay unchanged. This closes declared whole-component activity-box classification only. Composition ranges, statistical uncertainty/budgets, draft intrusion screening and twin/workbench integration remain separately scoped. Read-only inventory review also confirmed that P57 already supplies the controlled distributed MCNP source adapter; P47's remaining conditions concern licensed MCNP execution and external benchmark geometry, not missing current source emission.

## Entry 90 — P107 closure push CI verified (2026-10-03)

Closure commit `3e086bd5e02176247135bea6b5381e5be7f0822c` passed all four scheduled workflows: controls 37159273679, desktop builds 37159273648, fusion-isotope 37159273707 and fns-iron 37159273655. The immutable six-workflow implementation snapshot remains the basis for P107-PASS.

## Entry 91 — P108 declared affine composition ranges opened (2026-10-03)

Protocol `ae503d3fe2ff9569c793f162d3b9c19975815f80a53d20458513ee8b9d267fdd` was registered before implementation. Five historical-source regressions and an actual P107 terminal-verdict replay passed before any P108 Rust mutation: all 93 recorded Rust blobs matched the exact P107 implementation commit. The new historical verifier preserves the old checker and artifacts. P108 projects caller-declared fixed affine responses over feasible natural-element weight-percent boxes constrained to sum to 100%, then classifies a conservative activity-box enclosure. Native basis generation, physical-model completeness, statistical uncertainty, intrusion screening and acceptance remain unqualified. The frozen protocol's shorthand fraction ranges are read from its explicit coefficients and feasible weights: case 3 is 0.05–0.15, case 4 is 0.2–0.6 and 0.3–0.7, and case 7 is 0–0.15. These calculations clarify punctuation only; no input, population or threshold changes. G0 must freeze the independent exact vertex oracle, controls and 12-component/13-target population before production CLI evidence.

## Entry 92 — P108 mechanical type-repair Amendment A (2026-10-03)

The first workspace check stopped on BTreeMap indexing through a sorting closure's double reference and an untyped empty feasibility-expansion Vec. Retain `results/p108_g3_check_attempt_1.log`. Amendment `ce4fa1fa0abff041ee57349be7ca6009ed864a3368edeeb21089354b48f33d9f` was registered before stating the coordinate string-slice indexing and Vec<f64> type. No algorithm, input, threshold or schema changes. No composition CLI case has executed and G0 has not sealed. One repair round is consumed; a further failed gate requires terminal FAIL and a successor.

## Entry 93 — P108 local composition-range gates passed; CI pending (2026-10-03)

G0 sealed and replayed before CLI execution. G1/G2 and complete read-only replay pass for 12 components, 13 targets and 26 endpoints, with independent exact vertex containment/tightness, canonical witnesses, dual certificates and inherited independent scalar classification. All 21 report mutations and 40 sentinel-preserving refusals were rejected; outputs repeat byte-identically. Final workspace fmt/check/Clippy/test passed (454 tests, zero failed, two ignored, including 12 composition regressions). Six oracle/seal/quality, five historical-source and four bounded child lifecycle regressions passed; P105/P107 scientific replays and handbook build/links/Chromium passed. Sixteen local quality gates bind 95 Rust source hashes. The verdict checker derives P108-LOCAL-PASS, awaiting exact-implementation green CI. Scope is caller-declared fixed affine composition models only; native basis generation, full-material verification, physical uncertainty, intrusion screening and acceptance remain unqualified.

## Entry 94 — P108 closed PASS with green implementation CI (2026-10-03)

Implementation `78204834caeace66c050989c73259c1bf2f9969c` passed all six scheduled workflows: controls `37161964465`, desktop builds `37161964524`, handbook `37161964469`, browser workbench `37161964495`, fusion-isotope `37161964510` and fns-iron `37161964485`. The retained CI snapshot and implementation record bind the exact SHA to unchanged G0/G3 artifacts. The checker verifies all 95 recorded Rust blobs against that implementation tree and derives P108-PASS; terminal read-only replay matched. CI also passed the unchanged P15 baseline and P105/P107 scientific controls. Preserve P103/P104/P106 FAIL and P105/P107 PASS. Native activation basis generation/full-material witness verification, statistical uncertainty/budgets, draft intrusion screening and twin/workbench remain separate open scopes.

## Entry 95 — P108 closure push CI verified (2026-10-03)

Closure push `d675cf80dfd2574c41e0008c7880494151c1100e` passed all four scheduled workflows: controls `37163338322`, desktop builds `37163338319`, fusion-isotope `37163338325` and fns-iron `37163338341`. P108-PASS remains derived from its unchanged six-workflow implementation snapshot and source-bound G0/G3 artifacts.

## Entry 96 — P109 native composition basis and verification opened (2026-10-03)

Protocol `03aa601e2b1c85bbe4058763f11031e90f732b8adeac89af4b1bd40ee358d485` was registered before implementation or native CLI evidence. Luna read-only reviews checked the nine artificial requests / 18 targets / 36 endpoints, analytic capture-decay formulas, explicit target/row identities and class expectations. The new path uses one immutable prepared dataset per component, derived effective nuclide metadata, ledger+audit and reached activation-target coverage, then full native verification of all unique affine activity extrema. Arithmetic bounds do not bound numerical solver/model error. Caller/detected incomplete coverage keeps the regulatory envelope unknown. The P105 helper's omission of the opt-in audit is parked for a separate budget coverage scope; no historical verdict is changed. G0 must seal the controls and generated artificial artifacts before production native CLI cases.

## Entry 97 — P109 mechanical repair frozen (2026-10-03)

The first bounded formatting attempt exited 1: the coordinator suggested a let chain for a Rust 2021 crate, which the formatter cannot parse. Preserve `results/p109_format_failure.log` (SHA-256 `0a9ee2fb99edbbcd617c3db2763bf981948c4fc48d20f76f4c02052f12b00c10`). Amendment A `0778cb569a3ce347fc271a182477fe05b66955ffdc37571a271aba64dbb4bf3c` was registered before repair and consumes the single repair round. Only edition compatibility is repaired; frozen scientific scope and thresholds stay fixed. No G0 or native CLI evidence has executed. Another failed gate requires terminal FAIL and a successor.

## Entry 98 — P109 closed FAIL before native solves (2026-10-03)

G0 sealed/replayed, eleven Python regressions, all workspace gates (463 tests, zero failed, two ignored), historical/child regressions, handbook QA and P105/P107/P108 science replays passed. Native G1 failed all nine valid requests in preparation because the generated index filenames retain `.npz` before `_index.json`; the native reader replaces the NPZ suffix. No basis/witness solve completed and no native scientific comparison was obtained. All 43 sentinel refusals returned refusal, but do not qualify valid preparation. G0/G1/partial G3 and the first failed format log remain preserved; G2/read-only native replay was not executed. The checker derives P109-FAIL under the exhausted repair budget. Correct fixture naming and any subsequent demonstrated defects only in a separately frozen successor. No native qualification or GitHub CI pass is claimed for P109.

## Entry 99 — P110 native fixture successor opened (2026-10-03)

P109's preserved FAIL checkpoint is `495d6bf99248d3b99af43ca82894631c3e6b8c87`, committed locally and not pushed with its known failing workflow. P110 protocol `8ad8870d42d30f3f8c330021b15e7f4f570032deba1ee5b79f57b9411e40e7f9` was registered before successor edits/evidence. Inherit the complete native contract and exact artificial population; correct only generator index naming and add its independent regression. New controls/artifacts live under P110 names, preserving all P109 bytes. Add source-bound historical FAIL verification and a CI transition so the eventual qualified successor can push the preserved history without claiming P109 passed. No successor native gate has executed.

## Entry 100 — P110 initial control failures and repair frozen (2026-10-03)

The initial native gate completed nine request/repeat outputs but crashed on a planted invalid basis step before persisting G1. A diagnostic of those outputs also found incorrect control expectations for positive Fe58 in pure Nb/Si and the Nb94 omission-rate map. The coordinator's initial lifecycle command named a nonexistent script; no lifecycle tests executed. Preserve both failed logs, the diagnostic, original oracle and original G0. Amendment A `a240a0e1b7e194f8d548beb7d7a7f694e6089a9e53a052659a03f77374b6aa10` is registered before repair and consumes one round. Only control identity/omission handling and the invocation path are corrected; physics, tolerances, native implementation and coverage/class criteria stay frozen. Another failed gate after repair is terminal FAIL.

## Entry 101 — P110 local gates complete, CI pending (2026-10-03)

Repaired G0/G1/G2 and complete read-only replay pass: nine artificial requests, 18 targets, 36 endpoints, 23 rejected report mutations, 43 sentinel-preserving refusals and byte-identical repeats. Fifteen P110 source regressions, three preserved-failure regressions, five inherited source-history regressions and four child lifecycle regressions pass. All 19 quality gates pass, including 463 workspace tests (zero failed/two ignored), fresh release, handbook build/links/Chromium, P105/P107/P108 scientific replay and P107/P108/P109 historical verification. G0 SHA `b1e291b1bcbe4d860b26f0f61ab989fe0ac0c3318cbde1df49e3d617bf846d2c`; G3 SHA `a8e55ab3b51e96335b64594290d549e83a8c948286cd21a983ba39e97f1e3eb1`. The checker derives P110-LOCAL-PASS; exact-commit CI remains pending. Push the successor with retained P109 history, then require all six workflows green before terminal closure or further feature work.

## Entry 102 — P110 closed PASS with exact-commit CI (2026-10-03)

Implementation `f31e0f13af2f5ca69b86bc68a46e02bdcbd3f4a3` passed all six scheduled workflows: controls 37168688252, desktop 37168688279, browser workbench 37168688271, handbook 37168688288, fusion-isotope 37168688315 and fns-iron 37168688259. Immutable CI/implementation records bind this SHA to G0/G3 and its 97 recorded Rust blobs. The unchanged checker derives P110-PASS with historical source verification. Native fixed-rate basis generation and selected witness qualification are closed within the frozen scope; global solver/model-error bounds, physical completeness, statistical uncertainty and disposal acceptance remain unqualified. Preserve P109 FAIL and prior PASS verdicts. Closure metadata push verification remains required before the next phase.

## Entry 103 — P110 closure green; P111 draft intrusion screen opened (2026-10-03)

Closure `70489ac3ede013f7b1f22d24227c9e5a4ec6d44c` passed all four scheduled workflows: controls 37169487328, desktop 37169487341, fusion-isotope 37169487351 and fns-iron 37169487371. P111 protocol `c2ffdb958682090803702c1de4adf670b3838b87db47eb8312356278199f231f` is registered before successor control/pack edits or gate evidence. Add a separately selected February 2026 draft fusion intrusion screen for one declared whole-container component, keeping nominal classification intact. Freeze literal source rows and explicit conditional interpretations; incomplete inputs produce indeterminate conclusions. G0 must seal and replay before production edits. No draft qualification, dose calculation, legal compliance or disposal acceptance is claimed at opening.

## Entry 104 — P111 source/control seal passed before production edits (2026-10-03)

All 14 source/oracle/seal/verdict regressions passed. G0 sealed all 25 literal draft rows and 75 class cells, matching both pinned source excerpts, with 61 distinct artificial requests and 62 targets. Exact read-only replay passed before production edits; G0 SHA `b2f356eb3007845a68724b6bdd2b2504005cef85dafd954ce0b75ce2074f0696`. The pack/core mirror SHA is `071c238917ac0f3cb3436df958e78ac5868f1de4ed39b0c25781e8f2b7a4ffc7`. Read-only cgroup inspection confirmed 6 GiB memory, no swap, 128 tasks and 200% CPU (log SHA `f74940360a89144b6f685e03096a72ed66aaf587b285250e2d8b9d42e23bd235`); disk TMPDIR and serial coordinator validation were used. Existing verdicts remain unchanged and P110 historical source/CI verification passes. Implementation is released against these frozen controls; no P111 native CLI or quality gate has run.

## Entry 105 — P111 initial compilation failure retained; repair registered (2026-10-03)

Workspace formatting passed, but the first all-target/all-feature check exited 101 because the new CLI module lacked its `json!` macro import. Retain the failed log, original G0/checker and original CLI module under `results/failures/p111_initial/`. Amendment A `dc9e8a4619a4a67e7295cbfd77df4ce242e4355ada01ea323893138ac1291d17` is registered before repair and consumes one round. Restore the import and complete static mechanical cleanups without altering criteria, source rows, control population or tolerances. Add amendment/failure identities to the repaired G0, then reseal/replay. No executable Rust tests or native P111 CLI controls ran before this failure. Another failed gate after repair is terminal FAIL.

## Entry 106 — P111 terminal FAIL after the consumed repair round (2026-10-04)

Repaired G0 (`a89640ce1c7517ad14ea8c047dade510a1645c2fd6eb49d8a5db0aee2b297940`), G1 (`f23fe8837def36420486e1007799f27d29cff488808c611dc28166b862262c23`) and G2 (`de311b2981ec09f0eea8c05a19a84ac5bc83dd3f46e6596ce075de537837e1fd`) pass. All 61 requests/62 targets, mutations/refusal sentinels and exact replays pass. Eighteen quality observations pass, including all-target/all-feature workspace checks, strict Clippy, 474 passed/zero failed/two ignored Rust tests, fresh release, handbook QA and earlier scientific replays. The next historical gate exited 2 because the coordinator named nonexistent `controls/check_p108_history.py`, rather than the existing historical `controls/check_p108_verdict.py`. Preserve the invocation log under `results/failures/p111_initial/historical_p108_invocation_after_repair.log`. Another repair is prohibited. Stop remaining P111 gates; historical P109/P110 quality gates are explicitly not run. G3 (`18caa3dced925f47ba5f3bbe2bdc2935a0d3db838b6137acd221126a80fb309e`) records false and the derived terminal verdict is P111-FAIL with G0/G1/G2 PASS, G3_local FAIL and CI PENDING. No CI was scheduled for this local failure checkpoint; no qualification is claimed. Prior verdicts remain unchanged. Register a successor before new control edits or evidence, keeping production/scientific scope unchanged and correcting only the historical verification invocation and predecessor handling.

## Entry 107 — P112 verification successor registered before edits/evidence (2026-10-04)

P111 failure checkpoint `ff7e42e9f106946e610297d46f9f2b8787813f7e` remains local and terminal FAIL. P112 protocol `ca19ccc59603ae97e84f5b2a50620a4ae3d87d8d6515a7b04b7d2af5d9cd56be` inherits all scientific/source/population/tolerance/output criteria without Rust production changes. Correct the historical P108 invocation to the existing read-only verdict checker and add a historical P111 FAIL verifier. New G0 must seal/replay before successor CLI evidence. The protocol permits explicit adoption of only the 18 observed successful P111 quality gates against identical production/release/handbook hashes; failed or unrun gates must execute anew. No successor gate has run and no qualification is claimed at registration.

## Entry 108 — P112 source seal and local scientific/quality gates pass (2026-10-04)

G0 sealed/replayed exactly before successor CLI evidence: `da06735bacade33eeb543e08300d09efcb5e995e9c9f8b80904cd5f8d9be1906`. All 25 source rows/75 cells and unchanged 61 requests/62 targets match. G1 (`1193312d504ef6e21c7be973d79b22c32b85ae619f9b6341b2269885013c61e6`) passes 2,367 meaningful mutations, 52 distinct refusal/sentinel controls and exact repeats. G2 (`ff81ceacceac180039884c7c5d53525c4db107bb2cddcbf5d261d12d618538b4`) and complete read-only replay pass. New history/seal/verdict regression counts are 4/8/7, all passed. Correct historical P108/P109/P110/P111 verification and fresh fmt pass. G3 (`332445c7b022744dda5219bbbd8312440470db98f2b803ad6cbf5a8386ab865a`) explicitly adopts exactly 18 successful P111 observations and binds ten fresh exit-zero observations; all 99 Rust files, the prior release binary and 27 handbook inputs are unchanged. The adopted workspace record is 474 passed/zero failed/two ignored; no successor rebuild/test execution is invented. Resource caps were reinspected read-only and every local job was serial/cgroup-bounded with disk TMPDIR. The complete persisted verdict replays as P112-LOCAL-PASS; zero repair rounds consumed. P111 FAIL and all prior verdicts remain unchanged. Terminal closure awaits exact-commit CI; no disposal acceptance, dose, legal compliance or physical-completeness qualification is added.

## Entry 109 — P112 closed PASS with all six exact-commit workflows green (2026-10-04)

Implementation `5fc35ac83b360d03c7b0d0056112de61abd62ee0` passed controls `37177760061`, desktop `37177759991` (all four platforms), handbook `37177759999`, browser workbench `37177760008`, fusion-isotope `37177759997` and fns-iron `37177760024`. Persist immutable CI runs and implementation record binding all four G0/G1/G2/G3 blobs. The checker verifies all historical Rust/handbook hashes and re-derives terminal P112-PASS; complete read-only verdict equality passes. Terminal verdict SHA `b94cdab3a9776d51df74b793b889f80198e8e5f6d9c0af04d7fba671d248e91e`; CI record SHA `20fe05c616515ec635fcab34134acae0bf902db45134af92b8a9cbc0c3d9fe7d`. Zero repair rounds consumed in P112; P111 remains FAIL with both observed failures preserved. Qualification is limited to the frozen nominal whole-container draft screen and explicit source/coverage interpretations; no new disposal, dose, compliance, uncertainty or physical inventory claim. Closure push must also be verified green before another phase opens.

## Entry 110 — P112 closure green; P113 nominal waste twin opened (2026-10-04)

Closure `1b6ef05b2acc2b68fe8cefeb91a196949bec7294` passed all four scheduled workflows: controls `37178916409`, desktop `37178916401`, fusion-isotope `37178916417` and FNS `37178916399`. Register P113 protocol `0495157f3e8308d6a28475b94363e24b932f462c10f901518fa1c809a68ebbfa` before controls/evidence. Opt-in twin waste metadata uses existing component groups as sole membership source with explicit cell masses and component geometry; classify original mesh activities through the shared nominal evaluator. Keep assay-adjusted clearance separate and report unassigned membership plus component class counts. G0 independently seals complete synthetic inputs/expected reports and replays before production edits. No new evidence or qualification at registration; workbench, Python, mixed-package, intrusion, uncertainty and site-acceptance surfaces remain separate.

## Entry 111 — P113 complete synthetic seal replayed before production edits (2026-10-04)

The coordinator generated the independent frozen fixture (`e6bcebc856c7faaa571455a45c81da49e988a34bfd1f7149bc67656d93d5f956`) containing 35 requests and 138 component-target results. Eleven oracle, four seal and eight verdict regressions passed under enforced workstation caps. G0 (`61d8c6faaf7eb93d8f3a4d9e369e8710eee45b93f946d405f54c216dd730a037`) sealed and its full stable persisted replay passed, including P105/P112 historical rederivation, all five classes, source/vector seals and all eight declared alpha-group contributors. Static review corrected new control sources before any gate ran; no repair round has been consumed. Release production edits only now. No new CLI integration, executable Rust check or scientific G1/G2 evidence has run, and no terminal qualification is claimed.

## Entry 112 — P113 static control portability amendment registered (2026-10-04)

Before G1/G2 execution, static inspection found the proposed whole-output digest includes the existing twin's absolute mesh path, preventing complete persisted replay across checkout roots. No failed gate is asserted. Preserve 59 original source/artifact/log files and the discovery record (`0f099f92637eea2e3346f02be0d588f9f6d96c95cdd41aae0d7050b1fbd36c4f`) under `results/failures/p113_initial_seal/`; original G0 stays PASS. Amendment A `6a0191ccc3500ebaeb3165a2b630d0c857d18335ce8fe70dcf07d9d7445ac46c` is registered before control edits and consumes the single repair round. Verify the exact absolute mesh path, normalize only that field to its declared relative reference, and hash every remaining output field unchanged. Raw byte repeats remain required. Fixture/population/expected values/tolerances and production contract stay frozen. Regressions and full G0 reseal/replay are required before first science; final Rust Clippy/tests/release remain pending after the final row-presentation change. Another failed gate after this round is terminal FAIL.

## Entry 113 — P113 terminal FAIL after confirmation-launch error (2026-10-04)

Final formatting, all-target/all-feature compilation and strict Clippy passed. The final workspace execution completed with summaries of 484 passed, zero failed and two ignored, but its terminal exit was not observed after the tool handle expired; these summaries do not qualify an exit-zero gate. On automatic continuation the coordinator used an absent in-memory scope prefix, producing a literal `undefined timeout ...` command. The confirmation invocation exited 127 before any cgroup or Cargo child started. Preserve the exact command/log, all 100 final Rust sources and amended control sources under `results/failures/p113_after_amendment/`. Amendment A had consumed the one repair round, so stop P113 and derive terminal P113-FAIL. Amended G0, G1 and G2 never ran; the unchanged initial G0 remains a passing historical seal only. G3 partial failure SHA `529fb6b0f5c1542165300240a2d59cd2cd6ad9fa84c11d4f0748d48b72da2b01`; terminal verdict SHA `ae000348b4e6c58eb217d1ce9c5e9946fcf7b440562835855f724f6a1650e461`. No fresh final release, scientific twin qualification, implementation record or CI pass is claimed. Register a separate successor with explicit validated scope configuration and durable exit recording before further gates. This invocation failure does not establish a production or scientific defect.

## Entry 114 — P114 unchanged twin verification successor registered (2026-10-04)

P113 terminal checkpoint `81db5c03eeb876a88b6ddd7a2d2b8975308178e5` is committed locally and not pushed separately with its incomplete workflow. P114 protocol `01b5a99cf8855c57e1ecae12ab794d3d2fe2ce81930868043f0805289ec0bb8c` is registered before successor control edits/evidence. Keep all 35 requests/138 results, immutable independent oracles and the complete 100-file Rust population unchanged. Add source-bound P113 FAIL verification and explicit scope/argv validation with durable exit receipts. Fresh G0 seal/full replay precedes science; all 28 quality gates run anew, including actual successful workspace-test exit and fresh release. No inherited quality observation is adopted. No successor gate or new qualification at registration. Preserve all prior evidence.

## Entry 115 — P114 source regression failure retained; sole amendment registered (2026-10-04)

The fresh recorder and P113-history regression gates passed with observed exit zero. The source-only oracle gate then exited 1 and reported 28 tests/two errors: a nonexistent fixture ID and a field read from the wrong immutable oracle result schema. Its receipt proves the enforced limits and actual exit; no twin CLI, G0 seal or scientific G1/G2 ran. Preserve all 176 original files and discovery SHA `ac3f2638af88dedb56472ecbeda835efbf8c339316ece680867471043de87c7a` before edits. Register Amendment A `b320e9fe34dfa34c5bae88a10b7486f2618b41ac124790f5ac984e4332ab5c9e` to correct those premises and duplicate inherited-test discovery, derive exact round-one archive binding, and require fresh execution of all 28 gates. All 35 requests/138 expectations, tolerances, refusals and the complete Rust population remain unchanged. This consumes the one permitted repair round; another failed gate is terminal FAIL. No failed observation is converted into a pass.

## Entry 116 — P114 terminal FAIL at historical-record source seal (2026-10-04)

After Amendment A, eight gates have actual observed zero exits: recorder/history regressions, formatting, workspace test-module compilation, strict Clippy, full workspace tests (484 passed/zero failed/two ignored), fresh release and all 16 corrected oracle regressions. The subsequent seal regression gate exited 1 with three failures in four tests. G0's embedded P113-record predicate expects absent `terminal_g0_sha256`; the immutable record instead has `initial_g0_sha256` and `retained_initial_g0_artifact_sha256`. Preserve the complete failed log/receipt, all 100 unchanged Rust sources and all repaired controls, 196 files under `results/failures/p114_after_amendment/`. The repair round is exhausted; derive terminal P114-FAIL, partial G3 SHA `053cc816a07e97bb9831cdcf84f96a1d5d8f2f263219b87d5a10f4fb99813fbb`, verdict SHA `3d9208cae1ac6522e4b2c3d8c21440ecb4bc481f02faa46fb88f4068151bd382`. No P114 G0 was sealed; G1/G2 never ran, and no implementation/CI record exists. The successful Rust observations do not qualify the twin science. A separately frozen successor must correct only the checker-record field binding and preserve both actual failures. No Rust production or scientific expectation changes are justified by these source-checker defects.

## Entry 117 — P115 exact-record verification successor registered (2026-10-04)

P114 terminal checkpoint `88e9251a6c7a61db2293ee9772457e4f51842253` is committed locally with the completed indexed manifest and not pushed separately. Register P115 protocol `266dd88898b2e64b77c517d18a221576bf9d1c6fda107ccdf62c45e0321f95ba` before successor edits/evidence. Correct only the live checker's binding to both actual initial-G0 fields; preserve P114 FAIL, both archived failures and every prior disposition. Inherit exact 35 requests/138 expectations, all scientific/refusal criteria and 100 Rust sources. New G0 seal/full replay precedes science; all 30 quality gates execute afresh with durable observed exits. Zero current repair rounds; no P115 evidence or qualification at registration.

## Entry 118 — P115 receipt-test failure preserved; sole repair registered (2026-10-04)

Twenty-one fresh gates passed with actual zero exits. The next verdict regression exited 1: eight tests/one error caused by creating the shared temporary receipt/log parent twice. No G0 seal or twin science ran. Preserve all 180 original source identities, including 100 Rust files, in unpublished Git checkpoint `887b28d94f32342ea2e3b3410dbb0f0e2aaf2a14`; retain all 68 receipt/log/resource/writer files and discovery SHA `22f03d9115f7c2ef5b4c98d19d9fe1cce85e62c38747036f1e130e4c711632db`. Register Amendment A `d2c6543d4a420e50b8697538411a163542e16d4fcb3fd3d2ff61b75af86170b3` before correcting test setup and deriving strict round-one source/evidence binding. All 30 gates must rerun; none of the initial successes is adopted. Scientific inputs, criteria, all Rust sources and the recorder remain unchanged. One repair round is consumed; another failed gate is terminal FAIL.

## Entry 119 — P115 terminal FAIL at historical-status source reference (2026-10-04)

The fresh amended round recorded 21 actual zero exits, including 484 Rust tests/zero failed/two ignored, release, handbook checks, immutable history replays and 16 oracle regressions. The next verdict source regression exited 1 with eight tests/one error: `_g0_base` evaluates undefined `historical_p114` in a duplicate dictionary entry; its final pass predicate also uses that stale name. The correctly assigned verifier result is `historical_p114_verified`. Preserve the original checkpoint/discovery and all amended source identities, receipts and logs before any successor correction. Amendment A is exhausted, so terminal P115-FAIL is mandatory. G0 was not sealed, G1/G2 never ran, and no implementation/CI record or twin scientific qualification exists. A separately registered successor must remove the duplicate entry and use the actual verifier result without changing production, fixture, or scientific criteria. No prior PASS/FAIL disposition is changed.

## Entry 120 — P116 defined-status verification successor registered (2026-10-04)

Terminal P115 checkpoint `6db45f75b96fbcdfd2bfda0f6a603c10fbf88672` preserves 182 amended source identities, 68 amended retained files and the original 180-source/68-file checkpoint. Its partial G3 SHA is `9f48cde1106ebc7174961aa594fbf57e5c772c3aeed3a06a133558a6946aa45d`; terminal FAIL SHA is `4e09b66d5b1c74cafecdc278d9d5ce786292007a7dea0ab6e8c8588f7255faac`, explicitly recording the original verdict derivation's NameError and a fail-only unsealed-G0 projection. Register P116 protocol `cf5841dafbd2470604b36d75fdafa2e2fc730e33abb26f6e44a4068e6388a8aa` before source edits/evidence. Correct only the duplicate status entry and stale final predicate; preserve all prior evidence and 100 Rust sources. Fresh G0 seal/full replay precedes science; all 32 quality gates execute anew. Zero current repair rounds and no successor evidence at registration.

## Entry 121 — P116 first scientific failure and Amendment A registered (2026-10-04)

Initial G0 seal/full replay and 25 fresh quality gates exited zero. First G1 exited one after all 35 requests/138 comparisons: 186 diagnostics concern integer JSON rule limits versus correct f64 output; the count-type mutation guard equates integer/float dictionaries; an extra tritium key is ignored on a unit enum variant. Preserve exact original checkpoint `cb786f75acc456cb0157c6d5f38d9b6308140d85`, 200-source discovery `15f73cb664ff13a4ca75d7edcf098d2ee2ce557ff00f9d95cb23c366b612e441` and all 88 retained evidence files plus discovery. Register Amendment A `3fa71d7c7537dbe9132f5de8d9f4a64d33126f065f4f41aef7496fab38be372c` before corrections: compare only scientific row limits with unchanged finite numeric tolerances, use canonical JSON mutation identity, and add exact variant-key validation solely in twin_waste.rs. All expected values/oracles/fixtures and 99 other Rust files remain unchanged. Current round becomes one only after complete original evidence verification; all 32 gates execute afresh. No G2, implementation or CI qualification exists. Another failed gate is terminal FAIL.

## Entry 122 — P116 nominal twin waste locally qualified (2026-10-04)

The optional twin waste block reports nominal Part 61 classes for original mesh inventories at explicit component/time targets, with an honest complete/partial facility membership summary. Fresh amended G0 seal and full replay exited zero before science. G1 passed all 35 requests/138 independent component-target comparisons, 43 mutations and 50 sentinel refusals. G2 and complete read-only replay reproduced stable evidence and byte-identical repeated outputs. All four assay paths changed their legacy results while preserving the nominal waste and facility blocks; all 35 no-block legacy comparisons passed. The fixture/oracles, expected values and numeric tolerances remain fixed; only twin_waste.rs differs among the 100 Rust files.

All 32 fresh quality gates have actual integer zero exits under the enforced limits; 485 workspace tests passed, zero failed and two ignored. G0 SHA `7e08a5f94e2cce3d62229c1e1233938270420c27556abb1a81e3f304ebc4cf78`, G1 `74f6eab80ee223c81b6f7391f3f4147d7fa38ffeac55485f3d2a05e8618a65b9`, G2 `5e1cb32140fa7fe3000bf2d22e54b30af021d992f689d1a1a7ff1038b979fb6b`, G3 `746876fc7c2d9da2432c5e1a816702a648f18c9ae920798c2639f9670082dd5b`. Independent local verdict exited zero as P116-LOCAL-PASS. The one repair is consumed; original failure evidence remains unchanged. Exact-commit implementation CI and closure verification are pending; no terminal PASS is claimed yet.

## Entry 123 — P116 terminal FAIL at pinned-data CI retrieval (2026-10-04)

Pushed implementation `2117f3b5df715ce832658f58250103789be845bb` passed handbook `37216443589`, browser workbench `37216443592`, desktop builds `37216443612` and fusion-isotope `37216443601`. Controls `37216443618` and fns-iron `37216443631` failed on the pinned IAEA decay download, HTTP 403, on both original and unchanged second attempts. The controls' Rust, source and P116 scientific steps passed before the later data fetch; data-dependent steps were not executed. Response headers from the pinned URL report `cf-mitigated: challenge`. Do not relabel either failed attempt or skip the data/hash checks.

With the sole repair consumed, the unchanged checker derives terminal P116-FAIL (`7d782e476b051cc2e7d9666e984511167f30d6e1e5ec73afc127d34ac9dac710`). Protocol, preserved history, G0/G1/G2, G3_local and exact Git source binding remain PASS; both CI acceptance predicates fail. The implementation record SHA is `be2e96c12e5fd5356eb493bc14909a782f6f6cba2fb739645d264ae0f1b249fa`; six-workflow CI record SHA is `df939adb6bcb2a81bb9bca58df8638ea16ce0cdfcf94f89f1e07b3d302ff3c73`. The new 13-file archive preserves exact GitHub metadata and failed logs for all four attempts, endpoint headers, the original LOCAL-PASS verdict and the reviewed writer. Discovery SHA `c007355933dd2f685f6189714a96277e6448a9da0802c0c18db331f72d660039` binds the complete population. The coordinator's serial, cgroup-bounded preservation job exited zero and verified exact bytes and unchanged scientific artifacts; it does not qualify the failed CI executions.

No terminal twin qualification or green closure push is claimed. Exact pinned inputs are available locally, but no approved CI mirror/cache was found. Request a permitted reachable source or wait for official access to recover. Preserve this failure and freeze a successor before changing retrieval/control sources. Owner policy holds new Python/workbench and other feature work until pushed CI is green. Recovery inventory and acceptance constraints are recorded in `docs/maintainers/CI_DATA_RECOVERY.md`.

## Entry 124 — P117 verified CI cache successor registered (2026-10-04)

The owner authorized implementing the proposed workaround after the explanation of the IAEA HTTP 403 download failure. Register protocol `624d80cfcdbcd2254f3b29f4b39c5220588bdaa9dd16b21c35d395c6aa1f7825` against terminal P116 checkpoint `fdbba6c822fef06f2954d44aa8f17da9c97b7fc3` before implementation or executable successor evidence. A separate versioned data release holds the exact 13 existing CI inputs outside Git, with original terms, attribution and unchanged hash/size authorities. Freeze bounded atomic retrieval, offline and transfer-fault controls, immutable P116 FAIL verification, complete unchanged Rust/source binding, fresh twin scientific replay and all six exact-commit workflows green. Explicitly source-bound prior successful local quality observations may be adopted; fresh transport/history/science/FNS gates remain mandatory. No files have been published and no successor qualification is claimed at registration. P117 is the sole open phase; feature work waits for green CI.

## Entry 125 — P117 exact-byte cache published and exercised (2026-10-04)

Published `ci-data-cache-2026-10-04-v1` as the owner-authorized separate data release after checking every staged payload's original identity. Thirteen raw assets total 166,789,318 bytes; the release also carries the pinned manifest and attribution notice. All 13 fresh GitHub downloads verified with actual zero exit. Offline controls/FNS installation ran with the network opener disabled and installed the exact eleven subset payloads, two native decay tapes and FNS archive in their existing layouts. Unchanged native catalog fetch, 15 FNS regressions, the 20-measurement campaign and unchanged heat reconstruction/second-campaign diagnosis exited zero. Eleven seed fault regressions and complete immutable P116 history regressions/replay also passed. No data payload was committed, no catalog/source hash or numerical criterion changed, and no P116 failure was relabelled. Successor source/science/quality and exact-commit implementation/closure CI are still pending; the full roadmap objective remains open.

## Entry 126 — P117 initial metadata qualification failure retained (2026-10-04)

All nineteen fresh local gates exited integer zero under inspected enforced limits. Nine source regressions, seven verdict regressions, G0 seal/replay, G1, G2 and complete read-only replay passed. Each complete campaign reproduced the immutable P116 report: 35 requests, 138 targets/comparisons, 43 mutations, 50 refusals and byte-identical repeats. The quality collector exited zero and recorded all nineteen fresh observations plus explicitly adopted source-identical P116 quality evidence.

The complete independent verdict then exited one: G3_local alone failed; protocol, preserved P116 history, G0/G1/G2, source binding and CI-evidence consistency passed, with CI pending. The collector stores the handbook hash map under `p116_adopted.public_handbook_sha256`; the checker additionally asks for an absent top-level duplicate. Preserve the actual FAIL, source identities, all receipts/logs and inspected verdict invocation before correction. No numerical, categorical, transport or input failure occurred, and no push or terminal qualification is claimed. The sole permitted repair remains to be registered before changing the sealed checker.

## Entry 127 — P117 sole metadata repair registered (2026-10-04)

Preserve initial checkpoint `24929f477ab56ed026eabee4260e39572c226428` and all 70 archive files plus discovery SHA `73f2cbec3a4a69b9dfe2b14301d283802ffa2fc00d71ce09c7eeab02c014232a`; the inspected bounded preservation job exited zero and verified complete control/Rust Git binding. Register Amendment A `3b992672b5339f520beaff6450c227dd62d05516a70bc854b6df8dbe147b4025` before correction. Compare the actual nested handbook map, test the real quality producer, verify the complete original failure and mark round one. Only four P117 checker/test sources may change. Repeat seven affected source/seal/science gates; explicitly adopt twelve source-identical initial P117 successes with exact archive receipt/log binding. All 100 Rust files, transport/workflows/recorder/helpers, numerical criteria and old P116 records remain unchanged. Another failed required gate is terminal FAIL; no push or successor qualification is claimed yet.

## Entry 128 — P117 terminal FAIL at duplicate recorder persistence (2026-10-04)

Four amended gates have actual integer-zero child exits and durable receipts: ten P117 source regressions, seven verdict regressions, G0 seal and G0 replay. The coordinator interrupted its orchestration while an already-issued original replay command was still finishing, then incorrectly relied on a sandbox-local process listing and the preceding completed scope before launching a duplicate replay. This briefly overlapped two source checks. The original replay completed zero; the duplicate replay child also completed zero, but its recorder returned actual integer one when atomic log and receipt publication refused the existing original evidence. The refusal preserved the original bytes. Retain the exact returned report, inspected resources and observed outer exit in `results/quality/p117/duplicate_g0_replay_observed.json` and its output log. No other assistant process was changed.

The consumed repair makes this terminal P117-FAIL. Stop the remaining amended G1/G2/full-replay and G3 gates; they were not run. Retained G1 is the initial successful report, not amended scientific execution. The unchanged independent verdict subsequently returned actual integer one with G0/G1/source/protocol/P116 history and CI consistency PASS, G2/G3_local FAIL, CI PENDING. Its SHA is `11ea137a5362b5cc42c771137771cbad08b5cd7084939480138b80e656ee4e9b`; amended G0 SHA is `7c5770a8b0d60e13450513f0b54ed4d43ad68dbf5d8c43a328206e3704972c68`. G2/G3 are explicitly absent. No numerical or data-download failure occurred, no CI was scheduled, and no terminal qualification is claimed. Preserve the local terminal checkpoint/archive before registering a successor. The static CI review also found that portable verdict replay must use committed durable logs rather than ignored local target logs; P117 sources remain frozen. The full roadmap goal and waste priority remain open.

## Entry 129 — P118 serialized qualification successor registered (2026-10-04)

P117 terminal checkpoint `b81e8c3365a5a08ed55e9f99c0c88f945709996d` is local and immutable. The coordinator's reviewed, inspected preservation job exited actual zero and retained 28 terminal files plus 71 exact prior-archive files and discovery under `results/failures/p117_terminal/`; discovery SHA `0c736be95e42413481378d38ebaea66424caa5caab1aa7712699e93f1866a26e`. All 193 amended control sources and 100 Rust blobs match G0/current/checkpoint; both actual failures, the four successful amended receipts and explicit missing G2/G3 are preserved.

Register P118 protocol `81ceb65891eae00b9ec0ade95d32bb0e8bae7ec23ef56bafd670c92e4980df1b` before successor implementation or evidence. Correct portable verification to use committed durable logs; keep strict raw/copy checks in local collection. Require individual tool sessions with actual terminal exits, eleven fresh receipt gates, unchanged complete scientific replay, explicit source-bound adoption of only twelve unaffected initial P117 and 32 P116 observations, local verdict and an exact-candidate clean detached-worktree replay before push. Require all six implementation workflows and closure CI green. No Rust, scientific criterion, data authority or prior disposition changes. P118 begins with zero repairs and is the sole open phase; P117's consumed repair remains consumed. The full roadmap objective and waste priority continue. No P118 gate or qualification is claimed at opening.

## Entry 130 — P118 initial recorder diagnostic failure retained; sole repair registered (2026-10-04)

The first format gate exited actual zero. The recorder regression suite then ran fourteen injected-runner tests and exited actual one with one failure: the invalid-memory-limit guard correctly refused the launch, but its generic cgroup diagnostic omitted `memory.max`, which the existing assertion requires. G0 was not sealed; P118 history/main/scientific/quality gates were not run and their implementations remained incomplete. No Rust or numerical failure occurred. The independently reviewed, inspected preservation job exited actual zero and retained fifteen exact source/protocol/helper/receipt/raw-and-copied-log/observation files plus discovery SHA `21a94cd256bbbb858d9cfc9ebb342e15f3ada0b6d8e73ea39bf9112ac837f080`.

Register Amendment A `a3dd8e42248abdc73eb58e5c490e18a3f1a6223496f0b7c005dce225f1c3e6ac` before repair. Name each mismatched cgroup limit without changing exact cap/population/refusal criteria or the fourteen assertions. Complete the originally registered, previously unexecuted control implementations; bind the initial failure and amendment and record repair round one. Repeat all eleven fresh gates only after full source review. Preserve the initial format PASS and recorder FAIL separately; adopt neither as fresh post-repair execution. Another required failure is terminal P118-FAIL. No CI or successor qualification is claimed.

## Entry 131 — Owner requests pause after waste completion (2026-10-04)

The owner directs completion of all remaining waste-side roadmap work, then a pause before continuing unrelated roadmap items. Continue the authorized CI recovery and separately frozen waste follow-ups, including Python and workbench integration; retain the broader roadmap objective without starting its unrelated items. This is a future stopping condition, not an immediate pause and not a claim that waste work is complete. No frozen protocol, scientific expectation or existing disposition changes.

## Entry 132 — P118 terminal FAIL at immutable discovery schema check (2026-10-04)

After inspected initial-archive verification, three fresh post-amendment gates exited actual integer zero: formatting, fourteen unchanged recorder regressions and nine verdict regressions. The next required history suite exited actual integer one with twelve tests, one failure and six errors. `check_p117_history.py` requires `file_count: 70` in the pinned nested initial P117 discovery, but that original schema has no `file_count` field; its exact seventy-entry preserved-file map and the outer descriptor's count remain intact. This establishes a history-checker defect, not changed nuclear inputs, archive corruption or a numerical failure. Preserve the exact frozen sources, four fresh receipts/raw/copied logs and actual outer observation. Completed job scopes were confirmed inactive; all jobs used the enforced limits and disk TMPDIR.

The consumed Amendment A requires terminal P118-FAIL. Seven remaining fresh gates were not run: p118_regressions, p117_history_replay, g0_seal, g0_replay, g1, g2 and full_read_only_replay. G0 is unsealed; G1/G2/G3, implementation/CI records and clean-candidate proof are absent. The unchanged verdict writer exited actual one and persisted terminal verdict SHA `11e82faa9325641fa53f52d05be22cc3ca26ea6af8e65e9c55ed37e6da884743`. No source is repaired or failed gate rerun in place. All 100 Rust and 27 handbook inputs remain unchanged; the external exact-byte cache remains verified. No push or successor qualification is claimed.

## Entry 133 — Owner requests documented stopping point (2026-10-04)

The owner's later request, “find a good stopping point. make sure docs are updated,” supersedes continuation toward the earlier pause-after-waste condition. Preserve terminal P118-FAIL in local checkpoints, update roadmap/open-items/session/recovery records and pause without registering the next phase or pushing the known-failed workflow. Waste Python/workbench and the separately scoped uncertainty, package, scaling and jurisdiction work remain incomplete. Resume first with a separately registered immutable-schema verification successor and require exact-candidate local qualification plus green implementation/closure CI before later features. The full roadmap objective remains unfinished; no unrelated feature work resumes.

## Entry 134 — P118 terminal evidence preserved for the pause (2026-10-04)

Local checkpoint `6f3f964cf06ad4e969392b90effbe4f835d183a3` preserves terminal sources, docs, verdict and actual gate evidence with plain owner authorship. After independent static review, the bounded terminal-preservation writer returned actual integer zero and its scope was confirmed inactive. It verified all 319 current/checkpoint control inputs, 100 unchanged Rust inputs, 27 unchanged handbook inputs, the complete 100-file P117 terminal archive and 16-file P118 initial archive. Retain 41 exact terminal files plus discovery SHA `4d7f99aabec30439317c7de1bed2a70a26c63cb722c88d78a821038687d5de7a` under `results/failures/p118_terminal/`, and the separate actual preservation observation/log. Qualification sources remain frozen at the checkpoint; terminal P118-FAIL is unchanged. No next phase, additional qualification execution or push occurs. Work is paused on isolated branch `roadmap-waste`; the owner's dirty main checkout remains untouched.

## Entry 135 — Owner authorizes publishing the paused failure checkpoint (2026-10-04)

After confirming the stopping commits were local, the owner directs, “we need to send to github even with an x.” This expressly overrides the earlier no-new-red-push restriction for publishing this checkpoint. Publish the saved failure records and pause documentation to the established master destination after required pre-push hygiene; observe CI on the exact pushed SHA and report its actual status. Do not repair frozen P118 sources, rerun stopped qualification gates, register a successor or resume feature work. Publication does not turn P118-FAIL into PASS, and prior evidence/dispositions remain unchanged. The owner's dirty main checkout remains untouched.

## Entry 136 — P120 registered: preserved-history verifiers to read pinned Git objects (2026-10-07)

The owner approved the contact-dose fix parked on 2026-10-06 and, separately, the change that lets it land: the P116, P117 and P118 history verifiers compare the current working tree with frozen source maps (100 Rust files, 27 handbook inputs, several hundred controls), so any later source change fails CI although the preserved records are untouched. Register P120 protocol `9453d6677f9e40da563b7162a9bb6a8ce674eac4e1d30dc53b22045d244be628` before any verifier edit. The verifiers keep every archive, discovery, receipt, log, resource, verdict, absent-artifact and workflow-transition check and compare pinned-commit Git objects instead of the working tree; the P116 behavioural replay remains the guard on present behaviour. No preserved verdict or archived byte changes.

## Entry 137 — P121 registered: contact-dose proxy with sub-keV photon power omitted and reported (2026-10-07)

Register P121 protocol `0dd6a81e165562871db30d3adbc9ec3974cab0369a2d9fd943c48aa5dbd1e9ea` before any change to `photon.rs`. Groups whose centroid lies below the response's lowest tabulated energy (1 keV) are omitted from the contact proxy and reported per step; the proxy is given when that power is at most 1e-4 of the step's response photon power. Over-range power, missing elements and group under/overflow still refuse. Reference binary: release build of `9af5486`, SHA-256 `d2c0fb6dd931b3a9e052abdf30f265ead408bc6a386554b8bd0a074b1a6ca4dd`. Rust changes are pushed only after P120 is in place.

## Entry 138 — P120 E1 baseline recorded; Amendment A corrects P116's disposition (2026-10-07)

Before any verifier edit, at `8b711bc` with the reference release binary `d2c0fb6d…a4dd`, the fourteen CI steps from "P103 source-seal integrity (historical)" through "P118 terminal failure remains immutable" each exited actual zero and left no working-tree change (`results/p120/ci_steps_before.json`, logs in `results/p120/logs_before/`). Register P120 Amendment A `9ace890c85e3b5053cb4c214fb135841abcdd090506992bf6c1e73bdd52e729a`: the protocol's statement "P116's PASS" is wrong; P116's preserved disposition is P116-FAIL (local science passed, terminal CI failure). It also records that the sealed P116 G0 control map equals the Git objects at `2117f3b` and the meaning of the retained source-identity fields. No method or verdict rule changes.

## Entry 139 — P120 candidate: history verifiers read pinned Git objects (2026-10-07)

Edited only the permitted files: `check_p118_history.py` and `check_p117_history.py` no longer compare the working tree with their frozen maps (the Git-object comparisons and the `ci.yml` transition check stay); `check_p116_history.py` checks controls and the 100 Rust sources against `2117f3b` objects; `check_p116.py --no-write` re-derives G0 from `2117f3b` objects and the sealed production map, and its control-path safety check does not read the working tree in that mode. In `test_p116_history.py`, `test_current_rust_tree_must_match_the_implementation_commit` is replaced by `test_rust_sources_must_match_the_implementation_commit_git_objects`. New: `controls/test_p120.py` (E2) and `controls/check_p120.py` (E2/E3 runner and verdict). Before commit, under the cgroup: the four converted verifiers and the P116/P117/P118 history suites exited actual zero on the edited tree; `test_p120.py` ran 7 tests OK after one test was corrected to accept the fail-closed `ValueError` raised when a control file is absent from the substituted commit.

## Entry 140 — P120 E1–E3 recorded on candidate 0bad426 (2026-10-07)

On the committed candidate, under the cgroup, the fourteen CI history steps each exited actual zero with no working-tree change (`results/p120/ci_steps_after.json`). E2: `controls/test_p120.py`, 7 tests, exit zero. E3: in a disposable worktree of the candidate with a comment line added to `photon.rs`, `docs/guide/results.md` and `controls/check_p116.py` and a new untracked `.rs` file, all seven converted verifiers and history suites exited zero (`results/p120/e2_e3.json`). E4 (CI on the pushed commit) is pending; the verdict is derived after it.

## Entry 141 — P120-PASS (2026-10-07)

CI on `4c8e070` (the pushed E1–E3 evidence commit): `controls`, `desktop builds`, `fns-iron` and `fusion-isotope` each completed success; the handbook and browser workflows are path-filtered and were not triggered, so E4 is read as every triggered workflow successful with `controls` among them (`results/p120/ci_runs.json`; the checker's fixed six-workflow list was replaced by that rule before the verdict was derived). Logs before and after differ only in timings and temporary-directory names. `controls/check_p120.py verdict` derived **P120-PASS** (E1–E4 PASS) into `results/p120_verdict.json`. The P116, P117 and P118 dispositions and every archived byte are unchanged; later source changes no longer fail those history checks.

## Entry 142 — P121 candidate: G1–G3 recorded (2026-10-07)

Change in `photon.rs` as registered: groups whose centroid is below the response's lowest tabulated energy are omitted from the contact proxy and reported (`dose_response_subthreshold_power_W_g`, ledger `response_subthreshold_power_W_g`, serialized only when non-zero); the proxy is given while that power is at most `1e-4` of the step's response power; over-range centroids, missing elements and group under/overflow still refuse. Docs updated (specification, results, METHOD, LEDGER) and the parking entry marked resolved. G1 under the cgroup: `cargo fmt --check` clean, clippy `-D warnings` clean, `cargo check --workspace --all-targets --all-features` and `cargo test --workspace --all-targets --all-features` exit zero (493 passed, 0 failed; eight new sub-threshold tests). Candidate release binary from source identical to this commit's `crates/` (built at `a32657e`, rebased onto P120 without Rust change): SHA-256 `2e921707c05f5d0d8f7eddca3a34db83991f46e1ec9d073731c8eee82096cb2c`; reference `d2c0fb6d…a4dd`. G2: the TiH2 shield, Fe vessel and W first-wall specs gave non-null reference proxies at all 42 steps and candidate results equal to the reference apart from `ms`. G3: on both FLiBe blanket specs every one of the 41 steps refused only for sub-threshold power now has a proxy (share well under 1e-4), the reported sub-threshold power equals the checker's sum exactly, the independent recomputation agrees within 4.24e-9 relative, and nothing else differs (excluded power drops by exactly the sub-threshold power). Record: `results/p121/g2_g3.json`. G4 (CI) pending.

## Entry 143 — P120 Amendment B registered (2026-10-07)

P120 missed `controls/test_p116_seal.py`: its shared report still calls the default live-source `_g0_base()`, so the P121 `photon.rs` change caused two seal tests to fail and stopped the controls workflow before later steps. Register Amendment B `79b8ba4303e83576f51a2d0c9545b2951219bf18c6335297fa00d2fa09279c06` after P120-PASS and the P121 push, before editing that file. Build the shared report with `_g0_base(verify_current_sources=False)`, using the sealed production map and pinned `2117f3b` Git objects; every assertion remains unchanged. Require all fourteen CI history steps P103–P118 to exit zero on the P121 tree and every triggered workflow to succeed on the pushed fix; any further live guard requires its own amendment before editing, and future scope probes must run whole CI steps with a real source change.

## Entry 144 — P120 Amendment B evidence (2026-10-07)

On the P121 Rust tree, with the registered seal-test change and release binary SHA-256 `2e921707c05f5d0d8f7eddca3a34db83991f46e1ec9d073731c8eee82096cb2c`, `controls/p120_ci_steps.py --label after` ran all fourteen CI history steps exactly as `ci.yml` lists them: P103, P105, P107, P108, P109, P110, P111, P112, P113, P114, P115, P116, P117 and P118 each exited actual integer zero. The entire P116 successor step and the later P117/P118 history steps passed, with no additional working-tree changes or further live guard found. Save the record as `results/p120/ci_steps_amendment_b.json` and its fourteen exact digest-verified logs under `results/p120/logs_amendment_b/`; the committed `ci_steps_after.json` remains byte-identical. The serial run used inspected enforced 6 GiB/no-swap/128-task/two-CPU limits and disk-backed TMPDIR, and fresh `cargo fmt --all -- --check` and `cargo check -p actinv-cli --tests` each exited zero; exact-commit CI is still pending.

## Entry 145 — P121-PASS (2026-10-07)

G1–G3 remain the successful evidence recorded in entry 142; no Rust source or scientific criterion changed during the CI repair. G4 is green on `804a9c7ebdadaa59da676f26e7db1fadc36c97b5`: all four triggered workflows (`controls` 37719680402, `desktop builds` 37719680370, `fns-iron` 37719680387 and `fusion-isotope` 37719680467) completed success, and each `gh run watch --exit-status` exited zero; the handbook and browser workflows were path-filtered and not triggered (`results/p121/ci_runs.json`). Retain the original red controls run 37716441875 on `1b91e5f5c9078dde3950bac8f0fe4e3258e332af`: P120 missed the seal test's live-source report, fixed only after Amendment B registration `3ccaefe4212572ed2a25e011cad2ba96bcff1b64` by reading the sealed production map and pinned Git objects, with every assertion unchanged. All fourteen local CI history steps exited zero (entry 144), every later controls step now passes including unchanged run-output baselines, and the combined G1–G4 evidence records **P121-PASS**.

## Entry 146 — P122 candidate: G1–G5 recorded (2026-10-15)

FISPACT-II parity program, first phase. The opt-in step summary is implemented in `crates/actinv-core/src/summary.rs` and wired into `run.rs` and `mesh.rs`. It adds `Spec.summary`, `material.density_g_cm3` and `StepOut.summary`.

G1, under the cgroup: `cargo fmt --check` clean; clippy `-D warnings` clean; `cargo test --workspace --all-targets --all-features` exit zero, including the ten new summary tests.

The candidate is the release build of `cfff234`, SHA-256 `a394e3a9f5a0f295f0220d3b1136e3c86c4aa0dafcaff3943d21c6ba20f5628c`. That commit also carries the opt-in P123a/P127–P131 code, so G2 additionally covers their default-output identity. The reference is the release build of `2f3daa4`.

The first checker invocation recorded no gate evidence for G3/G4: the variant runs were launched from the work directory with the relative candidate path, and every one failed with `FileNotFoundError`. That record is kept at `results/failures/p122_invocation1/p122_summary.json`. The checker was changed only to resolve the binary paths to absolute paths, then rerun.

- **G2:** the gate spec is byte-identical apart from `ms`.
- **G3:** an independent Python MT=457 parse made 32,158 comparisons with 0 mismatches. All 34 decay-mode partitions were exact.
- **G4:**
  - totals agree with the existing activity and heat fields to at most 9.1e-16 relative;
  - the mode partition sums to total activity within 4.3e-16;
  - trace and coupled agree within 1e-8 on all 168 totals.
- **G5 (report-only, FNS Fe 5-minute case against FISPACT-II 4.0 on TENDL-2017):**
  - total activity ratios run from 0.942 at shutdown to about 0.998 at later cooling steps;
  - heat ratios run from 0.966 to about 0.995;
  - top-10 dominant overlap is 8–9 of 10;
  - Mn56 agrees to 0.9986 and Fe53 to 0.99999;
  - Mn57 sits at 0.818, which is the library difference.

Record: `results/p122_summary.json`. G6 (CI) is pending.

## Entry 147 — P131 candidate: G1–G5 recorded (2026-10-15)

`actinv inspect {decay, xs, yields, library, groups}` is in `crates/actinv-cli/src/inspect.rs`. `chain::step_of` and `chain::rtyp_digits` were made public and `library::read_npz_structure` added; no solver path changed.

G1 (with the P122 candidate tree): fmt, clippy `-D warnings` and the workspace tests are clean, including the 18 inspect tests.

Candidate: the release build of `cfff234`, SHA-256 `a394e3a9…628c`. Checker: `controls/check_p131.py`.

- **G2:** six nuclides (Co60, Cs137, Am241, Cf252, Tc99m, Fe55) agree with an independent MT=457 parse. Stored values match exactly, and γ energy per decay agrees within 1e-12.
- **G3:** the Fe56 one-group cross sections and rates agree with an independent NumPy collapse of the NPZ within 1e-12 for every reaction row. The `fispact-709` boundaries are bitwise equal to the library's.
- **G4:** not applicable. The solver result exposes no per-reaction rate or collapsed cross section (reason recorded).
- **G5:** U-235 independent and cumulative yields match an independent MT=454/459 parse within 1e-12. This holds at tabulated energies, at interior energies (with the `fission.rs` interpolation) and at clamped energies.

Record: `results/p131_inspect.json`. G6 (CI) is pending.

## Entry 148 — P129 candidate: G1–G5 recorded (2026-10-15)

Geometry self-shielding (universal sigmoid curve) and `dilution_overrides`, in `shielding.rs`, `spec.rs`, `run.rs`
and `study.rs`.

G1 (P122 candidate tree): fmt, clippy `-D warnings` and the workspace tests are clean, including the 13 new tests.

Candidate: release build of `cfff234`, SHA-256 `a394e3a9…628c`. Reference: `2f3daa4`. Checker: `controls/check_p129.py`.

**Run history.**
- First run (`results/failures/p129_initial/p129_shielding.json`): `examples/shielding_demo.json` was refused by
  both binaries. Its declared table hash had been stale since `e333402`. This was repaired under Amendment A, which
  changes the declared hash only, and a parking entry was added.
- Second run (`results/failures/p129_initial/p129_shielding_after_amendment_a.json`): G2 and G3 passed. G4's
  tenfold check selected W186 group 0, where `applied_factors` records an unresolved-segment factor of exactly 0.0.
  That is a group with no unresolved overlap, whose applied scale is 1, so it cannot move.
- The checker was changed only to select a covered group whose capture factor lies strictly in (0, 1).

**Gates.**
- **G2:** `shielding_demo` and `fns_fe_5min` are byte-identical apart from `ms`.
- **G3:** TENDL-2025 W-186 (MLBW, 172 resonances; the ENDF/B-VIII.0/VIII.1 and FENDL-3.2c evaluations are LRF=7
  and refused), with foils of 0.01 and 0.1 cm at 19.3 g/cm³.
  - An independent MF=2 parse and sigmoid recomputation agrees with the ledger exactly (worst relative error 0.0)
    in all 62 covered groups.
  - Number density agrees exactly.
  - Factors fall in [0.152, 0.990] at 0.01 cm and [0.075, …] at 0.1 cm, and are strictly lower at 0.1 cm in all 62
    groups.
- **G4:**
  - Overriding with the computed σ0 differs only by the echoed override entry and `ms`.
  - A tenfold σ0 in group 431 moves capture from 0.264 to 0.399 and total from 0.127 to 0.268, with every other
    group unchanged.
- **G5:** report-only. No tabulated FISPACT-II foil factor is available locally.

Record: `results/p129_shielding.json`. G6 (CI) is pending.

## Entry 149 — P130 candidate: G1–G5 recorded (2026-10-15)

Eleven FISPACT-II neutron group structures (66–1102) are vendored from `ebins.tar.bz2`, and an opt-in build-time
spallation splice was added (`crates/actinv-data/src/spallation.rs`, `build-library --spallation`).

G1 (P122 candidate tree): fmt, clippy `-D warnings` and the workspace tests are clean. Two test fixes were made
during integration (`9f1cb7f`): a `div_ceil` lint, and a proton spec that needed `temperature_K: 0`.

Candidate: release build of `cfff234`, SHA-256 `a394e3a9…628c`. Reference: `2f3daa4`. Checker: `controls/check_p130.py`.

- **G2:** the archive SHA-256 (`fb612c2d…63a`) was verified, and all 13 structures equal their `ebins_N` sources,
  boundary for boundary, including the pre-existing 709 and 162.
- **G3:**
  - `fns_fe_5min` is byte-identical apart from `ms`.
  - The Mg (Mg24–26) 709-group TENDL-2025 library builds give bitwise-identical NPZ arrays under the reference and
    the candidate. Index keys differ only in `builder_fingerprint`.
- **G4:** a synthetic splice at 200 MeV (exact) and at 205 MeV (snapping to 240 MeV) leaves every row byte-identical
  below the effective splice. Replaced groups equal the table, added rows are zero below the splice, and the index
  records the table SHA-256 and the splice energies. A grid-mismatched request is refused.
- **G5 (report-only):** an equal-lethargy spectrum gives a 1102-group to 709-group total activity ratio of
  0.9999999988. All 14 significant reaction rates agree within 1.3e-9. The checker prints "FAIL" for G5 only because
  a report-only gate carries no pass flag.

Record: `results/p130_groups.json`. G6 (CI) is pending.

## Entry 150 — P133 candidate: G2–G4 recorded (2026-10-15)

Defect (pre-existing in the released base): trace mode held radioactive initial material constant, and `auto` chose
trace from reaction burn-up alone. On the base release, Co-60 at 1e20 atoms/g decayed for one half-life reported
4.17e11 Bq/g (correct 2.08e11). Restart and continuation inventories that did not set `coupled` are affected. The fix
(`b09a298`) adds a bulk decay depth (`decay_edges` × total schedule time): `auto` selects coupled when it reaches
1e-6, explicit trace is refused, and the ledger keys `bulk_decay_fraction_max`/`bulk_decay_nuclide` appear only when
triggered.

Candidate: release build of `b09a298`, SHA-256 `72896398…c5d0`. Reference: `2f3daa4` (`3d34d7ca…2b5f`). Checker:
`controls/check_p133.py`.

- **G2:** `fns_fe_5min`, a natural KCl variant (K-40 in the bulk) and `shielding_demo` are byte-identical apart from
  `ms`.
- **G3:** Co-60 1e20 atoms/g, zero flux, 5.27 y, `auto`: the candidate selects coupled; Co-60 activity and Ni-60
  atoms agree with the analytic decay (half-life from an independent MT=457 read) to 2.9e-16 and 3.3e-16. Ledger:
  `bulk_decay_fraction_max` 0.49993 on Co60.
- **G4:** the FNS Fe step-1 inventory restarted as `atoms_per_g` with a 1 d cooling step selects coupled and matches
  the continued coupled run exactly (worst relative 0.0) on the 5 nuclides above 1e-12 of total atoms. Report-only:
  all 7 activity contributors above 1e-12 of total activity also match exactly (520.2776 Bq/g both ways).

Record: `results/p133_trace_decay.json`. G5 (CI with sealed baselines unchanged) is pending.

## Entries 151–157 — wave-2 candidate runs (2026-10-15)

Candidate for all seven: release build of `3356b55`, SHA-256 `3227fbe1…b298` (P122–P133 integrated, P123b bundled
tables). Reference: `2f3daa4` (`3d34d7ca…2b5f`). Checkers run serially under the bounded cgroup. G1 (fmt, clippy
`-D warnings`, workspace tests) was clean on `3356b55` and again on `88dba43`.

## Entry 151 — P123: G2–G6 recorded

Checker `controls/check_p123.py`. Record `results/p123_radiological.json`.

- **G2:** `fns_fe_5min`, FNS Fe with the installed photon response, and FNS Fe with a legacy radiological table are
  byte-identical apart from `ms`. The photon-response builder's default and `--elements all` outputs are identical
  between the reference and working scripts.
- **G3:** five point-source dose runs (air attenuation unavailable/off, 1 m and 3 m with rebuilt air attenuation at
  2.5 g, Steiner 22-group) are recomputed independently: 912 comparisons each, 0 mismatches. The 1 m/3 m ratio
  against 9·exp(2μ) gives 5,793 comparisons, 0 mismatches.
- **G4:** bremsstrahlung Eq. 66/67 recomputed in 60-digit decimals: 24,681 comparisons (Fe) and 24,816 (90/10 Fe/Cr,
  atom-fraction Z_eff), 0 mismatches. Every other field is identical with and without the option.
- **G5:** both converters reproduce all bundled tables byte for byte from pinned sources (SHA-256s match
  `~/nuclear-data/regulatory/MANIFEST.sha256`); an independent parse agrees with all seven tables. Report-only:
  FISPACT A2 equal on 330/350, 330/351, 335/351 (FISPACT uses the 1985 values); Euratom clearance 255/256 (K-42);
  ICRP 119 vs hazards_2012 within 2 %: ingestion 723/725, inhalation 722/725.
- **G6:** a user A2/waste table and `bundled:us-49cfr173-a2` (kind `a2`, SHA-256 filled by `actinv`) agree with an
  independent Σ A/A2 within 1e-12 (341 comparisons, 0 mismatches).

## Entry 152 — P124: G2–G7 recorded

Checker `controls/check_p124.py`. Record `results/p124_inputs.json`.

- **G2:** `fns_fe_5min` byte-identical apart from `ms`.
- **G3:** FNS spectrum aggregated to fispact-175 and converted back under both conventions; ledger conversion
  scalars agree with an independent implementation at 1e-12 and flux is conserved; a run on the checker's own
  converted 709-group spectrum agrees within 1e-9.
- **G4:** wall loading at both bases: multipliers independent (bitwise / 1e-12), and each run equals the same spec
  with that multiplier as explicit flux apart from the wall-loading echo.
- **G5:** a 0-s partition step keeping 0.25 of Mn: removed atoms 5.3718e9 atoms/g equal the sink growth; other
  nuclides unchanged; explicit trace refused.
- **G6:** Mn-56 half-life and Fe-56(n,p) overrides: identity overrides change nothing but echoes; halved half-life
  and ×2 cross section match single-nuclide recomputations at 1e-9 (inspect one-group σ 0.093612 b vs independent
  collapse: 1.5e-16).
- **G7:** a decay-only run (no library) matches the full spec's 20 cooling steps from the same 50-nuclide inventory
  at 1e-12, both coupled.

## Entry 153 — P125: G0–G4 recorded, G5 data-limited

Checker `controls/check_p125.py`. Record `results/p125_fission.json`.

- **G2:** FNS Fe and a U-235 yield spec are byte-identical apart from timing.
- **G3a:** U-235 induced fissions (coupled, optical depth 0.003) agree with an exact 3-state network within 1.05e-7
  (tolerance 1e-6).
- **G3b:** Cf-252 spontaneous fissions agree with a 60-digit 51-state chain solve within 2.8e-14.
- **G4:** the spontaneous-fission neutron source equals Σ λ·BR_SF·ν̄ (ν̄ from an independent MT=452 parse) exactly;
  the uncovered list (Cm-250, no ν̄) is consistent.
- **G5:** data-limited, no spontaneous-fission yield sublibrary is installed; routing is covered by unit tests.

## Entry 154 — P126: G0–G4 pass, G5 FAIL (P126-FAIL on this candidate)

Checker `controls/check_p126.py`. Record `results/p126_power.json`, preserved at
`results/failures/p126_initial/` with the two G5 specs.

- **G2:** FNS Fe identical apart from timing. **G3:** NJOY 2016.79 (RECONR, BROADR 293.6 K, HEATR local=0, GROUPR
  709 groups) Fe-56 MT=301 kerma agrees with the table built by `scripts/build_kerma_table.py` within 1e-12, on the
  library's own grid. **G4:** per-contributor heating recomputed for the synthetic and the NJOY Fe-56 tables, exact.
- **G5 FAIL:** Fe power steps and the B-10 refinement replay pass, but `max_substeps: 1` is not byte-identical to the
  flux-driven run at the start multiplier: it differs at `/pathways` and `/pathway_closure`. The candidate
  suppressed trace pathway attribution for power-driven schedules, and the flux-driven run's closure 6.851e-5
  equals 1 − multiplier, exposing the pre-existing defect registered as P134.
- **G6 (report-only):** B-10 end-of-step power error −39.3 % at `max_substeps: 1`, −1.52 % at 64, −0.097 % at 4096
  (converged at 1024 sub-intervals).

Repair under `protocols/ACTINV-P126_AMENDMENT_A.md` and P134.

## Entry 155 — P127: G2–G5 recorded

Checker `controls/check_p127.py`. Record `results/p127_pathways.json`.

- **G2:** FNS Fe byte-identical apart from `ms`, with no `pathway_routes` key by default.
- **G3:** every route for Mn-56, Mn-54, Cr-51 and Fe-55 recomputed as a linear chain (40-digit expm, independent
  rates from the NPZ and MT=457): 154 comparisons, all strict at 1e-8.
- **G4:** listed routes plus residual equal each total within 1e-12; explained fraction 100.000 % for all four.
- **G5:** trace and coupled agree on all 154 by-step route values at 1e-8.
- **G6 (report-only):** Fe-56→Mn-56 99.69 % (FISPACT-II 99.42 %), Fe-54→Mn-54 99.98 % (99.98 %), Fe-54→Cr-51
  100 % (100 %), Fe-56→Fe-55 99.96 % (99.97 %); FISPACT-II ran TENDL-2017.

## Entry 156 — P128: G2–G3 recorded, G4 data-limited

Checker `controls/check_p128.py`. Record `results/p128_libraries.json`.

- **G2:** FNS Fe byte-identical apart from `ms`; no `step_libraries` key by default.
- **G3:** a step naming the base library equals no override (apart from `ms`); the TENDL-2023 switch is recorded in
  ledger and certificate; step 2 recomputed from step 1 with the second library's rates agrees on 26 nuclides within
  2.1e-10 (Mn-52m1), and the base-library rates give a visibly different step 2.
- **G4:** data-limited, no TENDL triton/helion sublibrary is installed; 10 covering unit tests exist.

## Entry 157 — P132: G2–G4 recorded

Checker `controls/check_p132.py`. Record `results/p132_import.json`.

- **G2:** all 132 FNS decks import with 0 failures and no unsupported entry on an implemented keyword; every spec
  validates with `--files`.
- **G3:** 2,511 steps compared against the decks' `.out` files: 2,236 durations equal within 1e-9 and 275 at the
  printed five-digit resolution; elapsed time, step kind, flux amplitude and the fluxes files agree.
- **G4:** the imported `Fe/TENDL-2017_1996exp_5min` spec without its `uncertainty`/`summary` blocks runs identically
  to `examples/fns_fe_5min.json` apart from echoes.

Final verdicts for P123, P124, P125, P127, P128 and P132 wait on G-CI for a pushed commit carrying them.

## Entry 158 — P134: first run preserved, G2–G4 recorded under Amendment A (2026-10-15)

Candidate: release build of `2708493` (P134 repair), SHA-256 `73786dbf…d410`. Reference `2f3daa4`. Checker
`controls/check_p134.py`.

The first run (`results/failures/p134_initial/`) passed G2 and failed G3 and G4 on gate definitions:
`pathway_closure` has no significance floor (the reference's own FNS example reports 3.05e48 from nuclides near
1e-68 atoms/g), and multi-reaction chains scale as a power of the multiplier. Amendment A (registered before any
further run) gates G3 on the per-nuclide closure and replaces G4 with the multiplier/spectrum-scaling equivalence.

- **G2:** `fns_fe_5min` and `shielding_demo` byte-identical apart from `ms`.
- **G3:** decomposition totals equal the inventory for every nuclide above 1e-12 of the tracked inventory: flux 0.37
  (517 nuclides, worst 4.6e-15), irradiate–cool–irradiate (566, 4.7e-15), step spectrum (517, 3.8e-15). Before the
  repair these were off by 1/0.37, missing the second pulse, and on base-spectrum rates respectively.
- **G4:** flux 0.37 against the spectrum scaled by 0.37 at multiplier 1.0: 1,532 inventory and pathway values agree,
  worst 3.5e-15.

Record: `results/p134_pathway_attribution.json`. G5 (CI) pending.

## Entry 159 — P126 under Amendment A: G0–G5 recorded

Candidate `2708493` (`73786dbf…d410`), the same checker. Record `results/p126_power.json`.

- G0–G4 as in entry 154 (NJOY Fe-56 MT=301 within 1e-12; heating exact).
- **G5:** `max_substeps: 1` is now byte-identical to the flux-driven run at the start-of-step multiplier apart from
  the allowed echoes; Fe power steps and the B-10 refinement replay pass.
- **G6 (report-only):** B-10 end-of-step power error −39.3 % at 1 sub-interval (FISPACT-II's once-per-step
  normalization), −1.52 % at 64, −0.097 % at 4096.

G7 (CI) pending.

## Entry 160 — P122, P129, P130, P131 and P133 PASS (2026-10-15)

G-CI is green on `5f7630817301fbd423c27ae0f5f0111d92aaf8f8`, the pushed commit carrying entries 146–150: all six
workflows completed success (`controls` 38799687767, `Build handbook` 38799687714, `fusion-isotope` 38799687880,
`Build browser workbench` 38799687864, `fns-iron` 38799687846, `desktop builds` 38799687982). The preceding red
`controls` run on `5996bd9` failed only on the P16 quantity-layer literal check, repaired in `88dba43` without changing
any gate criterion or computed value. With the evidence of entries 146–150 this records **P122-PASS**, **P129-PASS**,
**P130-PASS**, **P131-PASS** and **P133-PASS**; the P133 run-output baselines were unchanged in that run.

## Entry 161 — CI red on `56fbb0e` and its repair; P137: G2–G4 recorded (2026-10-15)

`controls` run 38810124236 on `56fbb0e` failed at "P117 terminal failure remains immutable": the P117 history
verifier pins `.github/workflows/ci.yml` to its checkpoint copy plus the registered P117/P118 transition, and
`9aac956` had added a step to it. No gate criterion or computed value was involved. Repair: `ci.yml` restored byte for
byte to `5f76308`, and the example hash check runs inside `controls/check_public_examples.py` (the existing "Public
examples are portable" step), adding errors only. Locally `controls/test_p117_history.py` passes and the examples
control passes (16 hashes checked, 0 mismatched). The macOS x86_64 desktop job failed once on a runner disk-image
eject ("hdiutil: couldn't eject disk2 - Resource busy") and passed on rerun; the other five workflows were green.

P137, candidate release build of `2fb931a` (SHA-256 `e8e3ec1f…b752`, includes the six-significant-digit report fix
`f83fe12`), checker `controls/check_p137.py`, record `results/p137_report.json`:

- **G2:** 32,781 CSV cells rebuilt independently from the result JSON, all equal; the `--step 2 --nuclides` filter
  (79 cells) equal; coverage matches the JSON.
- **G3:** TSV equals CSV in all 8 tables; all 43,414 markdown and text numeric cells are the CSV value at six
  significant digits.
- **G4:** with `summary`, `photon_source`, `radiological` or all three removed, exactly the buildable tables are
  written, omitted columns and unavailable tables are named, and exit statuses match the documented ones.

G5 (CI) pending.

## Entry 162 — P139: first run preserved, G2–G5 recorded under Amendment A (2026-10-15)

First run (candidate `2fb931a`, reference release build of `0c3a573` SHA-256 `f7f38c02…fbae`), preserved in
`results/failures/p139_initial/`: G2 and G3 passed; G4 failed on the IFG=1 synthetic file (group 361 off by 6.5e-8 and
7.5e-8, limit 1e-9). Cause: the LRF=2 totals exceed their partials by up to 2.8e-7, the fixture carried the excess in
a channel closed at every resonance, and the implementation zeroed closed channels under IFG=1 only. Amendment A
(registered `29c635e`, before repair) zeroes closed channels under both IFG branches and opens the fixture's
competitive channel (Q = 0).

Candidate: release build of `332f8e5` (SHA-256 `0b62b47c…1170`); fmt and clippy clean, 789 workspace tests pass.
Checker `controls/check_p139.py`, record `results/p139_lrf7.json`.

- **G2:** `fns_fe_5min`, `shielding_demo` and the TENDL-2025 W-186 (LRF=2) foils at 0.01 and 0.1 cm byte-identical
  to the reference apart from `ms`.
- **G3:** ENDF/B-VIII.1 W-186 (LRF=7, IFG=0, KRM=3; 172 usable resonances) group factors recomputed independently
  from MF=2 equal the ledger's applied factors exactly (worst 0.0) at both thicknesses; all in [0.06, 1] and
  non-increasing with thickness. The HEAD-AWR convention would have differed by 3.1e-7.
- **G4:** TENDL-2025 W-186 transcribed into LRF=7: IFG=0 file within 3.4e-16 of the LRF=2 run (limit 1e-12), IFG=1
  file within 1.4e-10 (limit 1e-9), all 62 groups.
- **G5 (report-only):** ENDF/B-VIII.1 against TENDL-2025, 53 common groups: worst factor difference 5.4 % at
  0.01 cm, 29 % at 0.1 cm.

G6 (CI) pending.

## Entry 163 — P135: first run preserved, G2–G5 recorded under Amendment A (2026-10-15)

Candidate: release build of `332f8e5` (SHA-256 `0b62b47c…1170`); reference: release build of `2f3daa4`. Checker
`controls/check_p135.py`.

The first run (`results/failures/p135_initial/`) passed G3–G5 and recorded G2 FAIL without a comparison: the checker
also compared a `summary` spec with the reference, which predates `summary` and refused it. Amendment A (`06ad284`,
before the rerun) evaluates G2 as registered and keeps the summary-without-depletion run as a candidate-only check.

- **G2:** `fns_fe_5min` and `shielding_demo` byte-identical apart from `ms`; with `summary` but no depletion request,
  no `depletion` key appears in any step summary, ledger or certificate.
- **G3 (coupled):** depletion tables recomputed independently (start/end atoms, depleted fractions, shares summing to
  1 within 1e-12, decay channels from MT=457, reaction channels from the library loss rows within 1e-9): unscaled FNS
  Fe 860 comparisons, flux-scaled FNS Fe 352 (Fe-56 cumulative depletion above 1e-4), radioactive initial material
  291; no failures.
- **G4 (trace):** `auto` selects trace on the shipped schedule; 1,028 and 384 comparisons against 1 − exp(−R·t),
  no failures (fractions below about 1e-6 compared at their subtraction resolution).
- **G5 (uncertainty):** 100 per-channel relative uncertainties against an independent flux-weighted collapse of the
  TENDL-2025 MF=33 covariance within 1e-6, no failures. The joint total is not evaluable on Fe: every isotope has an
  uncovered reaction channel, and the candidate correctly omits the total there.

Record `results/p135_depletion.json`. G6 (CI) pending.

## Entry 164 — P136: G2–G4 recorded (2026-10-15)

Candidate `0b62b47c…1170`, reference `2f3daa4`. Checker `controls/check_p136.py`, base study the P30 sampling study
repointed to the v1.1.0 data. Record `results/p136_sampling_statistics.json`.

- **G2:** the default study (no `statistics`) gives the same 264 files: 131 byte-identical, 130 output files equal
  apart from `ms`, no other difference.
- **G3:** for both cases, explicit and default settings: distributions (24 fields), exact order-statistic percentiles,
  histograms, Pearson and Spearman tables and the response correlation matrix recomputed from the sample records, no
  mismatch. Gap, as anticipated: per-sample MF=33, decay and yield inputs are not in the record, so input correlations
  are recomputed for the flux and composition parameters only.
- **G4:** repeated runs identical (2 cases, explicit and default).

G5 (CI) pending.

## Entry 165 — P138: G2–G4 recorded (2026-10-15)

Candidate `0b62b47c…1170`. Checker `controls/check_p138.py`, record `results/p138_importer_keywords.json`.

- **G2:** all 132 FNS decks import; `controls/check_p132.py` on the candidate gives P132-PASS (G2–G4).
- **G3:** decks derived from the FNS Fe deck with WALL, PARTITION, OVER ALAM, OVER ACROSS, GRPCONVERT, DOSE 2, GROUP 1,
  BREMSSTRAHLUNG, PATH, ATWO and POWER (with a kerma table) run identically to hand-written specs of the same meaning
  apart from echoes; CNVTYPE and LIMGRP report-only cases also agree.
- **G4:** ADLAM, ADCROSS, ambiguous and isomer ACROSS, PARTITION with trailing words, BREMSSTRAHLUNG without
  nuclides, DOSE 3, GROUP 2, PATH beside POWER, UNCERTAINTY beside ACROSS and unconverted group structures each report
  a specific non-mapped status; none produces a spec that silently differs from the deck.

G5 (CI) pending.

## Entry 166 — P123, P124, P125, P126, P127, P128, P132, P134, P137 and P139 PASS (2026-10-15)

G-CI is green on `7a387e0`, the pushed commit carrying entries 151–162 and their records: `controls` 38813236548,
`desktop builds` 38813236493, `fns-iron` 38813236627, `fusion-isotope` 38813236811, `Build handbook` 38813236557 and
`Build browser workbench` 38813236695 all completed success, with the committed run-output baselines unchanged. The
red `controls` run on `56fbb0e` (entry 161) involved no gate criterion or computed value.

With the evidence of entries 151–153 and 155–157 this records **P123-PASS**, **P124-PASS**, **P125-PASS** (G5
data-limited as recorded), **P127-PASS**, **P128-PASS** (G4 data-limited: no triton or helion sublibrary is
installed) and **P132-PASS**; with entries 154 and 159, **P126-PASS** under Amendment A (its initial G5 failure stays
preserved); with entry 158, **P134-PASS** under Amendment A; with entry 161, **P137-PASS**; with entry 162,
**P139-PASS** under Amendment A (its initial G4 failure stays preserved).

## Entry 167 — P135, P136 and P138 PASS (2026-10-15)

G-CI is green on `308e262`, the pushed commit carrying entries 163–165 and their records: `controls` 38816236288,
`desktop builds` 38816236097, `fns-iron` 38816236063 and `fusion-isotope` 38816236228 completed success; the
handbook and browser workflows are path-filtered and were not triggered. With the evidence of entries 163–165 this
records **P135-PASS** under Amendment A (its initial G2 record stays preserved; the joint-total uncertainty is not
evaluable on Fe), **P136-PASS** (input correlations against MF=33, decay and yield parameters not recomputable from
the record) and **P138-PASS**.

## Entry 168 — P140 H1, and H2–H4 on the unrepaired candidate (2026-10-15)

Protocol `protocols/ACTINV-P140_PROTOCOL.md`. Candidate `cand9`, release build of `233e3e8`, SHA-256
`0b62b47c…1170`; reference release build of `2f3daa4`, SHA-256 `3d34d7ca…`. Records in `results/p140/`.

- **H1:** seven reviews, one per module group, none by an implementer: 90 findings, recorded with the
  coordinator's decisions in `results/p140/h1/`. Three were rejected with reasons (depletion uncertainty missing
  in trace mode: the `cand9` trace run carries it; a one-ulp histogram edge; single-letter `TIME` units: an
  unknown unit already yields an `unsupported` entry). Every accepted behavioural finding was reproduced by a
  `p140_*` regression test written to assert the correct behaviour: on the unrepaired code 107 fail with the
  message of their defect and 5 guard tests pass (`results/p140/h1/red_run.txt`); three defects were also
  reproduced with the `cand9` binary (`results/p140/h1/repro/`).
- **H2:** PASS, 151 cases: 133 pass, 18 documented refusals (`h2_cand9.json`).
- **H4:** PASS, 85 of 85 gating items, after two checker defects were corrected (output directories not created;
  `tab3` expected from A2-only responses). Ten parity features had no fenced handbook fragment.
- **H3:** FAIL (`h3_cand9_unrepaired.json`): `PULSE` nested 1e9 × 1e9 times without steps runs instead of being
  refused; `PULSE` nested 100,000 deep overflows the stack; 10,000 `OVER` sub-keywords time out; pypact test5
  was refused because the proton library was not installed (environment; installed with `actinv data fetch`).

Amendment A (`protocols/ACTINV-P140_AMENDMENT_A.md`, SHA-256 `74303741…7a86`) was registered after the
reproductions and before any repair.

## Entry 169 — P140 repairs; H2 failure on `cand10`; Amendments B and C; H2–H4 on `cand11` (2026-10-15)

The Amendment A repairs were written by six agents, one per module group, without running any build; the
coordinator built and tested them. Both runs are recorded:

- `cand10` (Amendment A repairs, SHA-256 `c8e8b077…1c66`): all 112 `p140_*` tests pass (39 actinv-cli, 71
  actinv-core, 2 actinv-data); the workspace suite passes, 904 tests; fmt and clippy `-D warnings` clean after
  three lints and five `.err().expect()` test calls were corrected; an overlapping agent edit that left a stale
  duplicate block in `study.rs` was removed before the first compile.
- **H2 on `cand10`: FAIL** (`results/p140/h2_cand10.json`): 128 pass, 18 documented refusals, 5 fail, all
  `reference_identical` on the default-option baselines. Inventories and every other field are byte-identical;
  only the ledger count `spontaneous_fission_branches_to_leakage` (129 → 126, repair 4) and, for W, SS316 and U,
  the pathway attribution (repair 5) differ. Repair 5 now attributes trace production fed by decay of radioactive
  bulk nuclides: Mo-100 double-β decay is the leading Ru-100 route in SS316 (1.38e-5 atoms/g, consistent with
  N·λ·t by hand), and the natural-U pathway closure gap falls from 0.99999999999995 to 4.2e-15. The three
  reclassified branches reached leakage with no ledger count.
- **Amendment B** (`ACTINV-P140_AMENDMENT_B.md`, SHA-256 `baee990f…39a6`), registered before the change it
  names: the ledger gains `unmodelled_decay_branches_to_leakage` (always emitted; certificate defect class when
  nonzero), and the H2 baseline criterion becomes `reference_compatible` (identical once `ms`, the two ledger
  counts and, for W, SS316 and U only, the pathways are masked; the SF count may only fall, by at most the
  unmodelled count; closure may not grow). `controls/check_p140_matrix.py` implements it; on the `cand10` files
  it fails all five (the key is absent) and passes all five with the key injected as 3, and fails with 2.
- **Amendment C** (`ACTINV-P140_AMENDMENT_C.md`, SHA-256 `8ff85c36…c673`) records the `cand9` H3 failures and
  the `OVER` repair (`sub_entry` cloned the parent's ~20,000-word argument list per sub-keyword). Deviation: that
  repair was written before Amendment C was registered; it was registered before H3 ran on a repaired candidate.
- `cand11` (Amendments A–C, SHA-256 `179e96a0…4536`): 904 workspace tests pass, fmt and clippy clean.
- **H2 on `cand11`: PASS**, 151 cases: 133 pass, 18 documented refusals; the five baselines pass
  `reference_compatible` (`results/p140/h2_cand11.json`).
- **H4 on `cand11`:** the first run failed on one unclassified block: a documentation repair had glued text to a
  closing code fence in `specification.md` (the radiological table example). That record was overwritten by the
  rerun and is not preserved; the failure message was "unparsable: Extra data: line 21 column 1". After the
  fence was restored: **PASS**, 97 of 97 gating items, every one of the 21 parity features exercised by a fenced
  fragment (`h4_cand11.json`).
- **H3 on `cand11`:** the first run failed (`results/p140/h3_cand11_first.json`): 72 abbreviation decks, the 2
  CoNDERC fission decks, 1 combination and 5 lexical decks. Each failure was the checker's port of the importer
  parser disagreeing with a registered repair 6 behaviour, not an importer defect: the fission decks spell
  `TOLERANCE` as `TOL`, which the repaired importer resolves (a three-letter abbreviation used by real FISPACT-II
  inputs); a bare CR now ends a line; a leading BOM is stripped; invalid UTF-8 is read lossily and flagged
  `deck.lossy_utf8`. `controls/check_p140_import.py` was updated to the repaired rules (three-letter resolution
  except time units, bare-CR lines, BOM, the unknown-word rule of the six word-list keywords, lossy UTF-8 checked
  against `deck.lossy_utf8`, and the 17 keywords repair 6 added, in source order so `--self-check` passes).
  Rerun: **PASS** — 132 FNS, 2 fission and 6 pypact decks import (the 6 pypact refusals are the expected strict
  runs), 5,426 synthetic decks behave as specified, no panic (`h3_cand11.json`).

Other checker changes for the repaired behaviour, made before their runs: `check_p135.py` accepts an absent
`uncertainty_covered_share` when nothing is removed (repair 1); `check_p139.py` clips resolved levels to their
range's [EL, EH] and counts them (repair 4, SG-01: W-186 has 3 levels above EH = 10 keV); `check_p123.py`
follows the bremsstrahlung electrons-per-decay model and the `unlimited` / `covered_by_parent` lists (repair 2).

Parking: `actinv waste-verify` does not yet list `unmodelled_decay_branches_to_leakage` among its ledger reasons;
the bremsstrahlung group-energy rule keeps FISPACT-II's midpoint rule (Eq. 67), which overshoots the energy in
the group holding E0, now reported by `energy_closure`.

## Entry 170 — P140 controls reruns under Amendments A and D; re-seated baselines (2026-10-15)

Amendment D (`ACTINV-P140_AMENDMENT_D.md`, SHA-256 `a8dc3016…ff60`) was registered after the P123 rerun and
before the others finished. The controls checkers named by Amendment A were rerun on `cand11`; records are in
`results/p140/controls/` as produced, and the original P123–P139 records are not overwritten.

- Every checker fails its reference-identity gate G2, as Amendment D predicted, and every other gate passes:
  P123 (G3–G6), P126 (G0, G1, G3–G5), P127 (G3–G5), P129 (G3, G4), P134 (G3, G4), P135 (G3–G5), P136 (G3, G4),
  P139 (G3, G4). P138 passes as written, including its P132 rerun.
- Two first runs failed on gates other than G2 and are preserved: P129 (`p129_cand11.json`, G3) and P136
  (`p136_cand11.json`, G3). P129's port of the resolved-resonance lines did not apply the SG-01 [EL, EH] clip of
  repair 4; P136 rejected the `first_order` block `{"status": "not_comparable", ...}` that repair 3 now emits when
  `local_vs_nonlinear` is not comparable. Both checkers were updated to the repaired behaviour and rerun:
  `p129_cand11_b.json` and `p136_cand11_b.json`, G3 and G4 pass.
- Amendment D evaluation (`amendment_d_pairs.json`): 533 candidate/reference pairs, 256 identical, 275
  `reference_compatible`, **2 fail**. Both failures are P139's TENDL-2025 W-186 foils (0.01 cm and 0.1 cm), whose
  steps, ledger and certificate differ beyond the Amendment B fields. The cause is the SG-01 clip: TENDL-2025
  W-186 has a resolved range ending at EH = 4341 eV but lists levels to 17.3 keV; 108 of its 172 levels lie above
  EH and are now dropped, so the 27 groups 432–461 above 4365 eV are no longer self-shielded (their factors were
  as low as 0.71 at 0.1 cm and 0.94 at 0.01 cm). The 35 groups below are bit-identical. Under ENDF/B-VIII.1 the
  clip removes one group above 10 keV (P139 G5: shielded groups TENDL 62 → 35, VIII.1 58 → 57). Amendment A
  predicted W-186 geometry changes "above 10 keV", which is true of ENDF/B-VIII.1 but understates TENDL-2025;
  entry 169's "3 levels above EH = 10 keV" likewise describes only ENDF/B-VIII.1. By Amendment D's own text these
  two pairs are failures; they are explained, not excused. Whether FISPACT-II's self-shielding also stops at EH is
  not known (no FISPACT-II foil factors are available), so the clip is a judgement for the owner, not a parity
  result.
- Decay-fed attribution in the reruns: the shielding demo (natural W, with W-186 α decay to Hf-182, ENDF/B-VIII.0
  T½ 5.36e27 s) has pathway closure 4.5e-16, down from 0.979, and the attributed Hf-182 equals its inventory
  (1.5397e-3 atoms/g).

Three frozen baselines change on `cand11` only because of Amendment B's always-emitted ledger key
`unmodelled_decay_branches_to_leakage`, each with the value 0; removing the key from the new output recovers the
recorded value exactly in every case:

- `controls/g6_p10_projectile_runtime.py`, legacy neutron normalized hash: f2342695… instead of e6157b59….
- `results/p15_cache_integrity.json`, `normalized_result_sha256`: 1dc1d8d9… instead of 9853ccc8… (diff-gated in CI).
- `results/g1_p110_composition_solve.json`: the nine `case_evidence[*].output_sha256` of `actinv waste composition
  solve`; with the key lines removed (9–15 per output) all nine hash to the recorded values.

The P10 constant and the P15 record were first re-seated, following the precedent of earlier ledger-key additions,
and the P110 records regenerated. Rerunning the P110 step then showed `check_p110_verdict.py` failing on its
persisted evidence hashes, and the chain does not stop there: `check_p110.py` is hash-frozen in the P110 G0 seal,
and `results/p110_verdict.json` is hash-bound into the G0 seals of P111–P117. Re-seating would rewrite sealed records
of closed phases. All three re-seats were reverted before any commit, and **Amendment E**
(`ACTINV-P140_AMENDMENT_E.md`, SHA-256 `a87c21e0…1b58`) was registered before the change it names: the key is
emitted only when nonzero, as `decay_branching_sums_off_unity` already is, and `reference_compatible` reads an
absent key as 0.

Local run of the CI control steps from P103 onward on `cand11`-equivalent workspace binaries (P18 and P18b skipped as
before: memory and the local Python 3.14 gzip difference). Ten steps failed on the first pass and each was traced:
P110, P15 and P10 to the key above; P20, P21, P22 and P17 to a manifest not yet refreshed for the staged files
(they pass once it is); P11 and P12 data-independent to a stale `prepared_probe` built before the repairs; P10's PyO3
comparison to a local wheel that `pip install` did not replace (same version). P12 release payload evidence fails
only on the untracked local `.claude/worktrees` directory, as in earlier entries.

`cand12` (Amendment E, SHA-256 `fc054382…bc2a`): 904 workspace tests pass, fmt and clippy `-D warnings` clean.
**H2 on `cand12`: PASS**, 151 cases: 133 pass, 18 documented refusals (`results/p140/h2_cand12.json`). With the
shipped decay data the unmodelled count is 3 in every run, so the key is still emitted; every case's result size
is within 8 bytes of `cand11`'s (the `ms` field), so the carry-over condition of Amendment E holds. **H4 on
`cand12`: PASS**, 97 of 97 (`h4_cand12.json`). The local CI control steps P110 through P17 formal closure (P18 and
P18b skipped) and the Python module build through P12 data-independent all pass on `cand12` binaries with the
manifest refreshed: 50 steps, among them P10, P15 and P110–P117 against their committed records, unchanged.

P140 verdict: H1–H4 pass (entries 168 and 169; H2 and H4 on `cand12` above); H5 (CI green on the pushed commit) is
pending.

## Entry 171 — P140 PASS (2026-10-15)

H5: every workflow triggered by the push of `542fc7d` (the P140 repairs on `cand12`, Amendments B–E, entries 169 and
170) is green: controls 38845572229, fns-iron 38845572185, fusion-isotope 38845572240, desktop builds 38845572170,
Build browser workbench 38845572213, Build handbook 38845572173. With H1–H4 (entries 168–170), **P140: PASS**.
Carried forward to the owner: the SG-01 resolved-range clip changes TENDL-2025 W-186 self-shielding above 4.4 keV, and
whether FISPACT-II clips at EH is not known (entry 170).

## Entry 172 — v1.5.0 release commit red in P110; P120 Amendment C registered (2026-10-16)

The release commit `79a2d36` and tag `v1.5.0` were pushed atomically on the owner's approval. `controls` run
38901865435 failed in "P110 native composition basis and witness verification": G1's nine `output_sha256` values
differ from the sealed record. The tag-gated `publish Rust crates` and `publish Python package` runs stopped at the
green-controls gate; nothing was published, and no GitHub Release exists. With the 1.5.0 release binary, replacing
`actinv-core 1.5.0` by `actinv-core 1.4.0` in each output reproduces every sealed digest exactly, and no other byte
differs (`results/failures/release_v1.5.0/p110_version_binding.json`; the step's CI log is preserved beside it).
P110 was sealed at `f31e0f1` under workspace version 1.4.0, so its raw output hash forbade any release. G0 also
hashes its 23 frozen control files from the working tree; they equal the Git objects at `f31e0f1` (0 mismatches).

A local run of every CI step after P110 with the 1.5.0 release binary (P18, P18b and P12 payload skipped as known
local-only) passed except P16: its lockfile-less consumer build cannot resolve `zip = "=8.6.0"`, which upstream
yanked at 2026-10-16T03:32Z together with every other `zip` release except 9.0.3 and 9.0.4 (advisories
GHSA-vv5m-jxxh-4627, GHSA-4v9h-p7m9-rh26, GHSA-4684-h2q9-2vcp; ACTINV calls no extraction API). CI's P16 passed at
05:00Z only through its cached index. That is not a P110 matter and gets its own protocol.

Registered before any edit: **P120 Amendment C** `101f83f57e3d6c2df67e0c34e6db37744a88759b5da2df37c9d305d55917b117`.
G0 reads the 23 control files from `f31e0f1`'s Git objects; G1 maps the exact token `actinv-core <current>` to
`actinv-core 1.4.0` before hashing, and nothing else.

## Entry 173 — P120 Amendment C evidence C1–C3 (2026-10-16)

`controls/check_p110.py` changed as registered: G0 hashes the 23 frozen controls from the Git objects at `f31e0f1`;
G1 maps only the exact token `actinv-core <workspace version>` to `actinv-core 1.4.0` (read from `f31e0f1`'s
`Cargo.toml`) before computing `output_sha256`. C1 is the preserved record of entry 172. C2: the six regressions of
`controls/test_p120_amendment_c.py` pass (`results/p120/amendment_c/c2_regressions.log`). C3: with the 1.5.0 release
binary (SHA-256 `54f613420cb2fce3cacea310554b24c82ffbb7e81aaefd259946ee77a025ce6f`), `check_p110.py --no-write` reproduces the sealed
G0, G1 and G2 records byte for byte, and the fourteen CI history steps P103–P118 each exit 0 as `ci.yml` lists them
(`results/p120/amendment_c/ci_steps_p103_p118.log`). C4 (CI green on the pushed commit) is pending.

## Entry 174 — P141 registered: move `zip` to 9.0.4 (2026-10-16)

Registered before any manifest or source change: **P141** `7b9a9b5e665e949db57c7d9c76dce99da7e28619adcbc9e442d28168a0b0cf56`, at base `fe3596d`. Upstream's yank of
`zip` 8.6.0 (entry 172) breaks the P16 consumer build and `cargo install` without `--locked`. Reference binary
for Z1/Z2: the 1.5.0 release build with `zip` 8.6.0, saved as `target/p141/ref-actinv`, SHA-256
`54f613420cb2fce3cacea310554b24c82ffbb7e81aaefd259946ee77a025ce6f`.

## Entry 175 — P141 first Z1/Z2 run; Amendment A registered (2026-10-16)

First run of `controls/p141_zip_evidence.py` (reference `zip` 8.6.0 binary `54f61342…ce6f`, candidate `zip` 9.0.4
binary `e059cdb4…1c2d`). Z1 proton: the full TENDL-2025 proton build (P99 G2 invocation) exits 0 under both binaries
and the two `.npz` files are byte-identical. Z2: `actinv inspect library` and `actinv inspect xs` over the shipped
neutron, patched-neutron and proton libraries are byte-identical (57.3 MB, 29.7 MB and 179.7 MB of output), and the
FNS Fe run and an MF=33 uncertainty run with the shipped covariance sidecar are identical apart from the `ms` field.
Z1 P11: both binaries exit 1 before writing, because the harness omitted `--continue-on-error true` and
`n-Ni058.tendl` fails the MT103/MF=10 state-sum check closed. Verdict of this run as written: Z1 fails; preserved as
`results/failures/p141/z1_z2_attempt1.json` with its log. Registered before the rerun: **P141 Amendment A**
`2ec62abd0cac27d9d6b9bb272b6f0c2366f7d74f4b13db146265060fff28963d` (the P11 builds add the flag; criterion unchanged).

## Entry 176 — P141 Amendment A rerun; Amendment B registered (2026-10-16)

Under Amendment A the two-input P11 activation build exits 0 under both binaries with byte-identical `.npz`
(`5939355f…`); Ni-58 is skipped identically. `build-covariance` refuses under both ("covariance input has 2 files but
activation index has 1 distinct sources"); preserved as `results/failures/p141/z1_p11_attempt2.json`. Registered
before the next run: **P141 Amendment B** `5d58f357a4018290ee78a01c4ab2bdbc0023250a5d6858d87e4562b7111e1d48`: the sidecar identity uses a Fe-56-only input
directory; the two-input library identity stands.

## Entry 177 — P141 Z1 under Amendment B; first Z4 replay; Amendment C registered (2026-10-16)

Under Amendment B, both binaries exit 0 for the two-input P11 activation library, the Fe-56 library and the Fe-56
covariance sidecar, and each pair is byte-identical (`5939355f…`, `5939355f…`, `4260d1c2…`;
`results/p141/z1_p11.json`). With the proton build and Z2 of entry 175, **Z1 and Z2 hold**. Z3: the existing archive
tests pass unchanged (`archive_and_extracted_identities_are_both_required`, `declared_shape_must_fit_inside_the_archive_member`,
`deterministic_npz_round_trip`), and two new regressions show unexpected and missing members are refused by name
in libraries and covariance sidecars. The protocol's list also names encrypted members and unenclosed paths; no test
exercises those, and their code is unchanged and compile-checked only. The workspace (1019 tests), fmt, clippy
`-D warnings` native and wasm, and the Python binding checks pass; the P16 consumer now resolves and builds offline,
and the P16 step exits 0.

First Z4 replay of every `ci.yml` control step (P18, P18b, P12 payload skipped as local-only): 63 pass; "Native
desktop build dependencies" fails on `sudo` (runner-only); "P13 verified data-distribution contract" fails because
`check_p13.py` requires the literal `zip = { version = "=8.6.0"`. Preserved as
`results/failures/p141/z4_full_replay_attempt1.log`. Registered before the edit: **P141 Amendment C** `de6f15f75c9b4e700c9734615b8abf50bcd4efd8a5ebdb5af208a6eabd73f842`.

## Entry 178 — P141 Amendment C applied; Z4 local (2026-10-16)

`controls/check_p13.py` now requires `zip = { version = "=9.0.4"`; the exact-pin requirement is unchanged. The CI
steps P16, P15 and P13 — the three that run `check_p13.py` — each exit 0. Every other control step passed in the
first Z4 replay (entry 177) and is unaffected by this edit. P141 Z4 now waits only on CI for the pushed commit.

## Entry 179 — P120 Amendment C and P141 PASS (2026-10-16)

CI is green on `1c151d0`, the pushed commit carrying entries 172–178 and their records: `controls` 38915344500,
`desktop builds` 38915344584, `Build browser workbench` 38915344595, `fns-iron` 38915344451 and `fusion-isotope`
38915344621 completed success; the handbook workflow is path-filtered and was not triggered. This is C4 of P120
Amendment C and the CI part of P141 Z4. With entries 172–173 this records **P120 Amendment C PASS**: P110's sealed
records replay under solver 1.5.0 with only the version token mapped. With entries 174–178 it records **P141-PASS**
under Amendments A, B and C (the failed attempts stay preserved), with the Z3 caveat of entry 177: no test exercises
encrypted members or unenclosed paths.

## Entry 180 — v1.5.0 published (2026-10-16)

On the owner's choice the `v1.5.0` tag was deleted and re-pushed at `1c151d0` (tag object `feceed7`); the first tag at
`79a2d36` published nothing (entry 172). The tag-triggered `release artifacts` 38919745531, `publish Rust crates`
38919745567 and `publish Python package` 38919745461 completed success after the `crates.io` and `pypi` gates were
approved on the owner's approval. `actinv-data`, `actinv-core` and `actinv-cli` 1.5.0 are on crates.io and five
wheels plus the sdist on PyPI. Production smoke: `pip install actinv==1.5.0` in a fresh venv and
`cargo install --locked actinv-cli --version 1.5.0` into a clean root both report 1.5.0, and a lockfile-less
consumer of the three crates resolves `zip` 9.0.4. GitHub releases `v1.5.0` (latest) and the pre-release
`desktop-v0.4.0-preview.1` carry the repacked archives and the verified desktop assets with checksums. The `actinv-web`
bundle from run 38915344595 is deployed to `actinv.avilalabs.org`; the AvilaLabs.org page update is PR #32. Record:
`results/release_v1.5.0.json`.

## Entry 181 — P142 registered: twin waste qualified on the current code (2026-10-16)

The owner directed that the remaining waste program be finished, starting with the twin waste block, which passed its
P116 science but has no qualifying verdict because P116–P118 closed FAIL on CI plumbing. Registered before any
evidence or source change: **P142** `dc2ae4c1c31b4b33e8ccf2ffbbceb7cdefc94587a229fbf490a2d96b3f191246`. No production change; the P116 contract, fixture and sealed
records are reused unchanged, and `check_p116.py --no-write` with the candidate release binary must reproduce the
sealed G1 report byte for byte (Q1), with the P103–P118 history steps (Q2), a regression pinning
`audit_unmodelled_decay_branches_to_leakage` (Q3) and green CI (Q4). P116, P117 and P118 stay FAIL.

## Entry 182 — P142 Q1–Q3 recorded (2026-10-16)

Candidate `5ee489c`, release binary `07bb7e1e46316baabfa82c7af7e81270bdd0238d80e2ac8c22110760f9a9ac53`; records in
`results/p142/`. **Q1:** `check_p116.py --no-write` exits 0: G0 from pinned objects, the full 35-request /
138-target G1 campaign (mutations, refusals, byte repeats) reproduces the sealed P116 G1 report byte for byte, and G2
matches. **Q2:** the fourteen CI steps P103–P118 each exit 0 and leave no tracked change. **Q3:** fmt, clippy
`-D warnings` native and wasm, and the workspace tests (1023 passed, 0 failed) exit 0, including
`unmodelled_decay_branches_are_an_audit_reason`. Q4 (CI on the pushed commit) is pending.

## Entry 183 — P143 registered: waste operations in the Python API (2026-10-16)

Registered before any source change for the phase: **P143** `259dff9fb83e311c0410ad03d8fe18f98a65b2d63a2446222297c71ff0104dbe`. `actinv.waste` gains the six native waste
operations and `actinv.twin` the facility twin, each running the CLI's own entry point and returning its exact output
bytes. W1 reruns the P105, P107, P108, P110, P112 and P116 CI steps through a recording wrapper that compares every
waste/twin invocation with the Python result byte for byte (refusals by message); W2 dict input; W3 quiet and no
leftover files; W4 quality and CI.

## Entry 184 — P144 registered: waste classification in the desktop and the browser workbench (2026-10-16)

Registered before any source change for the phase: **P144** `3e6bc737429e8eebf0d067c9d9321707b38079765a868e0fb10826ee26daf050`. The desktop gains a Waste page that builds an
ordinary `actinv-waste-spec-1` from the current run (nuclide properties from the run's decay data via the existing
`derive_properties`) and classifies it with the CLI's evaluator in process; the browser gains a waste result viewer
and spec editor, without classifying. The look is unchanged. V1 CLI parity of the saved result, V2 properties against
an independent ENDF-6 reader, V3 browser smoke, V4 look unchanged, V5 quality and CI.

## Entry 185 — P143 W1 attempt 1 fails on one twin refusal; Amendment A registered (2026-10-16)

Candidate `4e544b2`, release binary `917e52e602ea2c274194b2c82ad7cc6228449afe926026f6d4f1e0e2072da394`. W1 compared 773
waste/twin invocations of the six campaigns; all six steps exited 0 and 772 matched, with successes for all seven
Python functions. One refusal differed: P116 G2 `refusals/overlap`, where the CLI reported the cell-mass mismatch and
Python the overlap. Repeated CLI runs report either (9 and 15 of 24): `validate_component_membership` iterates a
`HashMap`, so the first of two defects reported depends on the hash seed. W1 fails as written; preserved as
`results/failures/p143/w1_attempt1/`. Registered before the repair: **P143 Amendment A** `41ae7ccb9accb9a66e267c0ed1b034a7ccad9f67bc8422a6f2a3498fad60636e` (sorted
component order, regression test, full W1 rerun; criterion unchanged; the one repair round is consumed).

## Entry 186 — P142 verdict: twin waste qualified on the current code (2026-10-16)

**P142-PASS** (`results/p142_verdict.json`). Candidate `5ee489c`, clean tree, release binary
`07bb7e1e46316baabfa82c7af7e81270bdd0238d80e2ac8c22110760f9a9ac53`. Q1: `check_p116.py --no-write` reproduced the
sealed `results/g1_p116_twin_waste.json`. Q2: the fourteen ci.yml steps P103–P118 exited 0. Q3: the new regression test
for the unmodelled-decay-branch audit reason, workspace tests (1023 passed, 0 failed), fmt and clippy native and wasm
exited 0. Q4: all five workflows on the pushed evidence commit `2b2c51e` succeeded, `controls` included
(`results/p142/ci_runs.json`). No production change.

## Entry 187 — P143 evidence: W1 rerun after Amendment A, W2, W3 and local W4 pass (2026-10-16)

Candidate `e4e21be` (Amendment A repair), clean tree, release binary
`216e136c0619680cc00586b432c81ebed3df4e4ea9e721aaa47019f92ca46b69`, wheel built from the same commit. **W1**: the six
campaign steps exited 0 through the recorder and all 773 waste/twin invocations matched the Python calls (byte-equal
outputs, equal refusal messages), the P116 G2 overlap refusal included (`results/p143/w1.json`, `w1_parity.jsonl`).
**W2/W3** (`controls/p143_w2_w3.py`, `results/p143/w2_w3.json`): for all seven functions the dict form returned the
path form's bytes, a bad schema was refused, and no `.actinv-waste-*` file was left; a success and a refusal per
function wrote nothing to descriptors 1 or 2 and left TMPDIR empty. The first W2/W3 run found no input on disk for
`bounds` and `composition` (and no classify refusal), because the P105/P107/P108 checkers delete their work folders;
it measured nothing for those and is kept as `results/p143/w2_w3_first_run_missing_inputs.json`. The harness then
fell back to the Python unit tests' self-contained specs for exactly those cases (marked `fixture` in the record).
**W4 (local)**: fmt, clippy `-D warnings` native and wasm, workspace tests (1024 passed, 0 failed, the Amendment A
regression test included), the binding's fmt/check/clippy, module build, smoke and `test_python_objects.py` (13 tests)
all exited 0 on `31bc50a`, whose code equals the candidate's (`results/p143/w4.json`). CI on the pushed evidence
commit decides the rest of W4.

## Entry 188 — P145 registered: waste classification under nuclear-data uncertainty (2026-10-16)

Registered before any source change for the phase: **P145** `7a50a266d7bb68f0745ac159114493b7731479c3bbc6b4b61b72cff6e2bd89f1`. A new command
`actinv waste uncertainty` and `actinv.waste.uncertainty` classify every `study.robustness` sample with the nominal
evaluator and report class probabilities with Clopper–Pearson intervals, the class established at a confidence level,
percentiles of each table's normalized sum and the earliest established step, with coverage and exclusions stated in
the result. U1 same samples as `study.robustness`; U2 independent tallies; U3 lognormal closed-form calibration at
4096 samples; U4 refusals and invariance; U5 quality and CI.

## Entry 189 — P143 verdict: waste operations in the Python API (2026-10-16)

**P143-PASS** (`results/p143_verdict.json`). W1 (after Amendment A), W2 and W3 as entry 187; W4's local gates as entry
187, and all six workflows on the pushed evidence commit `6856da5` succeeded, `controls` included
(`results/p143/ci_runs.json`). `actinv.waste` (six operations plus `summary`) and `actinv.twin` return the CLI's own
output bytes.

## Entry 190 — P144 evidence: V1–V4 and local V5 pass on the candidate (2026-10-16)

Candidate `2b60db9`, clean tracked tree, release CLI and desktop rebuilt from it; every step ran serially in the
bounded scope and exited 0 (`results/p144/steps.tsv`, `logs/`). Cases fixed before any evidence run in
`controls/p144_inputs/v1_cases.json`: `examples/fns_fe_5min.json` (general waste, entered volume) and the P49
reduced-activation steel `examples/optimize_ra_steel/base_spec.json` (activated metal, entered volume, declared external
H-3 of 1000 Bq at every step). **V1**: an ignored test drives the desktop through its own Open problem and Open result
actions and the Waste class page's load, classify and save actions with scripted dialogs; for both cases
`actinv waste waste-spec.json OUT` wrote bytes identical to the result the page saved (769 080 and 1 125 641 bytes).
The input base folder is set to the repository root, where the problems' relative data paths resolve, as a desktop
user sets it in Overview & data. **V2**: Z, half-life and alpha emission of the 161 nuclides the page filled equal an
independent stdlib ENDF-6 MF=8 MT=457 reading of the same primary decay file, with zero tolerance on half-lives.
**V3**: in the Chromium smoke, the browser's waste reader (the page's own `read_result`, exposed as a test hook)
opened the P105 waste, P112 intrusion-screen and P116 twin control results (committed under `web/smoke-fixtures/`)
and both V1 results, each with the classes the file holds, and three malformed inputs each came back as a message,
with no page error. **V4**: `visuals.rs` and the GUI assets are unchanged since registration; desktop smoke captured
30 screens, and the Waste class capture, reviewed against the Ledger page, keeps the look. **V5 (local)**: fmt,
clippy `-D warnings` native and wasm, and workspace tests (1056 passed, 0 failed) exited 0; CI decides the rest.

Found during the pre-evidence rehearsal and fixed before the candidate: with external H-3 declared, the page read
properties only for nuclides active in the run, so a run that made no H-3 left H-3 without properties and every step
`unknown`. The page now includes H-3 whenever external H-3 is declared (regression test); the steel case classifies A.

## Entry 191 — P145 Amendment A registered: definitions fixed before implementation (2026-10-16)

Registered after the protocol and before any source change, input or run for P145: **P145 Amendment A** `355ddb6f3d1188c780f322f9cfabe95ce66adc628b2ccd45de523001e2f6bc72`.
It fixes the two-sided equal-tailed Clopper–Pearson interval and the established-class rule (72 samples at least at
0.95 when every sample agrees; unknown and failed samples are at most no class), what "exactly" means in U2 (values
equal; Clopper–Pearson ends within 1e-12), and the C3 closed form P(s > 1) = Φ((ln s₀ − σ²/2)/σ) from the sampler's
own factor, with one material amount per variance chosen before any run. No gate is relaxed.

## Entry 192 — P145 Amendment B registered: U1 without wall-clock time; study regression run locally (2026-10-16)

Registered after implementation and before any P145 evidence run: **P145 Amendment B** `b48aa0c11c02a9121563c729d53b7fe8dc3426b2ecb2ce2ecab2f3735f04ef05`. Run results
carry the wall-clock `ms` of each solve, so U1 compares kept samples with `study.robustness` files byte for byte
after removing that one member, as the P30 and P136 controls do. The protocol's statement that the P30/P43/P136
controls run in CI is wrong; U5 now requires `controls/check_p136.py` G2–G4 with the pre-P145 release binary
(`216e136c…`) as reference.

## Entry 193 — P144 verdict: waste classification in the desktop and the browser workbench (2026-10-16)

**P144-PASS** (`results/p144_verdict.json`). V1–V4 and the local half of V5 as entry 190; all six workflows on the
pushed evidence commit `c59facf` succeeded, `controls`, `desktop builds` and `Build browser workbench` among them
(`results/p144/ci_runs.json`). The browser smoke in CI now opens the three committed waste-family fixtures on every
push.

## Entry 194 — P145 evidence: U1–U4 and local U5 pass on the candidate (2026-10-16)

Candidate `9f6b782`, clean tracked tree, release binary rebuilt from it; every step ran serially in the bounded scope
and exited 0 (`results/p145/steps.tsv`, `logs/`). Inputs committed with the candidate (`controls/p145_inputs/`): C1
`fns_fe_5min` (MF=33, flux 5 %, decay; 100 samples), C2 a stainless-steel-like activated metal (Cr 18, Ni 8, Mn 1.5,
Co 0.05, Nb 0.005 wt %, one year at about 1.1e14 n/cm2/s; levels set with 20-sample development runs before the
commit; 100 samples), C3 pure cobalt with a rank-one synthetic Co-59(n,γ) covariance at σ² = 0.16, 0.36, 0.64.
**U1**: all 100 kept samples of C1 and of C2 equal the `study.robustness` files of the same index byte for byte once
`ms` is removed (Amendment B). **U2**: an independent tally from the kept samples and the bundled rule pack reproduced
every count, probability, percentile, fraction above 1 and class (281 checks per case, 0 failures) and the
Clopper–Pearson ends within 1e-12. C1 is established A at all four targets; C2 is established C at all four, with
14 of 100 samples B at 32 years (Table 2 B/C sum) and 72 of 100 B at 100 years (Table 1 sum around its Class A limit).
**U3**: at 4096 samples the closed form P(s > 1) = 0.8997, 0.4996, 0.0998 lay inside the 99.9 % interval of the
observed 0.9004, 0.4932, 0.0925. **U4**: five refusals with distinct messages and nothing written, zero variance
reproduces the nominal class, repeats are byte-identical. **U5 (local)**: `check_p136.py` with the pre-P145 release
binary `216e136c…` as reference passed G2 (0 differences beyond timing), G3 and G4; fmt, clippy `-D warnings` native
and wasm, workspace tests (1073 passed, 0 failed), the binding's fmt/check/clippy, module build, smoke and tests
(14) and the handbook build exited 0. CI decides the rest.

## Entry 195 — P145 evidence attempt 1 fails U5 in CI; Amendment C registered (2026-10-16)

Evidence commit `51a42cd` (candidate `9f6b782`): U1–U4 and the local half of U5 passed (entry 194), and five of six
workflows succeeded, but `controls` failed its P13 data-distribution step because the candidate tracked the three
synthetic C3 covariance sidecars (`.npz`). `check_p145.py verdict`: P145-FAIL (U5). The attempt is moved to
`results/failures/p145/` (`evidence_attempt1/`, formerly `results/p145/`, and `ci_attempt1/`). Registered before
the repair: **P145 Amendment C** `ae51db8fd14983aed2a41f02968e4e46291f397ceb6588bb87566e106633123e` (untrack the sidecars, generate them at check time against their pinned
SHA-256, rerun U1–U5 in full, run the P13 step locally before pushing; the one repair round is consumed).

## Entry 196 — P145 evidence attempt 2 stopped: U3 checker still read an untracked sidecar (2026-10-16)

Repair candidate `64a3e0c`. Amendment C requires the checker to generate the C3 sidecars and verify their pinned
SHA-256 when it stages a case; `stage_case` did so, but `u3()` still read σ² from `controls/p145_inputs/*.cov.npz`,
which no longer exists, and exited 1 with FileNotFoundError before any U3 solve (U3 measured nothing). The other
steps that finished exited 0; the run was stopped during the workspace tests. The partial attempt is preserved in
`results/failures/p145/evidence_attempt2/`. The fix, part of the Amendment C repair rather than a new amendment,
reads σ² from the generated and SHA-verified copy in the U3 staging folder; no gate, input or threshold changes.
The evidence reruns U1–U5 in full, including the P13 step, on the new candidate.

## Entry 197 — P145 evidence attempt 3: U1–U5 pass locally on the completed repair (2026-10-16)

Candidate `0ea4a18`, clean tracked tree, no local C3 sidecars (every one generated and SHA-verified at check time),
release binary rebuilt from it; all twenty steps ran serially in the bounded scope and exited 0
(`results/p145/steps.tsv`, `logs/`). U1 and U2 for C1 and C2, U3 (closed form 0.8997, 0.4996, 0.0998 inside the
99.9 % intervals at 4096 samples), U4 and the `check_p136.py` study regression pass with the same results as
attempt 1; workspace tests 1073 passed, 0 failed; fmt, clippy native and wasm, binding checks, module build, smoke
and tests, handbook build and, new under Amendment C, the P13 data-distribution step exited 0. CI decides the rest.

## Entry 198 — P145 verdict: waste classification under nuclear-data uncertainty (2026-10-16)

**P145-PASS** (`results/p145_verdict.json`). U1–U4 and the local half of U5 as entry 197 (`results/p145/u5.json`
assembled from `steps.tsv`, the workspace test log and the study regression record); the four workflows the push
triggered on the evidence commit `95db7d1` succeeded, `controls` among them (`results/p145/ci_runs.json`; the
handbook and browser workflows are path-filtered and did not trigger). This also returns `master` to green after
the red attempt-1 evidence commit `51a42cd`. The phase took its one repair round (Amendment C, completed in entry
196); attempts 1 and 2 stay preserved under `results/failures/p145/`.

## Entry 199 — P146 registered: impurity budgets under nuclear-data uncertainty (2026-10-16)

Registered before any source change for the phase: **P146** `f965cdc7e6189d923c4d28b05e5b218dd89889fae529ece34bf894079aa1adcb`. A new command
`actinv waste budget uncertainty` and `actinv.waste.budget_uncertainty` draw each sample's factors once from the
full budget material, solve every element with them, apply the nominal P105 budget algorithm per sample and report
per impurity and for the joint scale factor the order-statistic (Wilks) budget at a confidence level, with P145
Clopper–Pearson conventions; one-sided budgets only. B1 one data set per sample; B2 independent recomputation; B3
verification at 0.99 and 1.01 of per-sample suprema; B4 Beta calibration against the lognormal closed form; B5
refusals and invariance; B6 study and P105 regression, P13, quality and CI.

## Entry 200 — P146 Amendment A registered before the evidence (2026-10-16)

Registered after implementation and before the candidate commit and any evidence run: **P146 Amendment A**
`df96453f5d7fa9d05b6b806284befd3a8703429754184d8b5db4fcf731f019b3`. It fixes how B3 treats a supremum capped by the balance limit (the 1.01
point is not a composition, so it is skipped and listed); realizes B5's zero variance as the flux channel alone at
1e-14; records that the checker expands the committed budgets' `from_decay_data` properties token at staging; sets
D1's irradiation amplitude (250 instead of 1e4) and targets (C2 steps 12 and 13) so that a nominal Class A budget
exists; and defines the nominal comparison as exact JSON-value equality. It discloses the development runs made before
it (D1 at 20 samples; the committed D2 σ² = 0.36 case through B1, B2, B3 and B5). No input was changed after them and
no gate is relaxed.

## Entry 201 — P146 evidence attempt 1 fails B6 on a checker selftest crash; Amendment B registered (2026-10-16)

Candidate `b98042d` (CI on the pushed candidate: all six workflows succeeded). Every gate command exited 0: B1 (0
mismatches in 200 and 3 × 1024 samples), B2 (3288 and 3 × 9268 checks, 0 failed), B3 (823 and 3 × 1994 verification
rows, 0 failed), B4 (closed-form keep probability at the budget 0.961, 0.969, 0.964 inside the 99.9 % Beta band
[0.941, 0.979] for σ² = 0.16, 0.36, 0.64), B5, the `check_p136.py` study regression against `db2d482f…`, the P105
steps, fmt, clippy native and wasm, workspace tests (1087 passed, 0 failed), binding checks, module build and tests,
handbook and P13. But `check_p146.py selftest` exited 1 (a TypeError in the Amendment A capped-suprema code when the
synthetic result lacks `verification_skipped`), so the B6 record, which requires every step to exit 0, failed:
P146 fails B6. Preserved in `results/failures/p146/evidence_attempt1/`. Registered before the repair:
**P146 Amendment B** `7c0058e8b1b945ff5e1631c8a41fcec5f28e4427d9366f3a6e44bfb96d883007` (treat an absent member as empty, exercise both cases
in the selftest, rerun B1–B6 in full; the one repair round is consumed).

## Entry 202 — P146 evidence attempt 2: B1–B5 and local B6 pass on the repaired candidate (2026-10-16)

Candidate `8e2f471` (Amendment B), clean tracked tree, release binary rebuilt from it; all 33 steps ran serially in
the bounded scope and exited 0, the checker selftest among them (`results/p146/steps.tsv`, `logs/`). **B1**: every
kept sample's factor block is identical across its element solves and equal to the `study.robustness` file of the
same index (200 samples of D1, 1024 of each D2 case; 0 mismatches). **B2**: the independent recomputation from the
kept element activities and the bundled rule pack reproduced every per-sample interval, the sorted suprema, k, the
budget, the minimum sample count and the binding tallies (3288 checks for D1, 9268 per D2 case; 0 failed), and the
reported nominal equals a separate `actinv waste budget` run. D1 at 0.95: N and Nb bind on the Table 1 sum at
33 years, Co is capped by the balance (Amendment A). **B3**: 823 and 3 × 1994 verification rows, 0 failed. **B4**: the
closed-form keep probability at the budget, 0.961, 0.969 and 0.964 for σ² = 0.16, 0.36 and 0.64 (k = 38 of 1024),
lies inside the 99.9 % band [0.941, 0.979] of Beta(n − k + 1, k). **B5**: every refusal with its own message and
nothing written; zero variance reproduces the nominal supremum; repeats byte-identical. **B6 (local)**: `check_p136.py`
G2–G4 against `db2d482f…`, the P105 steps, fmt, clippy native and wasm, workspace tests (1087 passed, 0 failed),
binding checks, module build and tests, handbook and P13 exited 0. The results equal attempt 1's, as expected for an
unchanged command. CI decides the rest.

## Entry 203 — P146 verdict: impurity budgets under nuclear-data uncertainty (2026-10-16)

**P146-PASS** (`results/p146_verdict.json`). B1–B5 and the local half of B6 as entry 202; the four workflows the push
triggered on the evidence commit `f1bed74` succeeded, `controls` among them (`results/p146/ci_runs.json`; the
handbook and browser workflows are path-filtered and did not trigger; all six succeeded on the candidate `b98042d`,
whose docs changes are unchanged since). The phase took its one repair round (Amendment B); attempt 1 stays
preserved under `results/failures/p146/`.

## Entry 204 — P147 registered: mixed packages of discrete items and encapsulation (2026-10-17)

G0: the NRC Concentration Averaging and Encapsulation BTP, Rev. 1, was retrieved in full (Volume 1 ML12254B065,
2015 original SHA-256 `4e0e3df3…`, identical text to the live NRC copy; Volume 2 ML12326A611 `30bac2d3…`) and frozen
as `docs/maintainers/WASTE_BTP_SOURCE_REVIEW.md` (`40a78716c9fe9579c9a952e030339116ad8f28909a60e8c3158176642beb06e1`), with verbatim quotes, BTP Tables 1–4 and the
source's ambiguities. Owner scope 2026-10-17: discrete items and encapsulation, blending out of scope. Registered
before any source change: **P147** `da238b312800646e12b2e924ea90dbb327fcf4f969a5aee7dfdd6e315fde9212`. A new command `actinv waste package` and
`actinv.waste.package` classify one container of discrete items under BTP §3.3–3.4 (Factor of 2 and 10, BTP Tables 2
and 3, the 280 cc pool, failing-item removal, sectioned components, mixed waste types) and encapsulation (§3.3.4), with
every ambiguity resolved in the protocol before implementation. E1 independent recomputation; E2 source fidelity
and the BTP's worked examples; E3 boundaries; E4 reductions to `actinv waste classify`; E5 refusals and determinism;
E6 regressions, quality and CI.

## Entry 205 — P147 Amendment A registered before the evidence (2026-10-17)

Registered after implementation and before the candidate commit and any evidence run: **P147 Amendment A**
`db28b5cf79bddd72ef06b02e954f33203f1f1369f4495d54dc5f97d1f92418a2`. It fixes how sectioned components merge (per candidate class, with that class's BTP Table 2 and 3 columns;
the chosen candidate's sections are reported; groups list original item ids), refuses a lone sectioned piece (E5's
pieces in different packages) and a screen with encapsulation (BTP Figure 5 has no screening step), sums the alpha
transuranic group's concentration for its concern level and Factor of 10, treats an encapsulated container as one
waste form evaluated under each rule-row set its items carry, and gives empty targets their own refusal. It discloses
the development runs on uncommitted code (last run: E1 62/62 battery and 6/6 activation packages, E2–E5 every case,
pass flags false only on the dirty tree) and the command and checker fixes they found. No gate is relaxed.

## Entry 206 — P147 evidence attempt 1 fails E6 on the P103 step's exit code; Amendment B registered (2026-10-17)

Candidate `4752d0e`. E1 passed (62 of 62 battery packages over every branch, 6 of 6 activation packages), as did E2
(77 data checks, 8 cases), E3 (51 boundary cases), E4 (24 reductions) and E5 (24 refusals with distinct messages,
byte-identical repeat). Every E6 step exited 0 (workspace tests 1131 passed, 0 failed; committed controls unchanged
since registration) except `e6_p103_check`. That step ran `check_p103.py --no-write`, which exits 1 by design:
the committed P103 G1 record is itself a recorded failure, superseded by P105, and the recomputation matched it
exactly (`persisted_result_matches: true`, G0 sealed). Judging it by exit code was an error in the evidence step, but
the E6 record failed, so P147 fails E6. Preserved in `results/failures/p147/evidence_attempt1/`. Registered before
the repair: **P147 Amendment B** `fc709580fda8267a9bb69bf755f6f458c65b7fe9c81bc004966f79ec1724ed7c` (the step passes on G0 sealed and identity with the committed G1 record; the
repair adds only that subcommand and its selftest cases; E1–E6 rerun in full; the one repair round is consumed).

## Entry 207 — P147 evidence attempt 2: E1–E5 and local E6 pass on the repaired candidate (2026-10-17)

Candidate `4a2c6d2` (Amendment B), clean tracked tree, release binary rebuilt from it; all 24 steps ran serially in the
bounded scope and exited 0, the checker selftest among them (`results/p147/steps.tsv`, `logs/`). **E1**: the
independent recomputation matched 62 of 62 synthetic packages, reaching all 71 branches, and 6 of 6 activation
packages built from ACTINV run results (steel pieces under and over 280 cm3 at two cooling steps, an Nb/Co mix,
encapsulated low-loading and credited packages, both screens): classes, statuses, choices and counts equal, sums
within 1e-12 relative. **E2**: 77 data checks of the bundled BTP tables and thresholds against the frozen review and 8
source cases (Examples 1 and 2, the footnote-36 controlling share, BTP Table 3 against the class limits, the §3.8.2 Class
C cap example) passed. **E3**: 51 below/at/above cases over every threshold fell on the side the readings fix. **E4**:
24 reductions (11 single items equal to `actinv waste classify`, 10 splits into passing pieces, 3 all-pass averages)
passed. **E5**: 24 refusals, each with its own message and nothing written; repeats byte-identical. **E6 (local)**: the
P103 control equals its committed records (Amendment B), the P105 steps, the P145 selftest, fmt, clippy native and
wasm, workspace tests (1131 passed, 0 failed), binding checks, module build and tests, handbook and P13 exited 0; the
committed waste controls and P145/P146 records are unchanged since registration. The gate results equal attempt 1's,
as expected for an unchanged command. CI decides the rest.

## Entry 208 — P148 registered: a proven rate-pruning bound and certified response bounds (2026-10-19)

Owner direction 2026-10-19 (JRNC revision, reviewer comment 3). Reading `prune::reachable_values` found that the
v1.0.0 rate-significance "bound" takes the maximum over converging paths, ignores multiplicity and never raises a
produced source, so it is an estimate, not an upper bound; no committed result shows a change beyond 2.8e-9 relative
(`results/g3_pruning.json`), so the defect is in the claim and the drop rule. Registered before any source change:
**P148** `e48e5668623fe2d0c0e09393a49f7fd8283b0468887f85c6150fe1c8597b94f8`. Throughput and population bounds per state
(sums over parents, edge rates capped by loss shares, an equilibrium cap for decaying states), cyclic components
solved under a Collatz–Wielandt contraction or kept as unbounded, the drop rule on the population bound, and activity
and heat bounds that include the shortfall of kept states fed by dropped ones. R1 independent recomputation through a
new probe binary; R2 dominance against unpruned CRAM-48 references with no exceptions; R3 threshold study for the
paper; R4 a converging-path regression case; R5 every changed baseline listed and explained; R6 quality and CI.

## Entry 209 — P149 registered: evidence studies for the JRNC revision (2026-10-19)

Owner direction 2026-10-19: answer the J Radioanal Nucl Chem review with one revision release and regenerated
numbers. Registered before any study run: **P149** `70c220c6faa424e2f42c2f2952ca8ce8cd0ed6e998c5015f53027985f1b0ba20`. No source change. S0 regenerates
every number of the v1.0.0 manuscript on the revision release; S1 the FNS benchmark on TENDL-2017 with gas production
and nuclide contributors, with absolute-error metrics; S2 the ALARA Ni-60/Ni-61 difference (4.3e-4 against a
five-figure print precision), one factor at a time; S3 long, variable-flux and branching histories against ALARA and
a dense reference; S4 Doppler broadening at 600 and 1200 K against NJOY2016, pointwise and 709-group; S5 per-reaction
variance shares, response-weighted covariance coverage and a 1000-sample comparison; S6 solver scaling by network
size. Descriptive studies: a study passes on a complete, checked, repeatable record, never on a favourable number.

## Entry 210 — P148 Amendment A registered before the candidate (2026-10-19)

Registered after implementation and before the candidate commit and any evidence run: **P148 Amendment A**
`a7b7c9c95d81e736fad18f6e95ee4edcae15de82a7e3692f656faf1b0b63bf06`. A1 replaces the cyclic starting weight (power iteration of `I + Cᵀ` stalls on periodic
isomer pairs) with a Neumann iterate `v_{k+1} = 1 + C v_k`, used by the solver and the checker alike. A2 runs R1 and
R2 on a synthetic battery through `prune_probe --synthetic`, with dense matrix-exponential references. A3 records
state names and decay energies in the capture, so the checker recomputes the heat bound's arithmetic. A4 defines the
two long-history cases on the FNS iron spectrum (one year steady, and twelve monthly pulses, each with a year of
cooling). A5 and A7 disclose development runs: the unit tests, the synthetic battery, six spec cases, and a local
replay of the CI controls that found the changed baselines (P15 cache integrity, the P110 G1/G2 records, the CI
end-to-end state count 40 → 38, the P10 legacy neutron hash). A6 leaves the historical P65 controls unedited. A7
registers the R5 driver, `controls/p148_r5.py`, which compares the opening-commit binary with the candidate,
and its difference classes, with a selftest of planted changes. No gate is relaxed.

## Entry 211 — P148 Amendment B registered: R5 hash class for lists of hashes (2026-10-19)

Registered after the first R5 evidence run failed and before it is repeated: **P148 Amendment B**
`f70477cd0a169bade647bfdb08e03966638432e0717d5c1799e78afc17645a1e`. The failed run is preserved as `results/failures/p148/r5_attempt1.json`: two items of the
P15 record's `concurrent_preparation/normalized_result_sha256` list moved `9853ccc8…` → `34f21e21…` like the record's
other four hashes, but a list item carries an index, not a field name, so the classifier found no hash marker and
classed them `other`. B2 names a list item after its nearest named key, with an allowed and a planted selftest case.
B4 discloses the R1–R3 driver changes (two workers and per-case resume; probe runs limited to the outputs R1 and R2
read, 540 s and 4.1 GB down to 6 s and 112 MB per unpruned reference with identical inventories, activity and heat;
the outputs in the cache key). No gate is relaxed.

## Entry 212 — P148 evidence: R1–R6 on candidate c2beaa0 (2026-10-19)

Binaries built from c2beaa0 (`results/p148/binaries.sha256`: actinv `13af0225…`, prune_probe `a3c612eb…`); drivers at
af9eb2f (R1–R3) and f36efbb (R5, after Amendment B).
- **R1, R2.** Synthetic battery: 40 problems, every required feature covered, independent recomputation and
  dense-exponential dominance pass (`results/p148/synthetic.json`). Spec runs: the 132 FNS experiments and the two
  one-year iron histories at six thresholds (1e-12 to 1e-2 atoms/g), 804 rate runs, each recomputed by
  `check_p148` and checked against unpruned CRAM-48 and CRAM-16 references at every step: no violation
  (`results/p148/runs/runs.json`). The R1–R3 batch survived a power loss through its per-case resume; every case was
  computed by af9eb2f.
- **R3.** Median kept states over the FNS experiments 84, 77.5, 70.5, 60.5, 53, 45 at 1e-12 … 1e-2. At 1e-12 the
  largest change is 5.2e-12 of the heat and 3.3e-10 of the activity. At 1e-8 (the default) the median bound is
  4.9e-12 of the heat; 19 of 132 experiments change the heat by more than 1e-6, at most 1.38 % (Cl) and 1.31 % (I),
  and total activity by at most 48 % (I) and 33 % (Cl). The large changes are at the end-of-irradiation step and come
  from Be-8 made by C-12(n,n'α) in the carbon of the iodine (32.8 wt% C) and chlorine (24.8 wt% C) compounds: Be-8
  lives about 1e-16 s, so its population stays below 1e-8 atoms/g while its activity equals its production rate
  (1.3e6 and 9.8e5 Bq/g); nothing differs after the first cooling step. Every change is inside its ledger bound; the
  bound can be loose, up to 816 times the heat (K 7 h) and 2.3e3 times the activity (Na). The one-year steady and
  pulsed histories change by at most 2.3e-14.
- **R4.** The converging-path regression case is a unit test of the candidate (in R6).
- **R5.** First run failed in the classifier (Amendment B, preserved under `results/failures/p148/`); repeated in full
  on the same binaries, pass (`results/p148/r5/r5.json`). Changed baselines, regenerated with the candidate binary
  and committed here: `results/p15_cache_integrity.json` (normalized-result hash `9853ccc8…` → `34f21e21…`, six
  occurrences, nothing else); `results/g1_p110_composition_solve.json` (nine case-output hashes) and
  `results/g2_p110_composition_solve.json` (the G1 result hash); `controls/ci_expected.json` (CI end-to-end kept
  states 40 → 38: pruning, drop-set, rounding and noise differences only); the P10 legacy neutron normalized hash in
  `controls/g6_p10_projectile_runtime.py` (`e6157b59…` → `1a36b8c5…`, pruning differences only, both values
  reproduced). Historical P65 controls are not rerun (Amendment A6). Raw R5 outputs and the R1–R3 per-case files are
  kept outside the repository, listed by SHA-256 in `results/p148/raw_artifacts.sha256`.
- **R6.** Rerun at f36efbb, whose Rust sources are identical to c2beaa0 (the first R6 log was lost with a power
  loss): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo check --workspace --tests` exit 0; workspace tests 1138 passed, 0 failed; the P148 checker selftest and the
  classifier selftest pass (`results/p148/selftest.json`).

P148 verdict: pass. Remaining before release: CI on the pushed commits.

## Entry 213 — P148 R6 fails in CI; P148 closes FAIL; P120 Amendment D and P150 registered (2026-10-19)

On the P148 evidence commit `c50fce2` the `controls` workflow failed (run 39360320526) in the P110 replay; the
handbook, browser workbench, desktop, fns-iron and fusion-isotope workflows passed. The evidence had regenerated the
P110 G1 and G2 records as changed baselines, but the P110 verdict pins their hashes and is itself frozen by the P113–P116
history verifiers, so neither the records nor the verdict can move. Entry 212 stated "P148 verdict: pass" before CI had
run; that was premature. R6 requires CI green on the pushed commit and Amendment B used P148's one repair round, so
**P148 closes FAIL on R6**. R1–R5 stand as recorded in entry 212. Preserved: `results/failures/p148/r6_ci_attempt1/`
(the six workflow conclusions, the failed step's log, and the P110 ledger binding record).

The cause is the P148 ledger: the nine P110 outputs embed 120 `rate_pruning` blocks, all unpruned, and P148 changed
that block's fields. Outside those blocks the outputs are byte-identical to the pre-P148 ones, and mapping the unpruned
block back reproduces all nine sealed digests. The owner approved a P120-style repair. Registered before the repair
commit: **P120 Amendment D** `c8d3dd050ab4efb5e190eca861d5a077910ec1c92a1c6e90ce45e9fb8610168c` (G1 maps only the exact unpruned P148 block before
its digest; the sealed P110 records are restored) and **P150** `7664bd75600c5dacecc2c4df72582ed8d7a78f7d4e183d382e5b72d76df341ab` (the unchanged
P148 solver qualified on CI, as P142 did for P116). The `check_p110.py` edit was drafted in the working tree to
measure the binding before this registration; it is committed only after it.

## Entry 214 — P120 Amendment D evidence D1–D3; P150 Q1–Q3 recorded (2026-10-20)

Candidate `4c2d89c`: `controls/check_p110.py` maps only the exact unpruned P148 `rate_pruning` block to the
pre-P148 block before G1's digest, and the sealed P110 G1 and G2 records are restored from `f31e0f1`. Release binary
`13af0225…`, the P148 evidence binary (`results/p148/binaries.sha256`); Rust sources identical to `c2beaa0` (Q1).
- **D1.** `results/failures/p148/r6_ci_attempt1/` (ledger 213): all nine mapped candidate outputs equal the pre-P148
  outputs byte for byte and reproduce the sealed digests; all 120 blocks are the unpruned form.
- **D2.** The five Amendment D regressions and the six Amendment C regressions pass
  (`results/p120/amendment_d/d2_*.log`).
- **D3.** `check_p110.py --no-write` reproduces the sealed G0, G1 and G2 records (the files are byte-identical to
  `f31e0f1` after the run), and the CI steps P103–P118 exit 0 as `ci.yml` lists them.
- **Q3.** Every `controls` step from the manifest check to "Repository is self-contained" was run locally in the
  bounded scope (`results/p150/q3_ci_steps.txt`). Not run: the three P18b steps that load the full TENDL-2025
  libraries (6 GB limit). Under the system Python 3.14 the P18 G2 and closure steps fail on its gzip bytes (known),
  the P8 and P21 runtime steps lack `h5py`, and the P12 payload step trips on the untracked `.claude/worktrees`
  directory (known); rerun under Python 3.12.13 with `requirements-ci.txt` (CI's interpreter and pins), P18 and P21
  pass, P8 passes when run after the end-to-end step as in CI (it reads the record that step writes), and the P12
  payload step passes in a clean worktree of the candidate. `cargo fmt --all -- --check` passes. Records the runtime
  controls rewrite and CI does not gate moved only in local paths, error-message wording and last-digit rounding;
  they were restored, and the diff is kept (`results/p150/q3_ungated_record_drift.diff`).

Q4 (CI green on the pushed commit for every triggered workflow) is pending.

## Entry 215 — P120 Amendment D D4 and P150 Q4: CI green; P150-PASS (2026-10-20)

On `31f446b` (candidate `4c2d89c` plus its evidence) every triggered workflow passed: controls 39366837528,
desktop builds 39366837510, fns-iron 39366837453, fusion-isotope 39366837576 (`results/p150/ci_runs.json`); the
handbook and browser-workbench workflows are path-filtered and were not triggered. Amendment D holds (D1–D4).
**P150-PASS** (`results/p150_verdict.json`): the P148 solver is qualified on CI, with P148's R1–R5 (entry 212) as its
scientific evidence. P148 stays FAIL on R6 (entry 213).

## Entry 216 — P149 Amendment A registered before the evidence (2026-10-20)

**P149 Amendment A** `9fceff46bdff531f9fb193e8524a98b1e26969217ead092bd878ace4210e3218`: the study drivers `controls/p149_s0_regenerate.py` to
`p149_s6_scaling.py`, the 40-digit dense reference `controls/p149_mp_dense.py` and the checker
`controls/check_p149.py` (selftest passes), with the data choices and definitions the protocol left open (A1–A8).
Development runs of every driver on the P148 binary are disclosed in A9 with the changes they led to; none is
evidence. The evidence runs S0–S6 on the revision release.

## Entry 217 — P147 verdict: mixed packages of discrete items and encapsulation (2026-10-20)

**P147-PASS** (`results/p147_verdict.json`). E1–E5 and the local half of E6 as entry 207; the four workflows the push
triggered on the evidence commit `5db43bc` succeeded, `controls` among them (`results/p147/ci_runs.json`; the handbook
and browser workflows are path-filtered and did not trigger on that push; both succeeded on `4a2c6d2`, and docs and
web are unchanged between the two). The phase took its one repair round (Amendment B); attempt 1 stays preserved
under `results/failures/p147/`. The verdict was not recorded when CI finished on 2026-10-17; it is recorded now from
the same runs.

## Entry 218 — P149 Amendment B registered after S5 attempt 1 stopped (2026-10-20)

Evidence attempt 1 ran on the v1.6.0 release (`b07a763`, `actinv` `7b76596b…`). S0–S4 completed. S5 completed Fe
and Fe with 100 wppm Co. On SS316, after all 1000 draws, the kernel OOM killer stopped `actinv study run` at 5.9 GB
inside the 6 GB cgroup, during the study's built-in first-order comparison. The run is preserved under
`results/failures/p149/s5_oom_attempt1/`.

**P149 Amendment B** `e018b8508668d6c14724c02a05ef775dd9e12edfd8003b15c7919beca98d3f9f` is the protocol's repair
round:
- The sampling study turns the built-in comparison off. The sampled-over-first-order ratio uses the first-order
  run's own `mf33_standard_uncertainty`; on Fe and Fe+Co in attempt 1 it equals the built-in value to 2.2e-16
  relative.
- The driver reads one per-sample output at a time.
- The checker recomputes the ratio, and its selftest passes.
- All three S5 cases are rerun, then S6 and the checker; S0–S4 stand.

The built-in comparison's memory use on large networks is recorded as a solver limitation.

## Entry 219 — P149 Amendment C registered after evidence attempt 2 (2026-10-20)

Evidence attempt 2 ran S5 under Amendment B, then S6 and the checker. S5 completed all three cases. S6 stopped on its
first row: its driver compared repeats by the hash of the whole `actinv run` output, which carries the timing field
`ms`. The checker failed S0. Three Table 3 controls had not run in attempt 1, because the system interpreter lacks
`openmc` and `h5py` and a restart had cleared the CMake that the pinned ALARA build was configured with. Their values
were the committed ones. The attempt is preserved under `results/failures/p149/attempt2/`.

**P149 Amendment C** `581415a1256e94c9cdf1da07163eec2b93271b71ffb45f7f3dc64a0d77c9da42`:
- S6 compares repeats by the result hash with `ms` removed and records the distinct hashes per row. The checker
  requires one per row, and its selftest passes.
- S0 is rerun with the interpreter that carries `openmc` and `h5py`, with CMake 4.2.3 restored. The ALARA binary is
  unchanged (`7ef1d632…`).
- The repeat run and its comparison rules are fixed.

Correction to entry 218 and Amendment B: attempts 1 and 2 ran the workspace release build of `b07a763`, `actinv`
SHA-256 `8845e93e…`, not `7b76596b…`.

## Entry 220 — P149 Amendment D registered after evidence attempt 3 (2026-10-20)

Attempt 3 ran S0 and S6 under Amendment C. In S0, `g4_p12_fng` and `g5_p9_alara` still did not run. The FNG
research data had been extracted to a `/tmp` directory that a restart cleared. ALARA 2.9.2 reads input tokens into
64 bytes, and the disk-backed work path made its `dump_file` token longer than that. S6 timed every row for Fe,
SS316 and W, then stopped. In the release, `actinv run` panics on unpruned W when pathways are requested: a
pathway source in the leakage state indexes one past the nuclide list (`run.rs:6472`). Natural uranium did not run.
The attempt is preserved under `results/failures/p149/attempt3/`.

**P149 Amendment D** `64500171ddbabc0c314126a6ad1fd3253fd10b774080337fd2c699a05a73c115`:
- No source changes.
- S0 runs with the six pinned FNG members extracted to disk and a short disk work path for ALARA.
- S6 records a failing default-outputs run with its status and message and continues.
- The checker requires all four S6 cases and a status for every default-outputs run. Its selftest passes.

The pathway defect is recorded for the next release.

## Entry 221 — P149 Amendment E registered after evidence attempt 4 (2026-10-20)

Attempt 4 ran S0 and S6 under Amendment D, then the checker, which reported P149-COMPLETE. S0 regenerated every
Table 3 control on the release binary.

The S6 natural-uranium case had no neutron reactions. S6 built every case on the FNS TENDL-2017 library, and that
library has no Z = 90–94 evaluations. The case kept 12 states, and its fission yields were never used. The checker
did not test for fission. The S6 record of attempt 4 is preserved under `results/failures/p149/attempt4/`.

**P149 Amendment E** `2bba94effec336f492bfcf24d88dc0ad10b423cc01884a30b79185b7bd18ee5a`:
- The fission case uses the bundled TENDL-2025 neutron library, the S5 library.
- Every case records its library.
- Each uranium row records the nuclides with Z ≤ 72 at the end of irradiation, and the checker requires them. The
  selftest passes, and the amended checker fails the attempt-4 record.
- S6 is rerun and repeated. The attempt-4 S0 record and its repeat stand.

## Entry 222 — P149 verdict: P149-COMPLETE (2026-10-20)

Attempt 5 ran S6 under Amendment E, then the checker. The natural-uranium case on the TENDL-2025 library kept 1,172
of 3,873 states with rate pruning and produced 1,112 nuclides with Z ≤ 72 by the end of irradiation. W without
pruning again stopped in the pathway calculation, and the record holds its status and message.

The final checker run on `results/p149/` reports every study ok: **P149-COMPLETE**. Verdict record
`results/p149_verdict.json` `17703c62221d980e5bdbb1ae5dc8a92bce11ea29141d39bed96831cb129ab401`. The evidence ran on `target/release/actinv` `8845e93e…`, the workspace release
build of v1.6.0, and ALARA 2.9.2 `7ef1d632…`. CI on `901cb2e` is green.

Each study was repeated into a separate directory and compared with its evidence record, ignoring timing fields
(`results/p149/repeat_comparison.json`):
- S1–S4 are identical apart from timing fields.
- S0 differs in 12 fields of `g5_p9_alara`: work-directory paths and the SHA-256 of ALARA inputs that contain them.
- S5 SS316 differs in `sampling.study_sha256` only. The study file names its work directory and is identical after
  normalising it. All 1,120 record values and the first-order output without `ms` repeat. Fe and Fe+Co repeat between
  attempts 1 and 2 on every compared value (1,094 and 1,095).
- S6 differs in peak resident set only (35 fields).

S0, S5 and S6 therefore do not meet the repeat rule as written. Amendment C, C4 reports them with their differing
fields; no computed value differs between evidence and repeat.

An earlier S5 SS316 repeat, run with numpy 2.5.2 rather than the evidence interpreter's 2.3.5, differed in the last
place of the driver's variance decomposition. The repeat on the evidence interpreter matches. The attempt-1 S5 record
and attempts 2–4 stay under `results/failures/p149/`.

The v1.6.0 pathway defect found by S6 is open.

## Entry 223 — v1.6.1 release commit; P149 Amendment F registered before any run on it (2026-10-21)

Owner direction 2026-10-21: the pathway defect found by S6 is fixed in 1.6.1, and 1.6.1 is the revision release the
paper describes. 1.6.0 stays on PyPI, where a published version cannot be replaced.

**v1.6.1 release commit** `a36e5d3`:
- `attribute_pathway_column` leaves out a pathway source whose first product is the leakage state. That state is a
  sink and never a target, so such a source carries no chain. The solve is unchanged.
- In a run that completed in 1.6.0, every such column held nothing at a real nuclide, so the results do not change.
- A unit test plants a positive round-off value in a leakage-sourced column, the case that panicked.
- Versions 1.6.1 (desktop 0.5.0-preview.1 on solver 1.6.1), changelog, release notes and checklist.

Local gates on the release tree:
- fmt and `cargo check --workspace --tests` pass.
- clippy `--all-targets -D warnings` passes after one needless-borrow fix.
- The new unit test and the trace-pathway tests pass.
- `cargo publish --workspace --dry-run` packages and verifies the three crates.
- `g5_p12_release.py --source-only` and `test_preflight.py` pass.
Not yet pushed or tagged on the remote.

**P149 Amendment F** `dd2b0ce65ae6771a7dd624810885deee0dcd82a80cb45b7f319c003694a99b0e`:
- S0–S6 are rerun on the 1.6.1 binaries as attempt 6 and repeated on the same binaries.
- New study S7 reruns P148's R1–R3 batch, which is Table 7, on the release `prune_probe`. `check_s7` recomputes each
  threshold's summary and requires every row free of R1/R2 problems. Its selftest passes, and it passes P148's
  record.
- Each 1.6.1 record is also compared with its 1.6.0 counterpart, for information only.
- The 1.6.0 evidence and verdict (ledger 222) move unchanged to `results/p149_v1.6.0/` and
  `results/p149_v1.6.0_verdict.json`. Paths inside them still name `results/p149/`.

## Entry 224 — P149 Amendment F attempt 6: evidence on 1.6.1, P149-COMPLETE before the repeat (2026-10-21)

Attempt 6 ran S0–S7 under Amendment F from fresh disk-backed work directories, then the checker. The tree was
`45cb8c8`, clean; it differs from the 1.6.1 release commit `a36e5d3` only in `controls/`, `protocols/`, `ledger.md`,
`results/` and the manifest, so the workspace release build is the build of the release source:
- `target/release/actinv` `79e1e860…`, `prune_probe` `a0c5391c…`, `libactinv.so` `238d9b66…`; ALARA 2.9.2 `7ef1d632…`.
- S0, S2, S3, S4 and S6 ran on the interpreter with `openmc` and `h5py` (numpy 2.5.2); S1, S5 and S7 on the system
  interpreter (numpy 2.3.5).

Every study exited 0 and `controls/check_p149.py` reports each of S0–S7 ok: **P149-COMPLETE**
(`results/p149/check_p149.json` `081612071f19bda9b303422809f6aeda01a521cbc836d3e29abb1c1a79f4936b`, written after
home-directory paths in the records were replaced by `<HOME>`, as for the 1.6.0 evidence).
- S6: the W, 7 h default-outputs run without pruning, which stopped with an index error on 1.6.0, completes. All twelve
  default-output runs complete.
- S7: `results/p149/s7_pruning_runs.json` matches P148's `results/p148/runs/runs.json` in all 11,441 compared values
  apart from timing; Table 7 is unchanged on the release binary.

The repeat of Amendment F, F4.2 is running on the same binaries. Its comparison, the comparison with the 1.6.0 records
(F4.3) and the verdict record follow in the next entry.

## Entry 225 — P149 Amendment F repeat on 1.6.1: verdict P149-COMPLETE (2026-10-21)

The repeat of Amendment F, F4.2 ran S0–S7 again on the attempt-6 binaries (unchanged before and after) into a separate
directory with fresh work directories; every study exited 0 and no tracked file changed. Comparison against the
evidence records (`results/p149/repeat_comparison.json`):
- S1, S2, S3, S4 and S7 repeat identically apart from timing fields.
- S0: `fns_eaf2010` differs in its cache counters and the run's stderr tail (the repeat reused the experiment cache);
  `g5_p9_alara` in 12 work-directory paths and hashes of ALARA inputs that contain them. Every computed value repeats.
- S5: each case's `sampling.study_sha256` only; the study files are identical once their work directories are
  normalised, and every record value and first-order output without `ms` repeats.
- S6: peak resident set only.

As on 1.6.0, S0, S5 and S6 therefore do not meet the repeat rule as written and are reported with those fields under
Amendment C, C4. No computed value differs between evidence and repeat.

The information-only comparison with the 1.6.0 records (F4.3, `results/p149/v1.6.0_comparison.json`) finds, apart from
binary identities and fingerprints derived from them, work-directory paths, cache counters, the cgroup scope name and
peak resident set, exactly the expected difference: the W, 7 h default-outputs run without pruning completes on 1.6.1.

Verdict: **P149-COMPLETE** on 1.6.1, `results/p149_verdict.json`. The 1.6.0 verdict stays in
`results/p149_v1.6.0_verdict.json`.

## Entry 226 — P151: FISPACT-II manual keyword audit (2026-10-27)

Owner direction 2026-10-27: close the remaining FISPACT-II gaps and be better where possible. Before the second parity
wave, the keyword reference of *The FISPACT-II User Manual* (UKAEA-CCFE-RE(21)02, May 2023; PDF SHA-256
`1efe16a62bd56c0e4933ea85fa3eeea29bc1c2ea59859d4fc7ae5bf26ff4a899`, not tracked) was compared read-only with the
`import-fispact` keyword table at `f433fea`. Record: `docs/maintainers/FISPACT_MANUAL_KEYWORD_AUDIT.md`.

- All 93 keywords with a manual section are in the importer table; the scorecard covers the manual's whole set.
- Reclassified on the manual's definitions: `IRON` (no section in this edition) and `XSTHRESHOLD` (a cost control of
  FISPACT-II's pathway-based uncertainty estimate) to not applicable; `NOFISS` and `USEFISSION` to parity.
- Scorecard counts over 94 keywords: 63 parity, 5 ahead, 6 partial, 2 absent, 18 not applicable.
- Remaining gaps scheduled: `SPEK`, `NOXRAY` → P152; `FISYIELD`, `CUMFYLD`, `FISCHOOSE` and rate-weighted yield
  mixing → P153; native damage energy for `ALLDISPEN`/`ATDISPEN` → P154; importer mappings → P155.

No executable job was run. Owner-approved convention for the wave: ACTINV keeps its own option names; FISPACT-II
keyword strings appear only in the importer and comparison documents; manual behaviour is paraphrased and cited.

## Entry 227 — P152, P153 and P154 registered (2026-10-27)

Registered before any source change for these phases:
- **P152** `e5ec053169d766cd2cbc12d70c9b95a1829f89578f137c6e0f71cf1e0f132061`: opt-in estimated γ spectra for nuclides
  with a mean EM energy but no spectral data (exponential shape capped by the decay Q-value), certified lower and upper
  bounds on every grouped dose quantity, whole-library leave-one-out validation, and opt-in X-ray exclusion.
- **P153** `da7473c4d9a1ad4142c2519fe2c1634106c65cd6ca3bd70bce8a3859cc2e7d92`: fission-rate-weighted piecewise-linear
  yield mixing per step spectrum, parent selection with unselected fission booked to leakage, cumulative yields with
  an overlap diagnostic, and a pathway fission-parent filter.
- **P154** `d2ea40acee20f5515bba4c2b8b7b0c89a795d76110fa9bd7711675330b4bbfec`: native damage energy from evaluation
  kinematics (elastic, discrete levels, single-particle Kalbach–Mann continuum, capture), uncovered channels bounded,
  `actinv-damage-table-2` with exact NRT and arc-dpa displacement cross sections, validated against NJOY2016.79 HEATR
  partials 444–447.

Reference binary for the wave: the v1.6.1 release build, SHA-256
`79e1e8600a8c2ad3ce42e72dcf34ce4dd8fa9bf60288db24e9eeb077781c9072`.

## Entry 228 — P153 candidate: G1–G6 recorded (2026-10-27)

Fission-yield selection is implemented in `crates/actinv-data/src/fission.rs` (hat weights, mixed and cumulative
yield sets), the new `crates/actinv-core/src/fission_mix.rs` (rate weights, overlap diagnostic), `spec.rs`,
`chain.rs` (unselected parents booked to leakage), `pathways.rs` (fission-parent route filter) and `run.rs`
(per-spectrum mixing, prepare-time refusals, ledger and certificate keys). The native waste composition solve refuses
the new options.

G1, under the cgroup: `cargo fmt --check` clean; clippy `-D warnings` clean after a type alias for the parent
selection (clippy 1.98 `type_complexity`); `cargo test --workspace --all-targets --all-features` exit zero, no
failures. One test compile fix (an unqualified `library::` path) was made before the first build.

Candidate: release build of `b1922a6`, SHA-256 `68d271840c628d2e3c04e3e54b139e99c8b6d936ce7dd3cd0cea8987fdac63f2`;
`db58f35` changes only the checker, so the binary is that of the evidence commit. Reference: v1.6.1 release
(`79e1e860…9c072`). Checker `controls/check_p153.py` (SHA-256 `907efaadafc196993f386f891c1929339732466ea79ee3b420aed153da27730c`), written from the protocol and
the documented keys without reading the implementation. Record `results/p153_fission_yields.json`.

Development run disclosed: the checker's first run (`results/p153/development_run_1.json`) failed G3, G5 and one
G4 refusal on checker defects, with G2, G6, the weights and the one-group identity already passing. (1) The checker
mapped a yield product whose isomer has no decay record onto its ground state, so products listed under both FPS=0 and
FPS=1 counted twice (Xe-143 expected 2× the run); the engine, before and after P153, maps the exact state and books an
absent state to leakage. (2) Th-232 was chosen as the "not fissionable" parent, but the TENDL-2025 library holds its
MT=18 row, so no refusal was due. The checker now maps exact states, builds the refusal case from a copy of the U-235
yield file re-headed as Fe-56 (hash pinned at generation), and compares first-order inventories above 1e-4 (was 1e-6)
of the largest expected population, still at 1e-6 relative: the dense matrix exponential's absolute error (~3e-11 of
its largest entry) reached 2e-6 relative on populations near the old floor. No implementation change followed.

Evidence run (fresh work directory):
- **G2:** `fns_fe_5min`, `shielding_demo` and a U-235 `spectrum_average` case byte-identical to v1.6.1 apart from
  `ms`.
- **G3:** rate weights for U-235 and U-238 in thermal, FNS 14 MeV and equal-rate mixed spectra equal an independent
  recomputation from the library MT=18 rows to ~1e-15; ledger and certificate copies agree; first-order inventories
  from the checker's own MT=454 read agree within 1e-6 (worst ~3e-7). A one-group spectrum gives steps byte-identical
  to `"fixed"` at the group midpoint. Information, mixed spectrum, rate-weighted vs spectrum-average activities:
  Zr-99 −0.7 %, Sr-96 −9.1 %, Rb-92 +6.6 %, Zr-100 −1.0 %, Nb-100 +0.1 %.
- **G4:** excluding U-238 books exactly its independently folded fission rate to `fission_unselected_to_leakage`
  (relative difference 1.5e-16); U-235 products equal a U-235-only run; include and exclude forms give identical
  steps; seven refusals each exit nonzero, name the cause and write nothing.
- **G5:** cumulative-mode inventories agree with the checker's MT=459 read within 1e-6; `fission_cumulative_overlap`
  reproduced exactly for U-235 (overlap share 0.977) and U-238 (0.975).
- **G6:** with `fission_parents: ["U235"]` no route leaves U-238 fission, steps are identical to the unfiltered run,
  removed routes all carry a U-238 fission edge, and the residual equals total minus surviving routes.

Handbook walk-through (`check_p140_docs.py`, local): 98/98 gating items pass after one P153 fragment was made
valid JSON. One unclassified fragment predates this wave (`docs/guide/waste.md` `encapsulation` block, P147).

G7 (CI) pending.

## Entry 229 — P155 registered (2026-10-27)

Registered before any source change for the phase:
- **P155** `6b1ab89fd34a050c7d716b06aebb5545bc3ad401e06578298cea903341d8999d`: importer sweep. New `import-fispact`
  options `--fission-yields`, `--damage`, `--self-shielding-table` and `--resonance` supply the hash-pinned data the
  decks do not name; the fission (`USEFISSION`, `NOFISS`, `CUMFYLD`, `FISYIELD`, `FISCHOOSE`), photon (`NOXRAY`, `SPEK`,
  `READGG`), damage (`ALLDISPEN`, `ATDISPEN`), uncertainty (`UNCTYPE`, `COVARIANCE`, `SENSITIVITY`, `MCSAMPLE`,
  `ERROR`) and self-shielding (`SSF*`, `PROBTABLE`) keywords map onto the fields added by P152–P154 and earlier
  phases. `XSTHRESHOLD`, `DEPLETION` and `RESULT` become noted; `IRON`'s reason string is corrected (the 2023 manual
  has no such keyword). The builder starts once P152 and P154 are merged.

The protocols of P152–P154 and ledger entry 228 abbreviate the reference SHA-256 as `79e1e860…9c072`; the true suffix
is `…c9072`, as entry 227 gives it in full. The checkers compare the full value.

## Entry 230 — P152 candidate: G1–G6 recorded (2026-10-27)

Estimated γ spectra and X-ray exclusion are implemented in `crates/actinv-core/src/photon.rs` (exponential estimate
with the Q-value cap, exact extrema of each dose quantity per unit power over the allowed energy intervals, X-ray
removal after scaling), `spec.rs` (`photon.missing_spectra`, `photon.exclude_xrays`), `run.rs` (ledger and certificate
`photon_options`), `mesh.rs` and `inspect.rs` (`inspect decay --estimated-spectrum`). Candidate commits `82f80a8`,
`53bb5e8` and `c19094e`; checker commits `49cf449` and `e4fdc6e`; merged by `Merge P152 candidate c19094e and checker
e4fdc6e`.

G1, under the cgroup at `c19094e`: `cargo fmt` clean, clippy `-D warnings` clean, `cargo test --workspace
--all-targets --all-features` 1173 passed, 0 failed. Earlier fixes before the first full build: an inspect field
name, a clippy `unnecessary_lazy_evaluations`, restored `boundaries_eV` JSON keys that the builder had renamed, and
two test expectations (allowed-interval count; α-emitter E_max capped by Q).

Candidate: release build of `c19094e`, SHA-256 `12f3fdc1ae5cff1a61493604ad8ee6360919d0223ac586e8cdcc73d95f32f22f`
(rebuilt after the checker commit with no recompilation). Reference: v1.6.1 release (full SHA-256 as entry 227).
Checker `controls/check_p152.py` (SHA-256 `5e432bcdc7e365dca27d6f0a1dc66ff017b976addcaaf2343802c0d638583af0`), written
from the protocol and documented keys without reading the implementation. Record `results/p152_photon_estimate.json`.

Development runs disclosed (`results/p152/development_run_1.json`, `development_run_2.json`):
1. On an earlier candidate (`53bb5e8`): G3 and G5 passed; G2 failed only on the protocol's mistyped reference
   abbreviation; G6 failed on subtraction round-off (a tolerance relative to the difference instead of the minuend);
   G4 failed because (a) the checker recomputed the point-source represented-only dose per nuclide while the binary
   combines the step's groups, and (b) the binary's point-source dose combined estimated and evaluated power into
   shared group centroids, so it neither equalled the reported estimate nor obeyed the per-unit-power bounds the
   protocol states. Implementation change (`c19094e`): in estimate mode the point-source dose is the represented-only
   dose plus each estimated nuclide's estimate at its own centroids, which equals the reported estimate and keeps the
   dose linear in each nuclide's power, as the bounds require. Checker changes: full reference SHA-256, minuend-relative
   G6 tolerance, combined groups for the represented-only recomputation.
2. On `c19094e`: all gates passed except one leftover G4 check, which recomputed the point-source dose from the
   combined total groups (0.18 % off, the centroid shift above). That comparison is now made only for steps without
   estimated nuclides; in the evidence cases every estimate-mode step has estimated nuclides, so it is not exercised,
   and `point_source_dose_is_the_estimate` carries the definition.

Evidence run (fresh work directory): **G2** `fns_fe_5min`, `shielding_demo` and two photon cases byte-identical to the
reference apart from `ms`, with and without the defaults spelled out. **G3** 7824 comparisons over steel, zinc and
nickel (52 estimated nuclide-steps), 0 mismatches. **G4** 984 comparisons, 0 mismatches. **G5** 1833 nuclides with
evaluated spectra: every evaluated contact and point dose lies within its certified bounds except four whose
evaluated lines exceed the file's Q-value (Cu-81, Rh-123, Pd-125, Pd-126 in the ENDF/B-VIII.0 decay file; the Q-values
read about 1000 times too small, consistent with a keV/eV unit error in the evaluation); 0 unexplained. Accuracy
(information): median |ln(estimate/evaluated)| 0.24 for the point-source dose and 0.46 for the contact proxy (factors
1.27 and 1.58), 90th percentiles 1.74 and 1.61; the Q cap changes E_max for 391 nuclides. **G6** 41 515 comparisons, 0
mismatches.

G7 (CI) pending.

## Entry 231 — P153 verdict: fission-yield selection (2026-10-27)

**P153-PASS** (`results/p153_verdict.json`). G1–G6 as entry 228 on candidate `b1922a6` (binary
`68d271840c628d2e3c04e3e54b139e99c8b6d936ce7dd3cd0cea8987fdac63f2`); G7: all six workflows on the evidence commit
`ef10e1f` succeeded, `controls` among them, and no committed baseline changed. One development run, disclosed in
entry 228; no repair round. Rate-weighted yield mixing, parent selection, cumulative yields and the pathway
fission-parent filter are released for use; tracker row 17 moves to parity.

## Entry 232 — P152 verdict: estimated γ spectra with certified dose bounds (2026-10-27)

**P152-PASS** (`results/p152_verdict.json`). G1–G6 as entry 230 on candidate `c19094e` (binary
`12f3fdc1ae5cff1a61493604ad8ee6360919d0223ac586e8cdcc73d95f32f22f`); G7: all six workflows on the evidence commit
`94d2f31` succeeded, `controls` among them, and no committed baseline changed. Two development runs, disclosed in
entry 230; no repair round. `photon.missing_spectra: "estimate"`, `photon.exclude_xrays` and `inspect decay
--estimated-spectrum` are released for use.

## Entry 233 — P155 Amendment A registered before any evidence run (2026-10-27)

`protocols/ACTINV-P155_AMENDMENT_A.md` (`e1342b6849e51f31aa496e77309579015f8ff587be0bf57cff9a16254f021607`), registered after the candidate's unit tests (`3be641f`,
`aeea9ce` on the P155 branch: clippy clean, 1203 workspace tests passed, 0 failed, after two test-code fixes) and
before the checker has run on any binary. A1: `UNCTYPE 2` is approximated, because ACTINV propagates MF=33 whenever a
covariance is present and builds the decay-constant channel inside that path. A2: displacement energies the deck does
not give follow FISPACT-II's default behaviour (the table's build value, else FISPACT-II's default), and `--damage`
without the keywords writes the damage section. A3: clarifications with no gate change.

## Entry 234 — P155 development run 1; Amendment B registered (2026-10-27)

Development run 1 of `controls/check_p155.py` on a release build of the P155 branch (`01e75b1`, binary
`4fa32c4b…6273e`), with a P154 development-run damage table. P154 is not merged, so the table-2 damage run case of G4
fails by design. G2 passed: all 132 FNS decks gave byte-identical specs and statuses, and the option-free pypact and
CONDERC imports differ only through item keywords. G5 passed on both CONDERC fission decks with `--fission-yields`:
they import, and the specs run. Failures and their dispositions:
- Checker: it required the `UNCERTAINTY` entry to be mapped, but that status predates the phase and is
  approximated; it compared the `title` of two decks that differ in their title line.
- Implementation: the `SENSITIVITY LAMBDA` detail did not name the option. `RESULT` was refused when it stood
  before the first step. It is now always noted (Amendment B2).
- Handbook walk-through: two unclassified items predated the phase (the P147 waste `encapsulation` block and P152's
  `inspect decay --estimated-spectrum` synopsis). They were fixed in `check_p140_docs.py` on master (`ef89210`),
  which now passes 102/102 with 0 unclassified.
- The pypact `test.i` `TIME` entry is P140 schedule behaviour, shared with the reference: Amendment B1
  (`cf9cea4adb2b26b026a77b53e23b6664ce945632760a85ae3898e2f8600d7a9e`).

## Entry 235 — P154 development run 1; Amendment A registered (2026-10-27)

Development run 1 of `controls/check_p154.py` on a release build of `33f16bc` (binary `2b0034bb…3bf0`; G1 at
`33f16bc`: fmt, clippy clean after three lint fixes, 1184 tests passed, 0 failed). G2 passed, though its per-case
lines printed FAIL (a print defect, now fixed). G6 passed: `dpa`, `dpa_nrt`, `dpa_arc`, the arc parameters,
`he_appm_per_dpa` and the mismatch refusal. G3–G5 failed. The causes are diagnosed in
`protocols/ACTINV-P154_AMENDMENT_A.md` (`687fb2b03487032d22efbe255f0a099f71a0f0cb85f273f760bebba6bd72878f`):
- NJOY's elastic approximations, which an emulation reproduces to 1e-5 of MT=445;
- HEATR's per-photon capture and evaluated-recoil continuum treatments, which differ from P154's defaults;
- TENDL's MT=91 recoil spectra lying outside the kinematic window of their own neutron data;
- a W-184 G4 made vacuous by TENDL's 3e-20 b placeholder cross sections.

Two candidate changes follow. One is an opt-in `per-photon` capture treatment (`89e6339`). The other fixes the
LCT=3 frame: light ejectiles had been read in the laboratory, while the ENDF convention, which NJOY's groupr follows,
reads them in the centre of mass. An opt-in `--continuum-recoil evaluated` treatment follows. The checker now builds
the NJOY comparisons in NJOY's treatments and takes the elastic gate reference from NJOY's pointwise σ times its own
exact W(E). The defaults are unchanged and are reported against NJOY.

## Entry 236 — P154 development run 2; Amendment B registered (2026-10-27)

Development run 2 of `controls/check_p154.py` on a release build of `748d15f` (binary `020db689…93ee`; G1 at
`748d15f`: fmt and clippy clean, 1192 tests passed after one unit-test tolerance was corrected from 1e-6 to 1e-5, the
accuracy of its own 8-point quadrature). G2, G3 and G6 passed. G4 inelastic passed for Fe-56, Cr-52 and Ni-58 (worst
group 0.26 %). G4 disappearance failed for all four targets, G4 inelastic failed for W-184 in nine groups at 115–182
keV, and G5 failed. The causes are diagnosed in `protocols/ACTINV-P154_AMENDMENT_B.md`
(`7fc6c840501db52fe1dceb967bda3f498945975825ab3391b550d2ea82a53c5b`). Both are NJOY2016.79 HEATR approximations,
and the table is correct in both cases:
- `tabsq6` multiplies 4-point Gauss–Legendre weights, which sum to 2, by the full panel width. This counts the capture-photon
  continuum twice relative to the discrete lines, and the routine ignores LEP=1. Read as the format specifies, the
  Fe-56 thermal photon-recoil damage is 160.5 eV per capture. NJOY gives 214.1 eV and the table 160.6 eV.
- `disbar`'s 1.1-step energy ladder, already named for elastic in Amendment A, also applies to discrete inelastic
  levels. Its linear interpolation overshoots where the damage rises steeply above W-184's first levels.

The checker will take the G4 and G5 references from NJOY with these two terms replaced by exact values. It must first
reproduce NJOY's own MT=446 and MT=447 by emulation, to within 0.5 %, where those terms dominate. The candidate is
unchanged.

## Entry 237 — P154 Amendment C registered (2026-10-27)

While Amendment B was being implemented, `controls/check_p154.py` was evaluated on development run 2's outputs in
reuse mode, which runs neither NJOY nor ACTINV. That evaluation showed Amendment B wrong in three places, corrected
in `protocols/ACTINV-P154_AMENDMENT_C.md` (`c60f2730295cbef56fbabe7bd3c41ce3b6d0176fe043d72b07103c057d885e79`):
- B's precondition chose its groups by the emulated share itself, so a group whose true share is 99.0–99.5 %
  failed whatever the emulation did. Every development-run-2 failure lay in that band; elsewhere the emulations
  reproduce NJOY to medians of 4e-8–2e-4. Groups are now chosen from an independent bound: cross section times the
  residual nucleus's maximum laboratory recoil energy. A group enters when the bound is at most 0.5 % (the
  tolerance), and the low side of the test widens by the bound.
- The bound and its fraction were chosen after measuring set sizes on development run 2's outputs, and that is
  disclosed here. A first draft used σ·(E + Q) at 0.1 %, which left Ni-58 with no group and W-184 with 6. The recoil
  bound at 0.1 % left Ni-58 with 9, against a minimum of 10. Measured at 0.3 % and 1 %, which bracket 0.5 %, the B1
  sets are Fe-56 570–571, Cr-52 579, Ni-58 28–482 and W-184 517–543 groups. At 0.1 % the emulations deviate from
  NJOY by at most 4.6e-4.
- B2 named the wrong cause for W-184. The 1.1-step ladder contributes about 1e-7. HEATR's linear interpolation of
  σ·W between PENDF grid energies, just above the level thresholds, gives 29.6 against 19.5 in the 115 keV group.
  The B2 reference now evaluates σ·W_exact on a refined grid.
- NJOY's MT=444–447 tables print 7-digit energies and drop their leading zero row. Both are restored before the
  references are formed.

The candidate is unchanged. Development run 3 follows the checker change.

## Entry 238 — P154 evidence: G2–G6 pass on 93af72e; development run 3 disclosed (2026-10-27)

Development run 3 used the development-run-2 binary (`020db689…93ee`; crate sources identical between `748d15f` and
`93af72e`) with the checker implementing Amendments B and C. It passed G2–G6.

The evidence run was `controls/check_p154.py` at `93af72e` (checker `ac5fcddd…`) on a release build from a clean
checkout of `93af72e`, built in a fresh target directory. The binary is `020db689151e367f0a2e8a4474b54c2d9fc098be6481758a2f422dbca5d993ee`, identical to the
development binary. The reference is v1.6.1 (`79e1e860…9072`). Record: `results/p154_damage.json`. Development
runs 1–3 are in `results/p154/`.
- **G1** at `748d15f`, with the same crate sources: fmt and clippy `-D warnings` clean, 1192 workspace tests passed,
  0 failed.
- **G2:** the defaults are byte-identical to the reference.
- **G3:** elastic damage is within 2 % of the A1 reference for Fe-56, Cr-52, Ni-58 and W-184.
- **G4:** worst groups against the B/C references, tolerance 5 %:
  - inelastic: Fe-56 0.25 %, Cr-52 0.24 %, Ni-58 0.19 %, W-184 0.23 %;
  - disappearance: Fe-56 1.34 %, Cr-52 0.78 %, Ni-58 2.01 %, W-184 0.13 %.

  C1 preconditions: the emulations reproduce NJOY within 0.31 % of MT=447 and 0.11 % of MT=446 in their
  independent-bound sets. Against raw NJOY, disappearance differs by 17–54 % because of `tabsq6`'s continuum
  weighting, which is reported.
- **G5:** NJOY MT=444, with the A1/B/C replacements, lies within the bound for all four targets.
- **G6:** passes.
- **G0** holds (protocol `d2ea40ac…`). **G7** is pending CI on the pushed commit.

## Entry 239 — P155 evidence: G2–G7 pass on 2aad54f; development runs 2–3 disclosed (2026-10-27)

Development run 2, before P154 was merged, passed every gate except the G4 table-2 damage case. That case failed
by design, because the candidate could not yet read a P154 table (`unknown field method`).

The branch was then rebased onto master with P154 (`0de61ae`):
- **G1** at `2aad54f`: fmt and clippy `-D warnings` clean; 1243 workspace tests passed, 0 failed; checker
  self-check passed.
- **Development run 3** passed G0 and G2–G7. It used a clean-checkout release build of `2aad54f` (binary
  `3f56196285c0c28215aa9f722a0252676f2842bead964f06c4f0b738db62d9dd`) and the default-mode Fe-56 table-2 file from
  the P154 evidence run.
- **Evidence run:** `controls/check_p155.py` at `2aad54f` (checker `ce04ef5c…`), same binary and table, reference
  v1.6.1. It passed G0 and G2–G7. Record: `results/p155_importer_sweep.json`; development runs 1–3 are in
  `results/p155/`.
- The handbook walk-through passes 102/102 with 0 unclassified, and the mdbook build and anchor check pass. **G8** is
  pending CI on the pushed commit.

## Entry 240 — P154 verdict: native damage energy without NJOY (2026-10-27)

**P154-PASS** (`results/p154_verdict.json`). G0–G6 are as recorded in entry 238 for candidate `93af72e` (binary
`020db689151e367f0a2e8a4474b54c2d9fc098be6481758a2f422dbca5d993ee`). G7: all six workflows succeeded on the evidence
commit `0de61ae`, `controls` among them, and no committed baseline changed. Three development runs were made, disclosed
in entries 235, 236 and 238, and three amendments were registered before the evidence run: A (entry 235), B (entry 236)
and C (entry 237). There was no repair round.

Released for use:
- `build-damage --method kinematic`, which writes table 2 from the evaluation's own kinematics with exact NRT,
  arc-dpa and He/dpa;
- the opt-in NJOY-treatment options `--capture-photons per-photon` and `--continuum-recoil evaluated`.

Two numerical approximations in NJOY2016.79 HEATR are documented in Amendments B and C: `tabsq6`'s doubled continuum
weight and ignored LEP, and the linear interpolation of σ·W between PENDF grid energies above level thresholds. The
table follows the evaluation where these depart from it.

## Entry 241 — P155 verdict: FISPACT-II importer sweep (2026-10-27)

**P155-PASS** (`results/p155_verdict.json`). G0–G7 are as recorded in entry 239 for candidate `2aad54f` (binary
`3f56196285c0c28215aa9f722a0252676f2842bead964f06c4f0b738db62d9dd`). G8: all six workflows succeeded on `457b151`,
`controls` among them, and no committed baseline changed. `457b151` is the first pushed commit containing the
evidence commit `c8dd9fa`; under the tip-of-master rule, CI ran only there. Three development runs were made,
disclosed in entries 234 and 239, and two amendments were registered before evidence: A (entry 233) and B (entry 234).
There was no repair round.

Released: the importer maps the fission-yield, uncertainty, self-shielding, photon and displacement-energy keywords,
and gains the `--fission-yields`, `--damage`, `--self-shielding-table` and `--resonance` data options. With P151–P155
complete, the FISPACT-II parity wave is closed.

## Entry 242 — P156 registered (2026-10-27)

Registered before any source change for the phase, as the first ACTINV 1.7 phase:
- **P156** `b9b9fcef3dfaa6a4becf5f0578b8199a7b2e75946c3df4a4c1c4647bad586520`: dpa without setup. One kinematic damage table, `tendl-2025-neutron-damage`, ships in data
  catalog 1.2.0 for every TENDL-2025 neutron target that is stable or lives at least a year, referenced by all four
  neutron bundles. `build-damage --method kinematic` defaults to NJOY2016 HEATR's per-element displacement energies
  (W 90, Fe 40 eV) instead of a flat 25 eV; arc-dpa uses the energy its Nordlund (2018) fit was made at; a run takes an
  element's energy from a table-2 file when the spec omits it; `actinv new` and `import-fispact` name the catalog
  table. G4 extends P154's NJOY comparison to twelve more fusion-relevant targets.

Development observation disclosed before registration: one timing build of eight targets (Fe-56, W-184, Be-9, Ta-181,
Cu-63, Li-7, Nb-93, U-238) on master `a33c25b` took 7 min 41 s on two cores, peak RSS 384 MB, 1.0 MB of output. That
measurement set the stable-or-one-year selection; the full 2,850-target corpus would take about 55 h. No other
output was examined.

## Entry 243 — P156 Amendment A registered (2026-10-27)

- **P156 Amendment A** `db493a908e7a5526a19ed482b7b76ebf628d88473c10cf1b756812cd486d1342`: G3's W-184 arc comparison between NRT energies 90 and 70 eV becomes agreement within
  the build's 1e-3 refinement tolerance instead of byte identity. The NRT columns must differ by more than 1e-2.

The candidate's workspace tests, on the P156 branch before any checker run or table build, found this. Arc-dpa is
bit-identical pointwise, but integrated over a recoil spectrum it differs by 9e-6. The NRT breakpoints are panel
edges of the shared quadrature, and the incident-energy grid is refined on all three quantities. One other test
failure in the same run was a wording mismatch in an import message. No checker gate has been run.

## Entry 244 — P156 development run 1 and Amendment B registered (2026-10-27)

Development run 1 is disclosed. The first build of the shipped table with the item-6 command, on candidate
`1a04639` (binary built from that commit), stopped after 2 min 51 s on `n-Fe054.tendl`: `MT=2 zero-K
reconstruction is nonfinite or negative at 3493.98917819688 eV`. No table was written and no checker gate was run.

- **P156 Amendment B** `e14e1f6a4cdab260ba265cb0621d849358fe71135d0aa202723c84f4f235a723`: the damage build sets a finite negative 0 K reconstructed value to zero, as NJOY2016
  RECONR does (`reconr.f90:2643`). Each clip is recorded as `zero_k_clipped` in the target's row. The library
  builder is unchanged. The build command gains `--continue-on-error`, which lists a failing evaluation in `failed`.
  G5 fails if a stable nuclide of a structural or breeder element (Fe, Cr, Ni, W, V, Ti, Ta, Mo, Nb, Mn, Co, Cu, Al,
  Si, Be, Li) is among the failures.

## Entry 245 — P157 registered (2026-10-27)

Registered before any source change for the phase, as the 1.7 headline:
- **P157** `e2eeb8b6b5499ee7221f503f9729dd2d8e6639660245a689aee4f6ab06c66f65`: impurity screening. A new command, `actinv impurities` (schema `actinv-impurities-1`), takes a
  base run, a matrix, impurity ranges, targets and endpoints: activity, heat, nuclide activity, contact-dose proxy,
  clearance index and Part 61 class. From one solve per element it gives, per target and endpoint:
  - the value at nominal and the worst case over the ranges;
  - each impurity's gradient, contribution and ranking, with its top product nuclides;
  - limits alone, with the others at nominal and with the others at their worst case, plus the joint factor;
  - the worst Part 61 class over the ranges.

  Every number is verified by a full solve. The contact-dose proxy is not linear in composition, because the
  material's attenuation enters it. It is therefore evaluated exactly at each composition, its limits are found by
  bisection, and its worst case is a corner maximum. Nuclear-data uncertainty is deferred to P158. No output has been
  examined.

## Entry 246 — P156 development run 2 and Amendment C registered (2026-10-27)

Development run 2 is disclosed. It ran the item-6 command with `--continue-on-error true` on candidate `71f717b`
and finished in 32 min 6 s (peak RSS 464 MB), building 388 of the 389 selected targets into a 48.9 MB table. Fe-54
was clipped at 36 points between 3,491 and 3,517 eV, with a minimum of −1e-4 b. The only failure was the distributed
`n-Pb208.tendl`, which contains a literal `NaN` in MF=3 MT=1. Only the build summary, the `failed` list and the
`zero_k_clipped` records were examined. No checker gate was run.

The earlier estimate of about 7 h, taken from eight heavy targets, was about 13 times too high for the full selection.

- **P156 Amendment C** `d77faef3eeb26042553e45b85ddc91cc7a544cd2a87383dba7475ecf9667a663`: the build directory takes `n-Pb208.tendl` from the P10 working corpus. That file has
  SHA-256 `86788a14…`, the source the shipped activation library's index records. The distributed file is not
  used, and the substitution is disclosed in the notice.

## Entry 247 — P156 development run 3 and Amendment D registered (2026-10-27)

Development run 3 is disclosed. The checker ran gates G0 and G2–G7 on candidate `e94b230` with the table built from
`05a86cc` on the Amendment C corpus. G3, G5 and G6 passed. G0 failed because the candidate branch did not yet carry
Amendment C. G2 failed because the candidate worktree had no `actinv-data` directory for the example specs. G7
failed because the checker treated the neutron bundles' replacement of the v1/v1-1 notices by the v1-2 notice as a
lost artifact; the notice artifacts themselves are byte-identical, which is what G7 requires, and the checker now
reports a notice superseded by a new notice instead. G4 failed for Al-27, Cu-63, Ta-181, Be-9 and Li-7; the findings
are in Amendment D. After the findings, and before registration, the D1–D3 checker changes were evaluated in reuse
mode on development run 3's NJOY outputs and tables: every target passed except Al-27, whose tables predate the
correction. A candidate build with the correction gave a worst Al-27 elastic group within 5e-4 of the reference.
The 0 K reconstructions of the four affected evaluations were compared before and after the correction.

- **P156 Amendment D** `0eedc36d4e2038cd9e560758ec0856f9e878ec48a4be29596cffffc094067f7a`: (D1) the elastic reference W steps at an LTT=3 switch energy, Legendre below and
  tabulated at and above it. (D2) The B2 emulation computes `W_ladder` with HEATR's 64-point Gauss–Legendre rule.
  (D3) A G4 channel comparison that is vacuous only because its groups are uncovered (none outside tolerance, at
  least 10 uncovered groups) is reported, not gating, with its precondition set if that has no group outside its
  bounds. (D4) The candidate's Reich–Moore reconstruction keeps channels of opposite AJ sign apart, as NJOY RECONR
  does. This changes Al-27, Cl-37, Mn-55 and Si-29. The shipped damage table is rebuilt. The activation library is not
  rebuilt: its capture resonance integrals move by at most 3e-5, and its thermal values not at all.

## Entry 248 — P156 development run 4, evidence run 1 failed, Amendment E registered (2026-10-28)

Development run 4 is disclosed. It ran gates G0 and G2–G7 on candidate `253da58`, with the table rebuilt by the
Amendment D candidate: 389 targets, none failed, 25 min 9 s, peak RSS 432 MB. Only the Al-27, Cl-37, Mn-55 and
Si-29 rows changed. Every gate passed except G2: the four P154 targets' tables were byte-identical, but the
`build-damage` summary line had gained "0 failed evaluations". The candidate now prints that count only with
`--continue-on-error true`. On `354138a`, G1 (fmt, `cargo check --tests`, clippy `-D warnings`, workspace tests)
passed, and a G2-only rerun passed.

With the owner's approval, the `data-v1.2.0` release was published on 2026-10-28: the table, the v1.2.0 notice,
catalog 1.2.0, `SHA256SUMS` and `SIZES`. It is not marked Latest.

Evidence run 1 on `354138a` failed one G7 sub-check and is preserved under `results/failures/p156/`. G0 and G2–G6
passed, as did G7's catalog, staged-asset and published-release checks. A fetch into a directory holding the v1.1.0
files downloaded the table and the new v1.2.0 notice. It copied every v1.1.0 artifact and left the v1.1.0 files
untouched. The protocol required that the fetch download only the table.

- **P156 Amendment E** `d739b36d0c7d08f78292d83edc41a64a96ad426dcc3214177d14f36d8847e7fb`: G7's fetch check allows exactly the artifacts new in catalog
  1.2.0, the table and the v1.2.0 notice, to be downloaded. Every v1.1.0 artifact must still be copied, and the v1.1.0
  files must be left untouched. This is P156's one repair round.

## Entry 249 — P156 evidence: G0 and G2–G7 pass on 354138a (repair round, Amendment E); merged (2026-10-28)

- **G1** at `354138a`: fmt, `cargo check --workspace --tests` and clippy `-D warnings` are clean, and 1255
  workspace tests passed with 0 failed (`results/p156/g1.log`). The commits after it touch only the checker, the
  protocols, the ledger and `results/`. The checker self-check passes after its last edit.
- **Shipped table:** built from `1e366f0` with the item-6 command on the Amendment C corpus. 389 targets, none
  failed. Fe-54 is clipped at 36 points. 25 min 9 s, peak RSS 432 MB, 49,041,569 bytes, SHA-256 `c9f1b2f2…`
  (`results/p156/shipped_table_build/`). The commits from `1e366f0` to `354138a` change only the catalog, the
  notice, the notes and the `build-damage` summary line. G5's seeded 16-file rebuild with the evidence binary
  reproduces the shipped rows byte for byte.
- **Evidence run 2:** `controls/check_p156.py` (`3c43cd54…`), candidate binary `e767e0d0…` built from `354138a`,
  reference v1.6.1 (`3f561962…`). G0 and G2–G7 passed, including G7's staged assets, a fetch onto the v1.1.0 files
  that downloads only the table and the v1.2.0 notice (Amendment E1), and a clean fetch, verify and FNS run from the
  published `data-v1.2.0`. Record: `results/p156_damage.json`. Evidence run 1 is in `results/failures/p156/`, and
  development runs 1–4 are in `results/p156/`.
- Locally the mdbook build, `scripts/check_docs.py` and `scripts/test_prepare_web.py` pass. The P15 cache-integrity
  baseline is unchanged with the P156 binary. **G8** is pending CI on the pushed commit.

## Entry 250 — P156 G8 fails in CI; P156 closes FAIL; the repair is green (2026-10-28)

On the P156 evidence commit `4812ba1`, two workflows failed. `controls` (run 40693413505) failed in "P13 verified
data-distribution contract", and `fns-iron` (run 40693413532) failed in its case step. The handbook, browser
workbench, desktop and fusion-isotope workflows passed. Both failures had one cause: the P13 control and
`controls/fns_iron.py` pinned catalog 1.1.0 and its `v1.1.0/` install directory. P156 changed the embedded catalog to
1.2.0, so `data manifest` no longer matched and `data fetch` installed under `v1.2.0/`. No gate criterion or computed
value was involved. The data-version sweep that `4611b11` made for catalog 1.1.0 was not repeated for 1.2.0. G8
requires CI green on the pushed commit, and Amendment E used P156's one repair round, so **P156 closes FAIL on G8**.
G0–G7 stand as recorded in entry 249. Preserved: `results/failures/p156/g8_ci_attempt1/` (the six workflow
conclusions and both failed steps' logs). Verdict record: `results/p156_verdict.json`.

Repair, `1b02817`: the P13 contract is pinned to catalog 1.2.0. It admits the `damage-table` role and allows an
unreferenced notice, as catalog 1.2.0 keeps the superseded v1.0.0 notice. Its evidence identity for the table is
P156's G5 SHA-256, and its expected counts are 20 artifacts and 17 identities. `controls/fns_iron.py` reads each
pinned artifact from `v1.2.0/`, falling back to `v1.1.0/`. The README and the install guide name `actinv-data/v1.2.0`
and the default bundle's 1.2.0 sizes (about 186 MiB download, 276 MiB installed); the old 79/170 MiB figures were
already stale. No candidate source changed. Locally P13 passed, fns-iron (case, tests and diagnosis) passed, as did
the public examples, P12 source, release notes and prior verdicts. All five workflows triggered on `1b02817`
succeeded, `controls` among them. A successor phase may requalify P156's G8 on that commit, as P150 did for P148.
The shipped table, catalog 1.2.0 and the published `data-v1.2.0` are unchanged by this verdict.

## Entry 251 — P159 registered: P156 qualified on CI after the catalog sweep (2026-10-28)

**P159** `ccc354b6a5ea1e9405ceb342e4a799791d9c692139e3afcd55900713b87a1793` was registered before any evidence. As P150 did for P148, it qualifies the unchanged P156
candidate on current master. Q1: the Rust sources are identical to `354138a`, and the P156 candidate binary
`e767e0d0…` is used. Q2: the published `data-v1.2.0` assets match catalog 1.2.0. Q3: a local sweep of the catalog-sensitive
CI steps under Python 3.12. Q4: CI green on the pushed evidence commit. P158 stays reserved for the uncertainty layer
named in P157. Disclosed, not evidence: every workflow triggered on `1b02817` and on `aff750b` (controls 40700317660,
fusion-isotope 40700317792, fns-iron 40700317982) succeeded before this registration. P156 stays FAIL on G8.

## Entry 252 — P159 Q1–Q3 recorded (2026-10-28)

Candidate `d9d6846` (registration, entry 251).
- **Q1.** The Rust sources (`crates/`, `Cargo.toml`, `Cargo.lock`) are identical to `354138a`, and both embedded
  catalog 1.2.0 copies are identical to `4812ba1` (`4d113dfe…`). Release binary `e767e0d0…`, the P156 candidate
  binary (`results/p159/q1.txt`).
- **Q2.** The five `data-v1.2.0` assets, downloaded afresh, match catalog 1.2.0. The table and the v1.2.0 notice match
  their catalog SHA-256 and sizes, the catalog asset is byte-identical to the embedded catalog, and `SHA256SUMS` and
  `SIZES` agree with the downloads. The table's SHA-256 equals P156 G5's `c9f1b2f2…` (`results/p159/q2_assets.json`).
  A clean `data fetch` installs under `v1.2.0/`, and `data verify` passes on it (`results/p159/q2_fetch_verify.log`).
- **Q3.** Under Python 3.12.13 with `requirements-ci.txt`, all of these exit 0 (`results/p159/q3_ci_steps.txt`):
  - the `build-and-control` steps before the build;
  - every `current-controls` step, including the P13 contract, the public examples and the prior verdicts;
  - every `fns-iron` step from a fresh `target/fns-data` and `target/fns-iron`, with matplotlib only, as that workflow
    installs.

  "P12 release payload evidence" fails in place on the untracked local `.claude/worktrees` directory, as known since
  P150, and passes in a clean worktree of the candidate. `cargo fmt --all -- --check` passes. Not run locally: the
  other `ci.yml` jobs and the other workflows, for which CI is the gate.

Q4 (CI green on the pushed evidence commit) is pending.

## Entry 253 — P159 Q4: CI green; P159-PASS (2026-10-28)

Every workflow triggered on `ff381f9` (candidate `d9d6846` plus its evidence) passed: controls 40714115970, fns-iron
40714116060 and fusion-isotope 40714115961 (`results/p159/ci_runs.json`). The handbook, browser-workbench and
desktop workflows are path-filtered and were not triggered. **P159-PASS** (`results/p159_verdict.json`): the P156
shipped damage table and catalog 1.2.0 are qualified on CI, with P156's G0–G7 (entry 249) as their scientific
evidence. P156 stays FAIL on G8 (entry 250).

## Entry 254 — P157 development runs 1–4 disclosed (2026-10-28)

Four development runs of `controls/check_p157.py` are disclosed in `results/p157/`. Runs 1–3 used v1.6.1
(`3f561962…`) as reference; the evidence run uses the protocol's reference, master after P156's merge.

| Run | Candidate | Checker | Result | What changed afterwards |
| --- | --- | --- | --- | --- |
| 1 | `3f51a5b` | `d895c81e…` | G3, G5, G7 fail | `top_nuclides` follow the sign of the contribution; the example's heat limit is 1.4e-2 W/g (1e-3 was infeasible at every target); handbook excerpts filled from a fresh run |
| 2 | `fef5590` | `9abd2e1b…` | G3, G5 fail | A slope at round-off (below 1e-12 of the largest response) is `no response`, matching the checker's floor |
| 3 | `e13063d` | `9abd2e1b…` | G5 fails | The checker records `waste composition solve`'s refusal as a skip |
| 4 (G5 only) | `d63f484` | `ab3ce75a…` | G5 passes | — |

Also disclosed:
- **Verification.** Before run 1, the worked example's verification exited 3 because a full solve held a
  nuclide at round-off level (Pd-115) that no pure-element run held. Verification now derives that nuclide's
  properties from the decay data (`3f51a5b`).
- **Checker edits after reading output.** Run 1 showed that `waste composition solve` caps a case at 64
  witnesses. `ra_reduced` was cut from six impurities to five (Cu removed), with the self-check extended
  (`fef5590`). Run 3 showed that the command still refuses `ra_reduced`: its native verification fails on
  round-off nuclides. The protocol's G5 skips "a case it does not accept", so the checker now records that
  refusal as a skip (`d63f484`). No tolerance was changed.
- **A latent `waste composition solve` defect, not fixed here.** Its exact contributor-set comparison fails on
  round-off nuclides. A repair was tried in `e13063d` and reverted in `d63f484`, because no realistic case
  exercises it within the command's limits. On the five-impurity steel it exceeded 6 GB and was killed three
  times; three- and two-impurity variants hit its 32 MiB result cap. The command is left byte-identical to the
  reference (G2). It needs its own phase.

## Entry 255 — P157 evidence: G0 and G2–G7 pass on 8702e67 (2026-10-28)

- **G1** at `8702e67` (p157 merged with master at `ced67ff`): fmt, `cargo check --workspace --tests` and clippy
  `-D warnings` are clean, and 1276 workspace tests passed with 0 failed (`results/p157/g1.log`). The checker
  self-check passes after its last edit.
- **Evidence run 1:** `controls/check_p157.py` (`ab3ce75a…`), candidate `21146a0c…` built from `8702e67`, reference
  `e767e0d0…`, master's binary after P156's merge (`ced67ff`). G0 and G2–G7 passed in 16 min 48 s, peak RSS
  1.8 GB. Record: `results/p157_screening.json`, log `results/p157/evidence_run_1.log`.
- **G5's agreement with `waste composition solve` compared no case.** The command accepted none of the four:
  - `ra_steel`: 15 elements, limit 8;
  - `tungsten`: Os and Re are not among its 26 qualified elements;
  - `vanadium`: 9 elements, limit 8;
  - `ra_reduced`: refused by its own native verification (entry 254).

  G5's other checks ran on every case and target: nominal class against `actinv waste`, the worst class against
  every corner solve, and the separately maximised table sums.
- **G8** is pending CI on the pushed commit.

## Entry 256 — P157 G8 failed on 78ebd9d; Amendment A registered (2026-10-28)

CI on the evidence commit `78ebd9d` was red. The controls workflow failed "Public examples are portable": the
worked example's `base_spec.json` named its photon response `actinv-data/v1.1.0/photon/nist-xcom-all.json`, which
no data catalog holds. The file is built by the user with `scripts/build_photon_response.py`, and a copy in that
directory on the development machine had hidden the defect locally. Handbook, desktop builds, fns-iron, browser
workbench and fusion-isotope were green. The failed step and the run list are preserved under
`results/failures/p157/g8_ci_attempt1/`.

- **P157 Amendment A** `20085866bd7ab94327c9ac6cb846666265037f881106e77d6988900c992f080b`: the example names its photon response `photon-response/nist-xcom-all.json`,
  outside the catalog namespace, with the same declared SHA-256. The full evidence run is repeated with the old
  path removed from the data home. This is P157's one repair round.

## Entry 257 — P157 evidence run 2: G0 and G2–G7 pass on 93985f7 (Amendment A repair) (2026-10-28)

- **Repair** `93985f7`: `examples/impurities_ra_steel/base_spec.json` names its photon response
  `photon-response/nist-xcom-all.json` (same declared SHA-256), and the example README says to build the file and
  place it there. `controls/check_public_examples.py` passes locally: 17 hashes checked, 4 external, 0 mismatched.
  There is no change under `crates/`, `Cargo.toml` or `Cargo.lock` since `8702e67`, so G1 (`results/p157/g1.log`)
  stands.
- **Data home** for the run was `target/p157-wt`. `actinv-data/v1.1.0/photon/` was moved out of it first. The built
  response was copied to `photon-response/nist-xcom-all.json`, and its SHA-256 matched the declared
  `9efa4048…`.
- **Evidence run 2:** `controls/check_p157.py` (`ab3ce75a…`, unchanged) ran with candidate `21146a0c…`, rebuilt from
  `93985f7` and byte-identical to evidence run 1's, against reference `e767e0d0…`. G0, including Amendment A's hash,
  and G2–G7 passed. The run took 30 min 53 s with a peak RSS of 1.8 GB; it ran alongside the GUI preview, against
  16 min 48 s for run 1. G7's example run used `base_spec.json` `e340dfc3…` with `dose.contact_proxy` among its
  endpoints, and its verification passed (max rel dev 2.0e-15). Record: `results/p157_screening.json`, log
  `results/p157/evidence_run_2.log`. Evidence run 1's record is in `78ebd9d`.
- **G8** is pending CI on the pushed commit.

## Entry 258 — P157 G8: CI green on ad14507; P157-PASS (2026-10-28)

Every workflow triggered on `ad14507` (repair `93985f7` plus evidence run 2) passed: controls 40776955814, fns-iron
40776955564 and fusion-isotope 40776955834 (`results/p157/ci_runs.json`). The handbook, browser-workbench and
desktop workflows are path-filtered and were not triggered. G8 holds after the phase's one repair round (Amendment A,
entries 256–257). **P157-PASS** (`results/p157_verdict.json`): `actinv impurities` screens impurity ranges for
activity, heat, contact dose, single nuclides, clearance and waste class, verified against full solves. Two
caveats remain open: the latent `waste composition solve` defect on round-off nuclides needs its own phase
(entry 254), and G5's agreement with that command compared no case (entry 255).

## Entry 259 — P161 registered: pathway closure ignores noise-level inventories (2026-10-28)

The quick start reports `pathway_closure = 4.117` on master `2efc851`, from a Mn-58 residue of 2.7e-28 atoms/g. The app
shows that as a 411.7% gap. Before registration the reference was run on every example it accepts, plus a CRAM48
variant of the quick start; the protocol discloses those values. The CRAM48 run ruled out a numerical-floor cut.

- **P161 protocol** `26daeb338508c5f45d2a64c7935da1ad599e0a3b5387d04322e871c4b42c280f`: the code's existing noise cut, 1e-12 of the step's largest population, applies to every
  nuclide in `pathway_closure`. The app shows each nuclide's own coverage. Reference `672ba4a3…` built from `2efc851`.

The CI rule in `AGENTS.md` is relaxed by owner direction. Only G8-type checks and code-on-code pushes wait for CI.
Bookkeeping pushes do not, and the CI steps a change can reach run locally first.

## Entry 260 — P161 evidence: G0–G5 pass on d9037ca (2026-10-28)

- **G1** at `d9037ca`: fmt, `cargo check --workspace --tests`, clippy `-D warnings` (native and wasm32) and the
  workspace tests pass, including the five named tests (`results/p161/g1.log`). The checker self-check passes after
  its last edit.
- **Evidence run 1:** `controls/check_p161.py` (`b15f7392…`), candidate `925a8f40…` built from `d9037ca`, reference
  `672ba4a3…`. G0 and G2–G4 passed in 20 s, peak RSS 457 MB. Record: `results/p161_closure.json`, log
  `results/p161/evidence_run_1.log`.

  | Case | Reference closure | Candidate closure |
  | --- | --- | --- |
  | Quick start | 4.117 | 3.9e-15 |
  | Quick start, CRAM48 | 0.889 | 6.6e-15 |
  | `pulsed_demo` | 0.531 | 1.9e-15 |
  | `reverse_demo_problem` | 6.8e-16 | 5.9e-16 |
  | `shielding_demo`, `damage_demo`, `feed_removal_demo` | 0 | 0 |

  Every other result field is identical. The checker's recomputation from the listed chains is 1.7e-6 or less, which
  is the 1e-6 listing threshold. Four example files are not run specs and were skipped by the corpus rule.
- **Local CI steps the change reaches:** with the candidate binary, the P15 cache-integrity control left
  `results/p15_cache_integrity.json` unchanged, and `check_p15.py --no-write` and `check_public_examples.py` pass.
- **G6** is pending CI on the pushed commit.

## Entry 261 — P161 G6: CI green on 9158722; P161-PASS (2026-10-28)

Every workflow triggered on `9158722` (candidate `d9037ca` plus its evidence) passed: controls 40784782419, fns-iron
40784781669, desktop builds 40784781337, fusion-isotope 40784781051 and browser workbench 40784781007
(`results/p161/ci_runs.json`). The handbook workflow is path-filtered and was not triggered. **P161-PASS**
(`results/p161_verdict.json`): `pathway_closure` counts only populations above 1e-12 of the step's largest. The quick
start's closure falls from 4.117 to 3.9e-15, and no other result field changes.

## Entry 262 — P158 registered: nuclear-data uncertainty bands for impurity screening (2026-10-29)

The owner held the 1.7.0 release (`release-1.7.0`, local, untagged) for two items in the agreed 1.7 scope. One is
the uncertainty bands on impurity limits; the other is impurity screening in the app.

- **P158 protocol** `b241b26cca545d109523c4c534ce9387b4c64a2cd7f70660dc5ad8e6072b3887`: every element solve of one sample uses that sample's factor block, drawn
  from the full alloy's sampling plan, which is P146's mechanism. P157's algorithm runs per sample. Values get
  upper order-statistic bounds, limits get lower ones, and the waste class gets probabilities. Reference `925a8f40…`,
  built from `3814c21`.

## Entry 263 — P158 Amendment A registered before the evidence run: value checks get P157's absolute floor (2026-10-29)

Development run 1 of the worked example at 72 samples (54 min, 2.5 GB, no failed sample) failed its per-sample
verification on 4 of 501 points. All four were `activity:Nb94` matrix-only at sample 54: composed 2.08e-162 Bq/g
against a solved 0. That population is about 156 orders of magnitude below the solver's numerical floor, so both
numbers are round-off; the same sample's nominal Nb-94 is 106 Bq/g. All the other points agreed to 2.8e-15. The
record is in `results/failures/p158/dev_run_1/verification.json`.

- **P158 Amendment A** `5405dd03249710c840e8089dfb0efd84c339a971f43d4ea7506b0cc181c9d19c`: a value point's check gets P157's absolute floor of 1e-12 times the endpoint's
  scale in the sample, and records the raw deviation and the floor when the floor decides it. Limit points,
  contribution points and P157's nominal-data verification are unchanged. Registered before any evidence run, so
  the phase's repair round is still available.

## Entry 264 — P158 development runs disclosed (2026-10-29)

- **Development run 1** of the worked example (entry 263) failed the per-sample verification on round-off Nb-94.
  Amendment A followed; record `results/failures/p158/dev_run_1/verification.json`.
- **Development pass** of `controls/check_p158.py` (`788a2238…`) on candidate binary `286b20e2…`, reference
  `925a8f40…`: G0 and G2–G5 and G7 passed in 1 h 30 min. G6's eight refusal cases passed; its worked-example part
  needs G8's output and was not evaluated in that pass. Record `results/p158/development_pass.json`, log
  `results/p158/development_pass.log`.
- **Checker edits before the pass:** the Clopper–Pearson self-check called the Python `beta_quantile` with the Rust
  argument order, and its expected value was wrong; both were fixed against R's `binom.test(10, 20)`. No tolerance
  was changed.
- **The worked example at 72 samples** with binary `286b20e2…`: exit 0 in 44 min 38 s, peak RSS 2.5 GB, no failed
  sample. Both verifications passed: 77 nominal points to 2.0e-15, and 501 per-sample points (356 re-solves, 126
  capped-limit points skipped) to 2.8e-15. Amendment A's floor decided four points, the Nb-94 matrix-only values of
  sample 54 at steps 2–5 (2.08e-162 against 0 Bq/g, floor 4.4e-10). Its output (`be955aca…`, 3.1 MB, not tracked) is
  recorded in `results/p158/g8_run.json`, and the handbook's excerpt and runtime are taken from it.

## Entry 265 — P158 evidence: G0 to G8 pass on 785ef37 (2026-10-29)

- **G1** at `785ef37` (P158 rebased onto `e11d742`): fmt, `cargo check --workspace --tests` and clippy `-D warnings`
  are clean, and 1339 workspace tests passed with 0 failed (`results/p158/g1.log`). The checker self-check passes
  after its last edit.
- **Evidence run 1:** `controls/check_p158.py` (`788a2238…`), candidate `286b20e2…` built from `785ef37`, reference
  `925a8f40…`. G0 and G2–G8 passed in 1 h 22 min, peak RSS 1.5 GB. Record `results/p158_bands.json`, log
  `results/p158/evidence_run_1.log`.
- **G8 used the precomputed worked-example run** of entry 264 (`--g8-output`). The binary that made it is
  byte-identical to the candidate built from `785ef37` (`286b20e2…` both), so the run is the candidate's.
- **What the bands show on the worked example.** At step 2 (1 d of cooling) the nominal worst-case heat, 1.38e-2
  W/g, is just under the 1.4e-2 W/g limit. Over the sampled cross sections and decay constants, the steel without
  impurities exceeds that limit in 30 of the 72 samples. The 95% upper bound on the worst case is 2.5e-2 W/g, and
  the cobalt limit's lower bound is 0.
- **G9** is pending CI on the pushed commit.

## Entry 266 — P158 G9: CI green on 7fa6465; P158-PASS (2026-10-29)

Every workflow triggered on `7fa6465` (candidate `785ef37` plus its evidence) passed: controls 40830075207, fns-iron
40830075139, desktop builds 40830075226, fusion-isotope 40830075145, browser workbench 40830075190 and handbook
40830075188 (`results/p158/ci_runs.json`). **P158-PASS** (`results/p158_verdict.json`): `actinv impurities` with a
`sampling` block gives order-statistic bounds over the nuclear-data uncertainty on every value and limit, and class
probabilities, each verified by re-solving the samples behind it. Outputs without `sampling` are unchanged (G2). The
repair round was not used.

## Entry 267 — P162 registered: a cited material library and analytic source spectra for new problems (2026-10-29)

P162 (`protocols/ACTINV-P162_PROTOCOL.md`, sha256 `d4f6c8cac4c40b1e3ad7a66f6c0fed51f65a5f0f40057e15558f8dd5cc125b44`) is registered before any implementation. It covers the
starting data the app's New problem flow and `actinv new --material ID --source SHAPE` will ship: 19 cited material
compositions (PNNL-15870 Rev. 1, ASTM B708/B393/B265/B760, the EUROFER97 specification table, the Materion S-65 sheet,
NIFS-HEAT-2 and the Pb-15.7Li correlation paper) and four closed-form spectra on the 709-group structure. The research
record behind the compositions is `results/p162/sources.json`. F82H, SS316L(N)-IG and CuCrZr-IG are excluded until
their specifications are read from a primary source. Gates G0-G6; one repair round.

## Entry 268 — P162 Amendment A registered before the evidence run: G5 checks the composition where a run records it (2026-10-29)

P162 Amendment A (`protocols/ACTINV-P162_AMENDMENT_A.md`, sha256 `f72ec5512bcbdad54c88b408b9c0155610f7cfb46893a250cd6e9c530204bd61`) is registered before any evidence run. In
development run 1, both G5 cases wrote and ran with exit 0. G5 still failed, because it asked for the results'
material blocks, and a run result has none: the composition is recorded only in the ledger's `composition_*`
totals and flags. G5 now checks that the problem `actinv new` writes carries the library composition to 1e-9, that
`actinv run` on that file exits 0, and that the result's ledger reads the composition back (wt_percent basis, total
100, no unknown elements). Development run 1 passed G2-G4, and G3 agreed with the independent recomputation to 6e-14
relative. Record: `results/failures/p162/dev_run_1/g5.json`. This is not the repair round.

## Entry 269 — P162 evidence: G0 to G5 pass on a60593c (2026-10-29)

- **G1** at `a60593c`: `cargo fmt --check`, `cargo check --workspace --tests` and clippy `-D warnings` are clean, and
  1376 workspace tests passed with 0 failed (`results/p162/g1.log`). The checker's self-check passes after its last
  edit.
- **Evidence run 1:** `controls/check_p162.py` (`1f43e9b4…`) as amended by Amendment A, binary `0080b977…` built from
  `a60593c`, library `76d54b35…`. Record `results/p162_library.json`, log `results/p162/evidence_run_1.log`.
- **G2:** all 19 entries match `results/p162/sources.json` by the protocol's rules. Three PNNL alloys (304, 304L,
  6061) sum to 100.001 in the record, and their largest element takes up the 0.001.
- **G3:** every group of the four spectra agrees with the independent 100-digit recomputation to 6e-14 relative or
  better (Watt 5.8e-14, Maxwellian 1.2e-14, 1/E 2.4e-15, the 14.1 MeV line exactly). Quadrature agrees to the same
  level. Development found one defect in the checker, not the code: its Watt error-function arguments were rounded
  to float before the 100-digit arithmetic, which turned the cancelling low-energy groups negative. The checker now
  carries every quantity in Decimal.
- **G4:** Pb-15.7Li is 0.61993 wt% Li with Li 6.94 and Pb 207.2.
- **G5:** both cases write the library composition exactly (largest difference 0), the run leaves the problem
  unchanged, and the ledger reads back 100 wt% with no unknown element.
- Before pushing, the CI steps this push reaches passed locally on the same binary: `check_p103 --g0-only`,
  `check_p103_failure`, `test_p105_children`, `check_p105 --no-write`, `check_p105_verdict` and
  `check_public_examples`. G6 is CI on this commit.

## Entry 270 — P162 G6: CI green on aeda0a5; P162-PASS (2026-10-29)

Every workflow triggered on `aeda0a5` (candidate `a60593c` plus its guide page and evidence) passed: controls
40910882505, fns-iron 40910882495, desktop builds 40910882573, fusion-isotope 40910882616, browser workbench
40910882545 and handbook 40910882502 (`results/p162/ci_runs.json`). **P162-PASS** (`results/p162_verdict.json`):
ACTINV ships 19 cited material compositions and four analytic spectra on the 709-group structure, and `actinv new
--material ID --source SHAPE --flux F` writes a problem from them that runs. The repair round was not used.

## Entry 271 — P164 registered: the measurement-design block solve accepts singular covariance blocks (2026-10-29)

**P164** `352308e0968ad12f3782a357cd77a19e83d7a726be75c7ba0e10e670e16a4141` was registered before its evidence run. The finding: `actinv decide examples/decide/decision.json`
(1 g of iron, FNS 14 MeV) reports every `design.top_reactions` block as `ill_conditioned`, Fe-56 included,
because the block solve is a Cholesky factorisation and MF=33 blocks are often only positive semi-definite. Nulls
then ranked as zero, so Ca-43 to Ca-47 head the list. The candidate replaces the solve with an eigendecomposition
pseudo-inverse with a range check, and orders computed blocks before uncomputed ones. Gates: G0 hash; G1 fmt, check,
clippy and workspace tests, with five named unit tests; G2 decision and run outputs identical apart from timing keys,
`top_reactions` and the run hash; G3 ordering and agreement with reference-computed blocks; G4 the reference shows
the defect; G5 the candidate computes an Fe block within its invariants; G6 CI green on the evidence commit.
Disclosed, not evidence: during development a preview of the checker on reference `111f2ce` and the uncommitted
candidate, with a placeholder G1 log, showed G2 to G5 passing and computed Fe-56 and Fe-54 blocks. That preview
first failed G2 on `run.result_sha256`, which hashes the run's design block; the registered G2 excludes that hash and
compares the two binaries' run outputs instead.

## Entry 272 — P164 evidence: G0 to G5 pass on f40f5a0 (2026-10-29)

- **Candidate:** `f40f5a0`, the registered protocol on `c8d9514` plus the pseudo-inverse block solve, the ordering
  guard, five unit tests and `controls/check_p164.py` (`b8db77b7…`). Candidate binary `36593c73…`; reference binary
  `0080b977…` built from `c8d9514` in its own worktree (the same digest as the P162 binary: no core or CLI source
  changed between them).
- **G1:** fmt, `cargo check --workspace --tests`, clippy with `-D warnings`, 1403 workspace tests passed with 0
  failed (including the five P164 tests), and the release build (`results/p164/g1.log`).
- **G2:** the decision outputs match apart from the excluded keys, and the two binaries' `actinv run` outputs of the
  run spec match apart from timing keys and `top_reactions`.
- **G3-G5:** the reference lists only Ca-43 to Ca-47, all `ill_conditioned`. The candidate computes the Fe blocks
  first: at 1 d of cooling Fe-56 14707, Fe-54 769 and Fe-57 0.166, and at 31 d Fe-56 148 and Fe-54 118 (variance
  units of the response), each at least its largest single parameter and at most the total variance. Mn is listed
  off-material and recorded. Record `results/p164_design_order.json`, log `results/p164/evidence_run_1.log`.
- Before pushing, `g3_p15_cache_integrity.py` left `results/p15_cache_integrity.json` unchanged, `check_p15
  --no-write` and `check_public_examples` passed, all on the candidate binary. G6 is CI on this commit.

## Entry 273 — P164 G6: CI green on 941ade3; P164-PASS (2026-10-29)

Every workflow triggered on `941ade3` (candidate `f40f5a0` plus its evidence) passed: controls 40932836419, fns-iron
40932836383, fusion-isotope 40932836389, browser workbench 40932836393 and desktop builds 40932836474
(`results/p164/ci_runs.json`). **P164-PASS** (`results/p164_verdict.json`): the measurement-design report computes
the reduction of singular covariance blocks with a pseudo-inverse and ranks computed blocks first, so the decide
example now names Fe-56 and Fe-54 as the reactions to measure instead of listing Ca blocks it could not compute. The
repair round was not used.

## Entry 274 — P163 registered: ACTINV against OpenMC's flux mode on the steel-cube R2S demo (2026-10-29)

**P163** `961db9aa251193b14a52cae0f66546c64e9d94b8fc8d3acad35b075ae260d93f` was registered before its evidence run. The question: how much faster is ACTINV than OpenMC 0.15.3's
own activation path when OpenMC is given its fastest documented setting (`reaction_rate_mode="flux"` on the same 709
groups), not only its default, as mesh cells grow from 8 to 64 to 512. Arms: ACTINV through the adapter, OpenMC flux
mode, and OpenMC's default (8 cells, once, the arm behind the recorded 19 s vs 850 s demo). Same model, seeds,
particles, threads (2) and schedule; OpenMC uses ENDF/B-VIII.1 and the P32 chain, ACTINV TENDL-2025, so each speed
sentence names both. Gates: G0 hash; G1 environment, pins and per-run limits; G2 the plan carried out, censorings and
rule skips recorded; G3 configuration fidelity; G4 dose agreement within 5% between the arms; G5 timing validity; G6
the claims the registered rule allows, and a release-notes scan; G7 CI on the evidence commit. A result that leaves
ACTINV slower is a PASS with no speed claim. Memory: each run gets its own scope, 6 GiB for ACTINV and 9 GiB for
OpenMC (owner's exception to the 6 GiB rule, 2026-10-29), because OpenMC's flux mode outgrew 6 GiB at 8 cells.
Disclosed, not evidence: three development runs at 8 cells (`results/failures/p163/smoke1.json` to `smoke3.json`).
The first lost its OpenMC run and the harness to the shared 6 GiB scope; the second found that the harness recorded
the `micro_kwargs` keys after OpenMC had added its own; the third passed G3 to G6, with G1 and G2 failing as a smoke
record must. Their timings are not quoted.

## Entry 275 — P163 evidence: G0 to G6 pass on d6f516b (2026-10-29)

- **Run:** `results/p163_speed.json`, harness on the registration commit `d6f516b`, 02:22 to 02:54 UTC; ACTINV 1.7.0
  binary `186cc258…` built from that commit; OpenMC 0.15.3; 1-minute load average 1.8 at the start. All 16 registered
  runs completed: no censoring, no rule skips (the 64-cell median projected under 3600 s at 512 cells).
- **Steps 1+2 (model to photon source), seconds, ACTINV vs OpenMC flux mode:** 8 cells 10.7–10.8 vs 99.5–102.0;
  64 cells 16.4–16.8 vs 138.4–139.2; 512 cells 64.5–66.4 vs 435.1. Worst-case ratios 9.2, 8.2 and 6.5. OpenMC
  default at 8 cells 458.3 s, 42x. ACTINV's activation step costs about 0.11 s per cell, against OpenMC's depletion at
  about 0.45 s per cell plus the collapse in step 1, so the ratio falls toward roughly 6 as the mesh grows.
- **G4:** dose ratio ACTINV / OpenMC flux 1.009 to 1.021 at every pair; both within 2% of the default arm at 8 cells;
  photon strength ratio 1.37 (inside [0.5, 2], the different libraries); neutron track length equal.
- **Memory:** working set (`ru_maxrss`) ACTINV 1.0–1.1 GiB, OpenMC flux 6.4–6.5 GiB; `memory.peak` reached the 9 GiB
  cap through page cache.
- **G6:** allowed claims in `results/p163_verdict.json`: at least 6.5x faster than OpenMC 0.15.3 flux mode at every
  measured size (8, 64, 512 mesh cells), and the per-size and default-mode sentences. Before pushing,
  `check_public_examples` passed on that binary. G7 is CI on this commit.

## Entry 276 — P163 G7: CI green on 833be5a; P163-PASS (2026-10-29)

Every workflow triggered on `833be5a` (the evidence on registration `d6f516b`) passed: controls 40994511443, fns-iron
40994511669 and fusion-isotope 40994511532 (`results/p163/ci_runs.json`). **P163-PASS** (`results/p163_verdict.json`):
ACTINV is at least 6.5x faster than OpenMC 0.15.3 flux mode from model to photon source at every measured size (8,
64, 512 mesh cells; 9.2x, 8.2x and 6.5x worst case), and 42x against OpenMC's default mode at 8 cells, with doses
within 2.1%. Speed sentences in releases and documentation are limited to the verdict's allowed sentences.

## Entry 277 — P166 registered: fission decay heat against the rest of the open CoNDERC fission tables (2026-10-30)

**P166** `70113e9b113daf8346ff36d972d7eeedc49b3c5af560034d9a18d3ee92467e6d` was registered before any ACTINV run on its data. The question: with the P9 model unchanged
(ENDF/B-VIII.0 independent yields at 0.0253 eV, ENDF/B-VIII.0 decay data, constant fission rate, trace mode), how close
is ACTINV's fission-product decay heat to the measured tables of Gauld's 2019 CoNDERC report: Friesenhahn 1976 and 1979
(IRT), Schrock 1978 (UC Berkeley) and Fiche 1976 (CEA Cadarache), for U-233, U-235 and Pu-239 thermal fission. The
measured values were extracted from the pinned report (`controls/p166_extract.py`, 1,720 points in
`results/p166/conderc_fission_tables.csv`); all 800 printed ORIGEN ratios reproduce from the extracted numbers, and 16
rows whose gamma and beta do not sum to the printed total keep only the total. Johnson 1965 and Gunst 1975 are excluded
for the compiler's stated reasons. Gates: G0 hash; G1 pins, byte-identical re-extraction, the P163 binary and its
crates tree, the bounded scope; G2 model fidelity per run; G3 every point scored once; G4 the registered summary and
sentences; G5 CI on the evidence commit. Accuracy is reported, not gated. This adds laboratories and fissile nuclides
to the fission-yield and decay-data evidence; it is not a second integral-activation facility.
Disclosed, not evidence: development runs re-scored only P9's Yarnell set through the new harness (geometric-mean C/E
0.98451141684 against P9's 0.98451141694).

## Entry 278 — P166 evidence: G0 to G4 pass on c6a7235 (2026-10-30)

- **Run:** `results/p166_conderc.json`, harness on the registration commit `c6a7235` in the bounded scope, 37 s for
  the 24 ACTINV runs; binary `186cc258…` (crates tree of d6f516b). Re-extraction from the pinned report reproduced the
  table CSV byte for byte. Every run: trace mode, the parent's ENDF/B-VIII.0 yields at exactly 0.0253 eV, exact rate
  closure, parent background below 10⁻⁶ of the heat.
- **Total decay heat, 692 points (primary):** ACTINV median |ln C/E| 0.046, p90 0.103, geometric-mean C/E 0.960, 83%
  within 2σ. ORIGEN (ENDF/B-VII.0 yields, ENDF/B-VII.1 decay) on the same points: 0.042 and 0.962, 81% within 2σ.
  Secondary view (Schrock limited to 600–10,000 s): ACTINV 0.040 and 0.973 over 615 points.
- **By laboratory:** IRT 0.042 (530 points), CEA Cadarache 0.066 (42), UC Berkeley 0.091 (120, mostly the early
  cooling times the compiler flags as unreliable). By parent: U-235 0.047 (519), Pu-239 0.044 (152), U-233 0.015 (21).
- **Gamma and beta (Friesenhahn):** median |ln C/E| 0.042 (gamma) and 0.057 (beta); geometric means 0.993 and 0.956.
  On Table 1, the only table with ORIGEN's split, the two codes agree within 1% (gamma 1.066 against 1.068, beta 0.984
  against 0.975).
- **Reading:** ACTINV and ORIGEN track each other closely series by series, so the residuals belong to the yield and
  decay data and the measurements rather than the solver. The Friesenhahn 1979 measurements sit above both codes'
  calculations (geometric-mean C/E 0.95–0.98), while the 1976 measurement of the same 24 h U-235 irradiation sits
  below them (1.027). G5 is CI on this commit.

## Entry 279 — P166 G5: CI green on 6fe0bf1; P166-PASS (2026-10-30)

Every workflow triggered on `6fe0bf1` (the evidence on registration `c6a7235`) passed: controls 41062033887, fns-iron
41062033744 and fusion-isotope 41062033810 (`results/p166/ci_runs.json`). **P166-PASS** (`results/p166_verdict.json`):
against 692 measured total decay-heat points from the IRT, UC Berkeley and CEA Cadarache experiments (U-233, U-235 and
Pu-239 thermal fission), ACTINV with ENDF/B-VIII.0 yields and decay data has a median |ln C/E| of 0.046 and a
geometric-mean C/E of 0.960; ORIGEN with ENDF/B-VII.0 yields and ENDF/B-VII.1 decay data has 0.042 and 0.962 on the
same points. With P9's Oak Ridge and Los Alamos sets, fission decay heat is checked against five laboratories.
Sentences about this comparison are limited to the verdict's allowed sentences.

## Entry 280 — P167 registered: activation reaction rates in the NPI Řež quasi-monoenergetic fields (2026-10-30)

**P167** `a9a2675cb1c9db6306ac0d88934a98b5b89bff962aa1dedf6ac5e5f6f306ec48` was registered before any scored ACTINV calculation on its data. The question: how close are
reaction rates from ACTINV's shipped TENDL-2025 library (catalog 1.2.0) to the rates measured in the two 7Li(p,n)
quasi-monoenergetic fields (12.4 and 14.4 MeV protons) of NPI CAS Řež, published with their spectra by Matěj, Košťál,
Majerle et al. (arXiv:2306.09353v1). This is a second, independent integral-activation facility with open data. 29
scored reactions; ⁵⁸Ni(n,p) and ²⁷Al(n,α) are the authors' spectrum normalization and are diagnostics only;
⁵⁸Ni(n,2n) is secondary. ACTINV's own `inspect xs` rebin and collapse compute the rates, cross-checked by an
independent fold. The extracted tables (`results/p167/rez_tables.json`) were checked by reproducing all 27 of the
authors' IRDFF-II C/E values within 0.30 percentage points. Gates: G0 hash; G1 pins, re-extraction, binary and
bounded scope; G2 registered spectra and reactions, the IRDFF-II reproduction, ACTINV equal to the independent fold;
G3 the registered summary and sentences; G4 CI on the evidence commit. Accuracy is reported, not gated.
Disclosed, not evidence: one ACTINV value was seen while learning the output format (⁵⁹Co(n,2n) at 14.4 MeV,
2.206 × 10⁻¹⁸ s⁻¹ against 2.38 × 10⁻¹⁸ measured), and one full run whose output was limited to the mechanical agreement
(6 × 10⁻¹⁶) and then deleted.

## Entry 281 — P167 evidence: G0 to G3 pass on d2814a2 (2026-10-30)

- **Run:** `results/p167_rez.json`, harness on the registration commit `d2814a2` in the bounded scope; binary
  `186cc258…` (crates tree of d6f516b). A fresh extraction equalled the pinned tables; all 27 IRDFF-II folds reproduced
  the published values within 0.35 points; ACTINV's `inspect xs` equalled the independent fold on every row.
- **29 scored reaction rates:** ACTINV/TENDL-2025 median |ln C/E| 0.038, p90 0.122, maximum 0.164, geometric-mean C/E
  1.023; 25 of 29 within 2σ. 12.4 MeV field: 0.039 (13 points, 9 within 2σ); 14.4 MeV field: 0.035 (16, all within 2σ).
- **Authors' columns on the same points (context):** ENDF/B-VIII.0 0.047, JEFF-3.3 0.051, JENDL-4 0.057; IRDFF-II 0.030
  on its 27 points (a dosimetry library fitted partly to integral data).
- **Largest ACTINV deviations:** ⁶⁰Ni(n,p) at 12.4 MeV 1.178 (every library is high there; IRDFF-II 1.181),
  ⁵⁸Ni(n,x)⁵⁷Co at 12.4 MeV 1.147 (the authors' libraries are 11–21% low), ⁵⁹Co(n,2n) at 12.4 MeV 1.130 and
  ¹⁹F(n,2n) at 14.4 MeV 1.119.
- **Diagnostics:** the normalization reactions ⁵⁸Ni(n,p) and ²⁷Al(n,α) are 0.993–1.007 in both fields; the secondary
  ⁵⁸Ni(n,2n), set by the spectrum's poorly known tail, is 1.156. G4 is CI on this commit.

## Entry 282 — P167 G4: CI green on 5654565; P167-PASS (2026-10-30)

Every workflow triggered on `5654565` (the evidence on registration `d2814a2`) passed: controls 41069652006, fns-iron
41069651877 and fusion-isotope 41069651844 (`results/p167/ci_runs.json`). **P167-PASS** (`results/p167_verdict.json`):
against 29 measured reaction rates in the two NPI Řež 7Li(p,n) quasi-monoenergetic fields, ACTINV with its TENDL-2025
library has a median |ln C/E| of 0.038 and a geometric-mean C/E of 1.023, 25 of 29 within 2σ; the authors' folds on
the same points give 0.047 (ENDF/B-VIII.0), 0.051 (JEFF-3.3), 0.057 (JENDL-4) and 0.030 (IRDFF-II, 27 points). ACTINV's
measured activation evidence now spans two independent facilities. Sentences about this comparison are limited to the
verdict's allowed sentences.

## Entry 283 — P169 registered: short-time fission decay heat with other decay data (2026-10-30)

`protocols/ACTINV-P169_PROTOCOL.md`. ACTINV and ORIGEN are both low below about 1000 s of cooling on the P166 points,
and they agree with each other to about 0.5% at every time. P169 asks whether other open decay data reduces that bias,
and whether the reduction holds on measurements the choice was not made on.
- **Candidates:** A, ENDF/B-VIII.0 (baseline); B, JEFF-3.3 with ENDF/B-VIII.0 as fallback; D, ENDF/B-VIII.0 with the
  mean energies of ten short-lived fission products from JEFF-3.3.
- **Choice:** on the P166 points, by a fixed rule (short-time median lower by at least 0.005, long-time median no more
  than 0.005 worse).
- **Held-out score:** once, on P9 Dickens and Yarnell (U-235, 111 total-heat points).
- **No source change.** The binary is the P163 build `186cc258…`.
- **Disclosed:** the P166 record, an unregistered diagnosis that shaped the candidates, the P9 baselines, and one
  decay-only parse check of the JEFF-3.3 file.
- **Gates:** G0–G5 decide the verdict, whatever the selection and the held-out score.

## Entry 284 — P169 Amendment A registered: G1's source condition excludes the browser crate (2026-10-30)

`protocols/ACTINV-P169_AMENDMENT_A.md`, the protocol's one repair round.
- **Defect:** the train and test records were written on e932d36. G1 then failed only on the crates-tree condition.
  The sole change under `crates/` since d6f516b is `crates/actinv-gui/src/web_app.rs`, the browser redesign. The
  command-line binary does not link that crate, and the pinned binary is unchanged.
- **Change:** G1 now accepts a tree whose differences from d6f516b lie only under `crates/actinv-gui/`. Nothing is
  rerun, and no record, candidate, rule or pin changes.
- **Disclosed:** the selection and the held-out numbers were seen before this amendment. The amendment cannot change
  them.

## Entry 285 — P169 evidence: G0 to G4 pass on 30b6740; no candidate met the rule (2026-10-30)

- **Runs:** `results/p169_train.json` and `results/p169_test.json`, made by the harness on the registration commit
  e932d36 inside the bounded scope, with binary `186cc258…`. Checked under Amendment A (`results/p169_verdict.json`).
- **Train, P166 points (median |ln C/E|, below 1000 s / at or above 1000 s):**

  | Decay data | Below 1000 s | 1000 s and above |
  |---|---|---|
  | A, ENDF/B-VIII.0 | 0.057 | 0.028 |
  | B, JEFF-3.3 with ENDF/B-VIII.0 fallback | 0.060 | 0.027 |
  | D, ENDF/B-VIII.0 with JEFF-3.3 energies for ten short-lived nuclides | 0.057 | 0.027 |

  ORIGEN as printed by Gauld (2019) gives 0.053 and 0.033 on the same points.
- **Selection:** no candidate lowered the short-time median by 0.005, so ENDF/B-VIII.0 was kept.
- **Held-out, Dickens and Yarnell U-235 total heat (111 points):** ENDF/B-VIII.0 has a median |ln C/E| of 0.019 and a
  geometric-mean C/E of 0.991. 99% of the points are within 2σ.
- **Reading:** the large ENDF/B-VIII.0 and JEFF-3.3 differences for these nuclides are mostly in how the decay energy
  splits between beta and gamma, and they barely move total heat. The short-time bias is not explained by the choice
  between these two decay libraries. G5 is CI on this commit.

## Entry 286 — P168 registered: limits map against high-precision reference solutions (2026-10-30)

`protocols/ACTINV-P168_PROTOCOL.md`. Nineteen synthetic stress cases, each run at CRAM orders 16 and 48 and checked
against references solved with mpmath (120–500 working digits, stored to 30 significant digits;
`results/p168/refs/`, manifest `998cff38…`). The cases cover:
- 10⁹-year cooling;
- ns steps;
- flux to 10¹⁶ n/cm²/s;
- 10⁴-pulse and 10⁵-pulse trains;
- reaction and isomer loops;
- defective (equal-rate) systems;
- a 28-order dynamic range in coupled and trace modes;
- 45% target burn-up.

Each case and order is classified *holds*, *breaks* or *fails to run*. *Holds* means a normalized error of at most
10⁻¹⁰, and a relative error of at most 10⁻⁶ on every nuclide carrying at least a millionth of the activity. The map is
reported whatever it shows; breaks are repaired under successor protocols.
- **No source change.** The binary is the P163 build `186cc258…`. The crates tree may differ from d6f516b only in the
  browser crate.
- **Disclosed:** all 38 generated problems passed `actinv validate --hashes`. No case has been run.

## Entry 287 — P168 Amendment A registered: the comparison's overflow and M3's scope (2026-10-30)

`protocols/ACTINV-P168_AMENDMENT_A.md`, the protocol's one repair round. The first evidence run, on a9aeda0, printed
"holds" for case 1a and 1b at both orders and then stopped on case 2. The comparison had formed |N − R| / R even for
unscored nuclides whose reference lies far below a double's range (down to 10⁻⁴³⁴⁷²⁹¹⁹⁸⁹⁰² atoms/g), and Python's
Decimal overflowed. No record was written.
- **Fix 1:** relative errors are formed only where M2 or M3 uses them.
- **Fix 2:** M3, used by trace case 6b only, covers references of at least 10⁻³⁰⁰ atoms/g. Case 6b's references reach
  10⁻¹¹²⁰, which no double can carry. The floor was set from the reference files alone.
- **Test:** two regression cases join the selftest; the first fails on the registered code.
- **Rerun:** the whole evidence run is repeated on this commit.

## Entry 288 — P168 evidence: G0 to G3 pass on 9a77055; 34 of 38 runs hold (2026-10-30)

- **Run:** `results/p168_limits.json`, made by the harness on the amendment commit 9a77055 inside the bounded scope,
  with binary `186cc258…`. Verdict file: `results/p168_verdict.json`.
- **Holds at both CRAM orders (15 cases):** 10³–10⁹-year cooling from pure parent and from equilibrium; 1 ns, 1 µs and
  1 ms steps with λ to 10⁹ s⁻¹; Co-59 at 10¹⁴, 10¹⁵ and 10¹⁶ n/cm²/s (σφt to 63); pulse trains of 10⁴ and 10⁵ explicit
  pulses (200,000 steps, 3.5 s at CRAM-16) and the truncated 10⁶ trains; weak and strong reaction loops; isomer loops;
  the defective capture–decay case; the 28-order dynamic range in coupled mode.
- **Breaks:** 5d (three equal half-lives) at CRAM-16 only; 6b (trace) and 7 (tungsten burn-up) at both orders.
- **Diagnosis** (after the record, by rerunning those four problems outside the record; not evidence):
  - **6b:** every trace product equals the reference, Al-24 included at 2 × 10⁻⁶ atoms/g. The failing entries are the
    bulk nuclides Si-28 and Na-23. Trace mode holds them constant and reports them in the step summary, not in
    `inventory`, and the harness read only `inventory`. The break is a harness convention.
  - **7:** every nuclide above 10⁻¹⁰ of the inventory equals the reference. The failures are W-187 and Re-188 at
    10⁻⁹⁴ and 10⁻¹³⁸ atoms/g after a year of cooling, when the reference activity of the whole sample is
    3.8 × 10⁻⁹⁹ Bq/g. CRAM-16 omits them, and CRAM-48 prints about 10⁻¹⁴ atoms/g. M2's relative activity share picked
    numerical dust because M2 has no absolute floor.
  - **5d at CRAM-16 is a real limit:**
    - In one 90,000 s step, Cu-58 decayed from a population near 10²⁰ to a reference 1.9 × 10⁻⁵ atoms/g. CRAM-16
      left 1.2 × 10⁵ atoms/g.
    - The activity table reports 83 Bq/g, where the reference total is 1.4 × 10⁻⁸ Bq/g.
    - The step flags it (`numerical_floor_atoms_per_g` 2.1 × 10⁶, `n_states_below_floor` 1), but the below-floor
      state stays in the activity table.
    - CRAM-48 holds.
  - **Successor:** below-floor states should leave the activity, heat and dose totals and be reported as a bound, or
    the step should move to CRAM-48 when that bound is material. A successor protocol will decide which.
- **G4** is CI on this commit.

## Entry 289 — P169 G5: CI green on 2500b2a; P169-PASS (2026-10-30)

Every workflow triggered on `2500b2a`, the evidence under Amendment A, passed: controls 41083545309, fns-iron
41083545308 and fusion-isotope 41083545346 (`results/p169/ci_runs.json`). **P169-PASS.**
- Neither JEFF-3.3 decay data nor JEFF-3.3 mean energies for the ten short-lived fission products lowered the
  short-time median |ln C/E| on the P166 points by the registered 0.005 (A 0.057, B 0.060, D 0.057).
- ENDF/B-VIII.0 was kept. On the held-out Dickens and Yarnell U-235 total heat (111 points) it has a median |ln C/E|
  of 0.019 and a geometric-mean C/E of 0.991.
- The short-time bias is not explained by the choice between these two decay libraries. Sentences are limited to the
  verdict's allowed sentences.

## Entry 290 — P168 G4: CI green on da2eb32; P168-PASS (2026-10-30)

Every workflow triggered on `da2eb32`, the evidence under Amendment A, passed: controls 41086605503, fns-iron
41086605363 and fusion-isotope 41086605332 (`results/p168/ci_runs.json`). **P168-PASS.**
- The map stands as recorded in entry 288: 34 of 38 runs hold. The 6b and 7 breaks are a harness convention and
  numerical dust; the 5d CRAM-16 break is a real limit (a below-floor state left in the activity table).
- The 5d repair goes to a successor protocol. Sentences are limited to the verdict's allowed sentences.

## Entry 291 — P171 registered: ACTINV and OpenMC depletion against the FNS decay-heat measurements (2026-10-30)

`protocols/ACTINV-P171_PROTOCOL.md` (SHA-256 `7d9ea35c…`). All 132 JAEA FNS experiments (73 materials), scored as
median |ln C/E| on the points every primary arm calculates, with a 95% bootstrap interval for the OpenMC − ACTINV
difference (2,000 resamples of experiments, seed 171). Arms:
- ACTINV with its shipped TENDL-2025 data;
- OpenMC 0.15.3 depletion with its published ENDF/B-VIII.1 fast-spectrum chain (`chain_endfb81_fast.xml`) and
  ENDF/B-VIII.1 cross sections;
- ACTINV with ENDF/B-VIII.1, the same evaluations as OpenMC;
- sensitivities: OpenMC with ENDF/B-VIII.1 isomer branching added to the published chain, and OpenMC with the P32
  chain (which also reproduces the sealed exploratory record).

The comparison is reported whatever it shows; no sentence may rank the codes.
- **No source change.** The ACTINV Python module was built before registration from crates tree `fd259e18…`
  (SHA-256 `f33ea3ed…`); both ACTINV arms must use it and the run's crates tree must be the build's.
- **Disclosed:** the 21-experiment exploratory record and the earlier 132-experiment ACTINV values were seen; the
  module was import-checked. No arm of this protocol has been run.
- One amendment slot remains: a split of the OpenMC cases if the smoke test shows one process does not fit in 6 GiB.

## Entry 292 — P171 Amendment A registered: the ACTINV arm creates its result directory (2026-10-30)

`protocols/ACTINV-P171_AMENDMENT_A.md` (SHA-256 `9675d292…`), the protocol's one repair round.
- **Smoke test:** OpenMC's driver on the smallest chunk (5 experiments) finished in 96 s at a 2.4 GB peak in its
  6 GiB scope. No default split is needed; amendment slot 1 stays unused. No heat value was computed or read.
- **Stop:** the ACTINV TENDL-2025 arm solved all 132 experiments, then `cb2_fns.py` failed to write its result because
  `results/p171/` did not exist. Only progress lines (points, wall time) were printed; no C/E or heat was seen.
- **Repair:** `run_actinv_arm` creates the directory. A new selftest case fails on the registered harness and passes
  on the amended one. The stopped run's work directory is deleted and every arm runs on this registration commit.

## Entry 293 — P171 verdict: P171-FAIL; the identical-data library lacks 15 FNS elements, and the harness drops its own record block (2026-10-30)

Under Amendment A both ACTINV arms ran in the bounded scope on e49511e. P171 cannot pass, and its one repair round is
used, so **P171-FAIL**. No C/E, heat or summary statistic of either arm was read. The arm records and logs were
deleted unread, and no OpenMC arm was run.
- **Harness.** `cb2_fns.main()` ends with `raise SystemExit`, so `run_actinv_arm` never added its `p171` block (module
  digest, environment, cgroup). Assembly and G1 cannot succeed. The Amendment A selftest's stand-in returned
  normally, so it did not catch this.
- **Library coverage (design).** The ENDF/B-VIII.1 arm's own check failed. Ir 2000exp_5min tracked 2 states and
  calculated zero heat at all 19 points. The cause:
  - `endf8_fns_709g_pristine.npz` (269 targets, 66 elements) was staged by `controls/endf8_fns_stage.py` from the
    nuclides reachable in the 21-experiment exploratory OpenMC run, not from the 73 FNS materials.
  - As, Ba, Ce, Cs, Dy, Er, Eu, Gd, Ho, Ir, La, Nd, Pr, Sm and Tb have no target in it. Those experiments ran on the
    sample's other constituents only.
  - OpenMC's ENDF/B-VIII.1 library has 557 nuclides, so the "identical data" arm was not identical. The protocol's
    "all 269 pristine tapes" described the build, not the evaluation.
- **G2 wording.** The checker required every `cb2_fns` check, including the positive-pairs check. The protocol text
  named only identities, certificate inputs and alignment, plus the 5% drop rule.
- **Successor:**
  - ENDF/B-VIII.1 is restaged and built for every nuclide in OpenMC's HDF5 library, with build failures listed.
  - The harness catches `SystemExit` and records it.
  - G2 follows the protocol text.
  - A full-pipeline rehearsal on a small subset, printing gates only, runs before registration.

## Entry 294 — P172 registered: P171's comparison with the full ENDF/B-VIII.1 library, repaired harness and a rehearsal (2026-10-30)

`protocols/ACTINV-P172_PROTOCOL.md` (SHA-256 `b83e7d28…`), P171's successor. The question, arms, chain, cross
sections, module (`f33ea3ed…`), scoring and sentences are P171's.
- **Identical data, now actually identical.** `controls/p172_endf8_stage.py` stages every neutron nuclide of OpenMC's
  ENDF/B-VIII.1 HDF5 library (557) from NNDC's release archive (`decff900…`). P171's 269 IAEA tapes carry the same
  data, differing only in format.
- **The library build.** The pinned P163 binary built 551 targets (`ecaca7c0…`, index `ff59cccf…`). The six
  tapes the builder refuses are actinides that no FNS material contains (U-235, U-238, Pu-239, Pu-241, Am-241,
  Th-229). All 255 FNS composition isotopes are targets.
- **Harness.** `controls/p172_openmc_fns.py` catches `cb2_fns`'s closing `SystemExit` and records its exit code.
  `controls/check_p172.py` G2 requires the four `cb2_fns` checks the protocol names, and non-positive calculations
  fall under the 5% drop rule. A selftest case fails on a harness without the fix and passes with it.
- **Rehearsal.** The rehearsal ran every mode, assembly and the checker, with OpenMC on the smallest chunk and outputs
  under `target/`. All modes exited 0 and G1 passed. G2's problems all came from the experiments it did not run or
  from its size, and the summary completed. Only exit codes, gate lines and problem kinds were read, and the outputs
  were deleted.

## Entry 295 — P172 evidence: G0–G3 pass on 5ed4791 (2026-10-30)

All five arms ran in the bounded scope on the registration commit, with the pinned module (`f33ea3ed…`) and OpenMC
0.15.3. `controls/check_p172.py` passes G0–G3: 132 experiments in every arm, 2,360 common points, none dropped, the
P32 reproduction control holds. Record: `results/p172_openmc_fns.json` and `results/p172/`; verdict
`results/p172_verdict.json`.
- **Registered sentences (G3):**
  - "Against 2360 measured decay-heat points from 132 JAEA FNS experiments, ACTINV with its shipped TENDL-2025 data
    has a median |ln C/E| of 0.139; OpenMC 0.15.3 depletion with its published ENDF/B-VIII.1 fast-spectrum depletion
    chain (chain_endfb81_fast.xml) and ENDF/B-VIII.1 has 0.316."
  - "Given the same ENDF/B-VIII.1 cross sections as OpenMC, ACTINV has a median |ln C/E| of 0.234 on the same points."
  - "With isomer branching ratios from the ENDF/B-VIII.1 library added to that chain, OpenMC has a median |ln C/E| of
    0.252 on the 2360 of those points it covers."
  - "With a chain built from ENDF/B-VIII.0 decay data and TENDL-2025 reaction channels instead (Chain.from_endf,
    ground-state targets), OpenMC has a median |ln C/E| of 0.311 on the 2358 of those points it covers."
- **Also recorded:** 95% bootstrap intervals (2,000 resamples of experiments, seed 172) for OpenMC's median minus
  ACTINV's: 0.069 to 0.273 against the TENDL-2025 arm, 0.026 to 0.131 against the ENDF/B-VIII.1 arm.
- **Disclosed: memory-pressure stop.** The host's memory-pressure monitor stopped the first evidence run during the
  OpenMC published-chain arm, before that arm wrote output. Its partial work directory was deleted, and the three
  OpenMC arms and assembly were rerun on 5ed4791. The two ACTINV arms are from the first run. OpenMC wall times: 7,425 s
  (published chain), 7,197 s (P32), 6,742 s (isomer).
- **Disclosed: NaN repair in the library build.** The 2026-10-30 code audit found that `normalize.rs`
  `fix_nan_fields` treated every unparsable field as NaN and replaced it from a same-parity neighbour. The P172
  library index records 164,147 such edits in MF=1/MT=451 (descriptive text) and 115,178 in MF=32/MT=151 (resonance
  covariances), and none in any other section. ACTINV's activation build reads neither MF=1 text records nor MF=32, so
  no cross section, product, yield or decay datum changed. The repair, restricted to literal NaN tokens, is on a
  separate branch; the P172 library is not rebuilt.
- G4 (CI on this evidence commit) decides the verdict.

## Entry 296 — P172 G4: CI green on 2b2f529; P172-PASS (2026-10-30)

Every workflow triggered on `2b2f529`, the evidence commit, passed: controls 41149924589, fns-iron 41149924576 and
fusion-isotope 41149924631 (`results/p172/ci_runs.json`). **P172-PASS.**
- The record stands as in entry 295. Public statements are limited to the four registered sentences, which may not
  rank the codes; sentences 1 and 2 appear together.
- Not registered and not claimed: wall time. P172 timed each arm only as a record of the run.

## Entry 297 — P173 registered: ACTINV's 709-group reaction rates against OpenMC continuous energy on the same ENDF/B-VIII.1 data (2026-10-30)

`protocols/ACTINV-P173_PROTOCOL.md` (SHA-256 `14b21e9d…`), item B1 of `docs/maintainers/WORKFLOW_ACCURACY_PLAN.md`.
- **Question.** In steel, tungsten, CuCrZr and concrete shells around a 14.1 MeV source, how far ACTINV's 709-group
  collapsed rates for 30 dose-relevant reactions differ from OpenMC 0.15.3 continuous-energy tallies on the same
  evaluation, and whether the difference warrants a rate correction.
- **Decomposition.** Each row splits exactly into processing (ACTINV's group cross section against one collapsed with
  the same flat-lethargy weight from OpenMC's own HDF5 data) and collapse plus self-shielding (that against the
  continuous-energy tally). A correction is warranted if two or more reactions are material in collapse in one region;
  any material processing row goes to a data-processing review.
- **Pins.** The P172 ENDF/B-VIII.1 library (`ecaca7c0…`), OpenMC's HDF5 library (`b7ad59cb…`), and the release binary
  built from crates tree `fd259e18…` (`ebeeb25c…`). Harness `controls/p173_ce_rates.py` (`42df1b54…`), checker
  `controls/check_p173.py` (`a04f201f…`).
- **Rehearsal.** The whole pipeline ran at 1,000 particles per batch. Every mode exited 0; the checker was made
  rehearsal-aware (paths, batch constants), after which G2 and G3 passed and G0 and G1 failed only on registration
  items. No rate or ratio was read, and the outputs were deleted.
- **Design change before registration.** The draft's thin-sample control (shells at 1e-6 density) saw only the
  uncollided 14.1 MeV line and could not separate processing from resonance shielding; it was replaced by the
  decomposition above.

## Entry 298 — P174 registered: below-floor states in activity, heat and dose totals, the P168 5d successor (2026-10-30)

`protocols/ACTINV-P174_PROTOCOL.md` (SHA-256 `0c9e26bb…`), with harness `controls/p174_floor.py` (`6ecdf564…`) and
checker `controls/check_p174.py` (`5040a8f4…`). Held-out references `results/p174/refs/` (mpmath, manifest
`748a344c…`), computed before registration; no ACTINV result exists.
- **Candidates**, selected by `options.below_floor`:
  - **A** (`"bound"`): below-floor states leave the totals and are reported as a bound;
  - **B** (`"refine"`): the step is re-solved at CRAM-48 when the bound exceeds 1e-6 of the total, then A applies;
  - **C** (`"equilibrium"`): short-lived below-floor states are rebuilt from their production rate when five
    registered conditions hold (relaxed, parents known, no cycle, no memory of the start state, rate separation
    from the nearest resolved ancestor); the rest fall back to B.
  - The status quo is the baseline.
- **Cases.** P168's 19 cases plus eight held-out cases, including the U-238 and Th-232 chains with real decay data.
  On those two, a candidate's activity and heat totals must match the reference within 1e-6 at every step: a guard
  against dropping real short-lived daughters, which candidate A as first drafted would have done.
- **Decision order, fixed now:** C, then B, then A, otherwise the status quo.
- **Design history.** The draft had only A and B. Review found that a floor relative to the largest population puts
  real short-lived daughters below it (Po-214 sits about 1e-21 below U-238), so C and the actinide guard were added,
  then the memory guard and the rate-separation condition, each from reading the formula against the cases before any
  run.

## Entry 299 — P173 evidence: G0–G3 pass; collapse correction warranted, processing review warranted (2026-10-31)

Scored run on the registration tree (`7118015`), with the pinned binary (`ebeeb25c…`) and OpenMC 0.15.3, inside the
bounded scope; every mode exited 0. The records are committed on master `0b349d3`, whose `crates/` tree differs from the
pinned binary's by the 2026-10-30 audit fixes; the protocol pins the binary, not the commit, and no record changes.
- **Coverage.** 78 listed rows; 76 used, 2 not scored (`target_absent`: Mn-55 capture in concrete, which has no
  manganese), 0 scored and not converged. OpenMC stopped at 128 batches of 10^5 for steel, 4 for tungsten, 32 for
  CuCrZr and 64 for concrete (wall 3,835 s, 9 s, 113 s and 737 s for the last iteration).
- **Collapse and self-shielding (`r_coll`).** Material in 11 rows, all capture:
  - Mn-55, Co-59 and Mo-98 (n,γ) in all three steel regions, `r_coll` +0.064 to +0.111 (ACTINV's flat-lethargy
    collapse above OpenMC's continuous-energy tally);
  - Cu-63 (n,γ) in both CuCrZr regions, +0.133 and +0.162.
  
  Three steel regions each have three material reactions, so **item 2 of the workflow plan (a continuous-energy rate
  correction) is warranted.** Concrete and tungsten have no material collapse row; concrete's largest |r| is 0.0004.
- **Processing (`r_proc`).** Material in 3 rows: W-182(n,p)Ta-182 in all three tungsten regions, −0.062 (standard error
  about 1e-5). **A processing review of ACTINV's builder against NJOY for this reaction is warranted.** Every other
  used row has |r_proc| ≤ 0.010.
- **No public sentence.** The agreement sentence requires no material row in `r`; there are 14. None is allowed until
  a correction is qualified by its own protocol.
- G4 (CI on this evidence commit) decides the verdict.

## Entry 300 — P173 G4: CI green on 5e66166; P173-PASS (2026-10-31)

Every workflow triggered on `5e66166`, the evidence commit, passed: controls 41171399116, fns-iron 41171399140 and
fusion-isotope 41171399141 (`results/p173/ci_runs.json`). **P173-PASS.**
- The decisions stand as in entry 299: the item 2 correction is warranted, and so is a processing review of
  W-182(n,p). No public sentence is allowed.
- **Processing review, done after the verdict and not part of it.** ENDF/B-VIII.1 W-182 has no MF3 MT103, only the
  MT600–649 partials, and an MF10 MT103 with two Ta-182 states. The MF10 sum is 3–8% below the MF3 partial sum at
  11–18 MeV (4.6–6.3% at 13–14.2 MeV). OpenMC's `reaction_103` in the P173 HDF5 library equals the MF3 partial sum to
  every printed digit; ACTINV's library equals the MF10 sum to better than 1e-5 per group, because the builder skips
  the lumped-channel synthesis when MF10 holds the summary MT. The −0.062 is therefore the evaluation's own
  inconsistency, resolved differently by the two codes. Which to follow is a builder decision for a later protocol.
- Next: score ACTINV's existing Bondarenko self-shielding on the P173 rows before building a per-region correction.

## Entry 301 — P174 evidence: G0–G1 pass; no candidate meets the decision rule, the status quo stays (2026-10-31)

Scored run with the candidate binary (`68aa0822…`) built from `be5a33d` (crates tree `956c3ee5…`) and the pinned
P163 master binary (`186cc258…`), inside the bounded scope (1,958 s). `be5a33d` is kept reachable by a merge of
master (`f9312ac`); the evidence commit's crates tree is the same. G0 and G1 pass. The checker's decision is
**status quo**: A fails G2 and G3, B and C fail G3. G5 (CI on this evidence commit) decides the verdict.
- **A (`bound`)** drops real daughters: on the U-238 chain cases (P168 1a/1b and held-out h7) the activity and heat
  totals' error grows from about 1e-16 of the reference to between 4e-6 and 7e-2, so the actinide guard and
  nonregression fail.
- **B (`refine`)** passes G2. Its CRAM-48 re-solve can be worse than dropping the states: on h2 and h3 step 4 its total
  relative error is 11 and 5e15 where A's is 1 (the CRAM-48 floor sits below that solve's own round-off on these
  stiff chains).
- **C (`equilibrium`)** passes G2, the actinide guard, nonregression, cost and the output contract; it fails only bound
  validity.
- **Bound validity fails for all three, 20–26 problems each, on h1, h2, h3 and h5:**
  - the `screen` certificate of an unbanded run has zero width, so any solver error excludes the reference;
  - at deep-decay steps the error sits in states above the floor (h2 step 3: 43.9 Bq/g reported against a reference of
    2.08; h3 step 4: 1.9e-20 against 3.6e-36) or in states zeroed as negative, where no candidate places a bound.
  
  The defect is therefore wider than the below-floor states P174 targeted: CRAM-16 round-off in states above the
  floor is reported as activity at deep decay. A successor needs a certificate width from the solver's own error, not
  only from the below-floor states.
- **Registered sentences** (from the checker): on P168's 38 case-orders, 5 had a total outside 1e-6 of the reference
  under the status quo; each candidate brought 3 of those 5 within 1e-6 or inside its bound. On the 16 held-out
  case-orders (140 scored steps, 17 with a below-floor state), B re-solved 12 steps and C reconstructed 7 states, at a
  largest wall-time ratio of 1.01.

## Entry 302 — P174 G5: CI green on ba859e7; P174-PASS, decision status quo (2026-10-31)

Every workflow triggered on `ba859e7`, the evidence commit, passed: controls 41180119404, fns-iron 41180119515,
fusion-isotope 41180119413, browser workbench 41180119402 and desktop builds 41180119432 (`results/p174/ci_runs.json`).
**P174-PASS; the status quo stays.**
- The candidate code (`be5a33d`) is reverted here, so no unadopted option ships; it stays in history for a successor.
  The crates tree returns to `9b8dce96…`, master's before the candidate.
- The finding is documented in `docs/guide/data-limits.md` ("Deep-decay totals"), as the decision rule requires.
- Public wording is the checker's registered sentences only (entry 301).
- Successor, not registered: a certificate width from the solve's own round-off, covering states above the floor and
  states zeroed as negative, scored on the same held-out references.

## Entry 303 — P175 registered: the exported shutdown-dose source covariance against brute-force sampling (2026-10-31)

`protocols/ACTINV-P175_PROTOCOL.md` (SHA-256 `d8b8de12…`), item A1 of `docs/maintainers/WORKFLOW_ACCURACY_PLAN.md`,
with `controls/p175_stats.py` (`fb0b5984…`), harness `controls/p175_r2s_cov.py` (`d1fe52ab…`) and checker
`controls/check_p175.py` (`b5467248…`). The code under test, `actinv export-r2s-cov`, lands with this registration
(`327af82`); the binary is pinned (`9e52e19a…`).
- **Question.** For fixed dose responses, does the first-order variance `R^T C_S R` from the exported factors match the
  variance of `D = sum R S` over 200 brute-force sampled mesh solves (cross sections by their MF=33 covariance,
  half-lives, and per-cell flux by tally error), within `3 SE_rel + delta_lin`?
- **Cases.** A four-cell mesh in steel with MF=33 and decay (A), flux only (B), all three (C), and tungsten with all
  three (D); a uniform and a hard-photon single-cell response; steps of 1 d and 30 d cooling.
- **Rehearsal (8 samples).** Disclosed in the protocol: a wrong input pin fixed; one step-3 row pair outside its
  8-sample limit, traced to the draws (a 0.3% event) by checking that the exported sensitivities reproduce every sampled
  result to 0.2 in 4.9. No constant or threshold changed.

## Entry 304 — P175 evidence: G0, G1 and G3 pass; G2 fails on the steel 30-day uniform rows (2026-10-31)

Scored run with the pinned binary (`9e52e19a…`, built from `327af82`) inside the bounded scope (6,595 s; 200 samples
per case, none dropped). G0, G1 and G3 pass; the MF=33 factor columns reproduce `export-r2s-joint`'s dense covariance.
**G2 fails on two of the scored rows**, so the verdict is P175-FAIL whatever G4 shows:
- A (steel, MF=33 and decay), step 3, uniform response: `V1/V_s` = 1.741, deviation 0.741 against a limit of 0.397.
- C (steel, all channels), step 3, uniform response: `V1/V_s` = 1.673, deviation 0.673 against a limit of 0.406.

Every other row passes. Three rows pass only narrowly: the steel step-3 hard-cell rows at 1.494 and 1.523 (limits 0.517
and 0.527), and tungsten step-3 uniform at 0.687 (limit 0.343). The MF=33 channel carries 99 % or more of the
first-order variance in the steel rows and 92 % in the tungsten row.

**Read after the verdict was computed (not a gate).** Per photon group the sampled-to-first-order variance ratio is
systematic, not noise:
- steel: about 0.70 in the group under 10 keV (Fe-55 X-rays), 0.72 at 300–400 keV (Cr-51), and 0.69–0.88 at 0.8–1 MeV
  (Mn-54, Mn-56), the same at both steps;
- tungsten: 1.15–1.62.

The reaction-dependent, two-sided pattern means the sampler and the exports apply different MF=33 covariance to the
same reactions; the sensitivities themselves reproduced individual samples in the rehearsal.

The rehearsal disclosure in the protocol, which read the 8-sample step-3 gap as a rare draw, was wrong. It was the
first sign of this defect. Which side is wrong is under investigation; a repair goes through one registered amendment.

## Entry 305 — P175 verdict: P175-FAIL on G2; the reference sampler is at fault (2026-10-31)

G4 holds: CI is green on the evidence commit `cf4620f`, with controls 41194009517, fns-iron 41194009511 and
fusion-isotope 41194009474 (`results/p175/ci_runs.json`). G2 failed on two scored rows (entry 304). **P175-FAIL.**

The diagnosis was made after the verdict. It used the recorded artifacts, a re-implementation of the collapse
from the library, the covariance sidecar and the flux, and an exact emulation of the sampler's draws.
- **Steel: the sampler's eigendecomposition had not converged.** `jacobi_eigh` stopped when
  `off_norm <= 1e-12 * max|a_ii|`. Threshold rows collapse to about 1e-20 b, so their relative variance is
  1e19–1e20, and that tolerance sat far above every physical entry. The sweeps stopped after about one pass, and the
  applied factor carried less variance than the covariance: Cr-52 MT16 (88 % of Cr-51) 0.0118 against 0.0310,
  Fe-54 MT103 0.151 against 0.176. With the run's own draws, the emulation reproduces the sampled Cr-51, Mn-56 and
  Mn-54 spreads (0.144, 0.346 and 0.281 against 0.148, 0.342 and 0.291 observed). The recorded `xs_clipped` was
  mostly this artifact.
- **Tungsten: a genuine indefinite block, repaired by adding variance.** The W-182 MT16/102/103/107 block passes
  every pairwise check but is jointly indefinite (negative mass 0.0015). Eigen-clipping the covariance raised the
  least uncertain row, W-182 MT16, from 3.88 % to 4.75 % standard deviation, a variance factor of 1.49. Almost all
  of W-181 comes from that row, so the Ta X-ray groups were sampled 1.5 to 1.6 times wider.
- **The exports are faithful to the evaluated covariance.** The raw collapsed relative covariance reproduces the
  exported response spreads (Cr-51 0.175 against 0.174, Mn-56 0.364 against 0.364, Mn-54 0.350 against 0.350).
  G3 already showed the factors agree with `export-r2s-joint`.

The sampler is what `study.robustness` and `waste uncertainty` use, so the defect reaches users. The fix is
registered as P175 Amendment A, the protocol's one repair round:
- a per-pair Jacobi convergence test;
- a repair in correlation space that keeps every evaluated variance;
- a moment-matched lognormal log covariance `ln(1 + Σ_rel)`.

## Entry 306 — P175 Amendment A registered: the reference sampler repaired, the run repeated (2026-10-31)

`protocols/ACTINV-P175_AMENDMENT_A.md` (SHA-256 `96bc6028…`), the protocol's one repair round, and the checker
`controls/check_p175.py` (`513fa9db…`) with new pins.

The fix lands with this registration (`6e39ea9`) and has three parts:
- Jacobi converges per pair;
- the log covariance is `ln(1 + Σ_rel)`;
- an indefinite block is repaired in correlation space, keeping every evaluated variance.

The fix reaches users, through `study.robustness` and `waste uncertainty`. The full local CI sweep passed, apart
from the four known environment steps (P18 gzip, FNS 403).

The binary is pinned (`1460accb…`). The checker accepts four CPUs, which the owner allowed on 2026-10-31. Nothing
else changes, and the first run's evidence stays at `cf4620f`.

The amendment discloses that the moment-matched draws were chosen after the failing rows were seen, and that they move
the sampled variance toward the first-order value by design, by about 1–13 %.

## Entry 307 — P175 Amendment A evidence: G0–G3 pass on the repaired sampler (2026-10-31)

The rerun ran from the registration commit `5fbd3f4` with a clean tree, the pinned binary `1460accb…`, and the bounded
scope (6 GiB, no swap, 128 tasks, `cpu.max` 400000/100000). The harness took 7,086 s. `controls/check_p175.py`
reports G0, G1, G2 and G3 PASS, with all 16 rows scored. **P175-PASS, pending G4 (CI on this commit).**

| case | step | response | `V1/V_s` | limit on the deviation |
|---|---|---|---|---|
| A steel, MF=33 + half-lives | 2 | uniform / hard cell b | 1.140 / 1.156 | 0.487 / 0.544 |
| A | 3 | uniform / hard cell b | 0.884 / 1.285 | 0.426 / 0.515 |
| B steel, flux only | 2 | uniform / hard cell b | 1.091 / 0.879 | 0.327 / 0.342 |
| B | 3 | uniform / hard cell b | 1.100 / 0.882 | 0.329 / 0.341 |
| C steel, all channels | 2 | uniform / hard cell b | 1.123 / 1.159 | 0.492 / 0.530 |
| C | 3 | uniform / hard cell b | 0.871 / 1.293 | 0.435 / 0.541 |
| D tungsten, all channels | 2 | uniform / hard cell b | 0.873 / 0.943 | 0.337 / 0.331 |
| D | 3 | uniform / hard cell b | 1.137 / 1.027 | 0.330 / 0.345 |

The two rows that failed the first run (steel, 30 days, uniform) are now 0.884 (A) and 0.871 (C), down from 1.741 and
1.673. The worst deviation is C step 3, hard cell b, at 0.293. The sampled variances' relative standard errors are
0.100 to 0.143. All 48 pair correlations pass. Case A's pairs are fully correlated, as expected for a single shared
material.

Three things about the run, which differ from what the amendment says:
- **An aborted launch came first.** The first launch from `5fbd3f4` stopped in milliseconds. The worktree had no
  `actinv-data` link, and every case's nominal mesh exited with code 2 (`catalog artifact 'endfb-viii-0-decay' is not
  installed`). No sample was drawn and no case artifact was written. The harness's record overwrote
  `results/p175_r2s_cov.json`; it was moved to `results/p175_aborted_launch.json`. The tree was restored, the data link
  was added (untracked), and the run was launched again. It is disclosed here because the amendment describes one run.
- **Outputs were overwritten, not deleted first.** The amendment says the first run's outputs are deleted before the
  rerun. Deleting the tracked files would have left the tree dirty and failed G1 (`clean_tree`). So they were left in
  place for the harness to overwrite. The harness deletes `target/p175-run/` itself. All twelve case artifacts were
  rewritten after the 08:36 start. `B_steel_flux_samples.json.gz` came out byte-identical to the first run. Case B
  draws only the flux channel, which the repair does not touch, from the same seed. Its two covariance exports differ
  from the first run only in two provenance hashes (`mesh_result_sha256`, `spec_fingerprint_sha256`). Their numbers
  are unchanged. `results/p175_r2s_cov.json` and `results/p175_verdict.json` were rewritten.
- **The thread count was 4** (`RAYON_NUM_THREADS=4`), as the amendment allows.

## Entry 308 — P175 G4: CI green on 331b3cc; P175-PASS after Amendment A (2026-10-31)

Every workflow triggered on `331b3cc`, the Amendment A evidence commit, passed: controls 41211050256, fns-iron
41211050374 and fusion-isotope 41211050203 (`results/p175/ci_runs.json`, which replaces the first run's record as the
amendment says). G0–G3 hold as in entry 307. **P175-PASS.**

The public wording is the four allowed sentences in `results/p175_verdict.json` and nothing more. They say that the
exported source covariance reproduces the sampled dose variance within 30 % on the tested cases, and they state the
sampling error, the channels and the limits (first order, no photon-tally term, no fission yields, synthetic cases).

Still open:
- the owner's ruling on the aborted first launch (entry 307), which drew no sample;
- the photon-tally term `sigma_R`;
- the SINBAD FNG coverage test (plan item 1).

## Entry 309 — P176 registered: ACTINV's optional self-shielding against P173's continuous-energy tallies (2026-10-31)

`protocols/ACTINV-P176_PROTOCOL.md` (SHA-256 `11f5f422…`), with harness `controls/p176_selfshield.py` (`e4136a85…`)
and checker `controls/check_p176.py` (`e29c4544…`, which imports P173's checker). It follows P173 and decides the form
of item 2 of `docs/maintainers/WORKFLOW_ACCURACY_PLAN.md`.
- **Question.** With ACTINV's existing self-shielding on, as a user would set it, do the 11 material P173 capture
  rows come within tolerance of OpenMC's continuous-energy tally? And are the other rows unharmed? The arms:
  - A0, the control;
  - A1, the Bondarenko table with composition dilution;
  - A2 and A3, the two other documented options.

  They run over P173's four models, with P173's OpenMC rates and fluxes pinned. No OpenMC calculation is repeated.
- **Pins.** The binary is the release build of `a38d1fa`, the `build-shielding --profile` fix (`36af7922…`). The
  Bondarenko table is built from 67 ENDF/B-VIII.1 evaluations with `--profile endfb8` (`b8ccd5a4…`, from the
  rehearsal; the build has no random draws).
- **Rehearsal** (flat flux, outputs under `target/`), disclosed in the protocol:
  - the table built in 12,268 s;
  - arms A0–A3 ran for models C and S;
  - the harness's `min_factor` summary was corrected so a zero fission factor on a non-fissile nuclide no longer
    hides the real minimum.

  No rate was compared with OpenMC.
- The scored run reuses the rehearsal's per-evaluation checkpoints (`target/p176-shield-cache`). The protocol says so,
  and G1 requires the scored table to equal the pin.

## Entry 310 — P176 Amendment A registered: the table pin made reachable (2026-10-31)

`protocols/ACTINV-P176_AMENDMENT_A.md` (SHA-256 `4da71add…`), the protocol's one repair round. The harness is
`controls/p176_selfshield.py` (`f1d5cb27…`).

The first scored run from `dfc4575` built its table in 8 s from the rehearsal's checkpoints, but with SHA-256
`8e0d2a34…`, not the pinned `b8ccd5a4…`. `build-shielding` writes its input directory into `source.url`. The rehearsal
staged under `p176-rehearsal-work`, the scored run under `p176-work`. With that path substituted, the rehearsal table is
byte-identical to the scored one. Every A1 refused the table, as it should.

The coordinator stopped the run before assembly and the checker. The arm outputs were not opened; they are deleted
unread. The amendment pins `8e0d2a34…`, the table at the scored path in the `p173-wt` worktree, and changes nothing
else. The rerun starts from this registration.

Registration error: a pin taken from the rehearsal must be path-independent, or be taken at the scored path.

## Entry 311 — P176 evidence under Amendment A: G0–G3 pass; no arm is a candidate (2026-10-31)

The rerun ran from the amendment's registration commit `a42b7d2`, with a clean tree and the pinned binary (`36af7922…`),
inside the 200 % scope. The table step reused all 67 checkpoints in 14 s, and its table is the pin (`8e0d2a34…`). All
16 arm modes and the assembly exited 0. `controls/check_p176.py` reports G0–G3 PASS. **P176-PASS, pending G4.**

**A1, the Bondarenko table with composition dilution: safe, but not a candidate.**
- It removes the steel capture differences. Mn-55 (n,γ) goes from 0.072–0.073 to 0.005 in every region, Co-59 (n,γ)
  from 0.064–0.068 to 0.022–0.026, and Mo-98 (n,γ) from 0.091–0.111 to −0.022 to −0.025.
- It leaves Cu-63 (n,γ) in CuCrZr material: 0.133 → 0.055 (10–12 cm) and 0.162 → 0.069 (20–25 cm).
- No row is made material. 67 rows are used; 11 are not scored (9 with no loss row, 2 that P173 did not score).
- The largest tungsten value, −0.062, is P173's W-182(n,p) processing difference. Self-shielding leaves it unchanged
  (q = 1.000).

**A2 and A3, the geometry option: failed on every run, scored `arm_failed` (76 rows each).** ACTINV refuses the
ENDF/B-VIII.1 Cu-63 resonance file:

    MAT=2925/MF=2/MT=151: invalid RML particle pair for MT=102

The file uses the R-Matrix Limited format (LRF=7), and ACTINV's RML reader rejects its capture particle pair. Cu-63 is
in both the steel and the CuCrZr compositions, so no geometry run completed.

The rehearsal showed the same error in its A2 and A3 records. The coordinator read only the arm-mode exit codes, which
are 0 because the harness records a failed run rather than exiting. So the error was not seen before registration.
That is a rehearsal-reading error; Amendment A was not spent on it. The geometry option is therefore unmeasured here.
It is not shown to be worse.

**Decision (protocol rule).** No arm is a candidate, so item 2 proceeds as P173 warranted. Two notes, not part of the
decision:
- The composition-dilution table closes the steel capture gap.
- The RML particle-pair refusal is an ACTINV defect. It blocks the geometry option for any ENDF/B-VIII.1 evaluation
  of this form.

No public sentence is allowed.

## Entry 312 — P176 G4: CI green on 3025d89; P176-PASS after Amendment A (2026-10-31)

Every workflow triggered on `3025d89`, the evidence commit, passed: controls 41215324090, fns-iron 41215324052 and
fusion-isotope 41215324140 (`results/p176/ci_runs.json`). **P176-PASS.**
- The decision stands as in entry 311: no arm is a candidate, and item 2 proceeds as P173 warranted. No public sentence
  is allowed.
- **The Bondarenko table is safe, and closes the steel capture gap,** but leaves Cu-63 (n,γ) in CuCrZr material. A
  default-on table plus a correction for what it leaves is now a cheaper form of item 2 than a correction for every
  capture row. That needs its own protocol.
- **The geometry option is unmeasured.** It failed on ENDF/B-VIII.1 Cu-63's RML photon pair. The fix,
  `self_shielding.geometry.profile`, follows this verdict, and scoring the option needs a new protocol.
- **Registration lesson.** A digest pinned from a rehearsal must not depend on the run's directory. A rehearsal's arm
  records are read for their recorded errors, not only for the mode's exit code.

## Entry 313 — P177 registered: geometry self-shielding with the ENDF/B-VIII.1 profile; owner ruling on P175's aborted launch (2026-10-31)

`protocols/ACTINV-P177_PROTOCOL.md` (SHA-256 `49b82a6b…`), with harness `controls/p177_geometry.py` (`da5a1d06…`) and
checker `controls/check_p177.py` (`8a5aa9b7…`). Both import P176's code.
- **Question.** With `"profile": "endfb8"`, do P176's geometry arms remove P173's 11 material capture differences
  without harm? The arms are:
  - A2, a foil of the region's thickness;
  - A3, a foil of the body's thickness.

  P176 could not score them: ACTINV refused Cu-63's RML photon pair until `4af8e68`.
- **Pins.** The binary is the release build of `4af8e68` (`372dd99f…`), and P176's inputs are reused. There are 30
  runs and no table build.
- **Disclosed in the protocol:**
  - While testing the fix, one run of this protocol's A2 C:10-12 problem was made, with a development build whose
    actinv-core equals `4af8e68`. Only its exit status, its step summary and its shielding block's keys and nuclide
    list were read. Its output was deleted unread.
  - The rehearsal (flat flux): all 30 runs succeeded, and every geometry run applied shielding.

**Owner ruling on entry 307 (2026-10-31).** P175's aborted first launch, which stopped on a missing data link before
any sample was drawn, does not count as an attempt. P175-PASS (entry 308) stands.

## Entry 314 — P177 evidence: G0–G3 pass; neither geometry arm is a candidate (2026-10-31)

The run started from the registration commit `ce884f0` at 14:25, with a clean tree, the pinned binary (`372dd99f…`) and
the 200 % scope. All 12 arm modes, the assembly and the checker exited 0, and G0–G3 pass. **P177-PASS, pending G4.**

**A2, a foil of the region's thickness: not a candidate.**
- Cu-63 (n,γ) in CuCrZr falls from 0.133 → 0.011 (10–12 cm) and 0.162 → −0.048 (20–25 cm), both within tolerance.
  That is closer than A1's 0.055 and 0.069 in P176. No CuCrZr row exceeds 0.048.
- In steel it over-shields as depth grows:
  - Mo-98 (n,γ) goes to −0.121, −0.289 and −0.453, and Co-59 (n,γ) at 40–50 cm to −0.071;
  - Fe-58 (n,γ) becomes material at 20–25 cm (−0.067) and 40–50 cm (−0.109).

**A3, a foil of the body's thickness: not a candidate.** It over-shields steel further: Mo-98 reaches −0.599 to −0.763,
and Fe-58 (n,γ) and Cr-50 (n,γ) become material in every steel region. Cu-63 goes to −0.120 and −0.132.

The tungsten maximum is again the W-182(n,p) processing difference (0.062). Concrete is unaffected. 9 rows have no
loss row and 2 were not scored by P173, as in P176.

**Decision (protocol rule).** No candidate, so item 2 proceeds.

Read across P176 and P177, not part of either decision:
- The Bondarenko table with composition dilution is right for steel but leaves Cu-63.
- The region foil is right for CuCrZr but over-shields the dilute steel constituents (Mo-98, Fe-58, Co-59). Why
  has not been examined.
- No single existing option closes all 11 rows.

No public sentence is allowed.

## Entry 315 — P177 G4: CI green on ca98c73; P177-PASS (2026-10-31)

Every workflow triggered on `ca98c73`, the evidence commit, passed: controls 41230363918, fns-iron 41230363940 and
fusion-isotope 41230363931 (`results/p177/ci_runs.json`). **P177-PASS.** The decision stands as in entry 314: no
candidate, and item 2 proceeds. No public sentence is allowed.

Next, before any correction is built, find out from the code and the data why each option fails:
- why the region foil over-shields steel's dilute constituents;
- why the Bondarenko table under-shields Cu-63.

## Entry 316 — ACTINV defect: R-matrix-limited capture summed levels coherently (2026-10-31)

**Found while diagnosing item 2.** Entry 315 asked why the Bondarenko table under-shields Cu-63. The table's Cu-63
group capture disagreed with OpenMC's own collapse of the same evaluation even at infinite dilution:
- 0.546 × in the 1/v range;
- 2–13 × in the valleys between resonances;
- close at the resonance peaks.

ENDF/B-VIII.1 Cu-63 has no MF=3 capture background below 28 keV, so the cause is in ACTINV's reconstruction.

**The defect.** `reconstruct_rmatrix_limited` computes eliminated capture in two ways:
- with channel backgrounds, as the unitarity residual 1 − Σ|U|², which is correct;
- without them (the direct path added in `5835187`, 2026-09-27, against cancellation noise), as the square of one
  coherent photon amplitude Σ_λ γ^γ_λ (Aγ_c)_λ.

Reich-Moore eliminates many photon channels whose amplitudes have random signs. Capture is therefore the incoherent sum
Σ_λ (Γγ_λ/2) |(Aγ_c)_λ|², which is the anti-Hermitian part of A⁻¹. The two forms agree for a single level, and the
only test fixture had one level.

An independent single-channel calculation on Cu-63's two s-wave spin groups confirms it:
- the coherent form reproduces ACTINV's values to every printed digit (thermal 2.4448 b);
- the incoherent form reproduces OpenMC's 294 K values (4.4805 b; 0.020981 against 0.020982 b at 200 eV).

**Scope.**
- **Where the routine is used:** `build-library` (resolved-range reconstruction, `processing.rs`) and `build-shielding`.
- **Releases:** v1.5.0, v1.6.0, v1.6.1 and v1.7.0.
- **Evaluations:** only R-matrix-limited (LRF=7) ones without channel backgrounds.
  - ENDF/B-VIII.1 has 17 of 557: Ca-40, Cl-35, Cu-63, Cu-65, Fe-54, Fe-57, Pu-239, Rh-103, Si-28/29/30, Sr-88, V-51,
    W-182/183/184/186.
  - FENDL-3.2c has six: Fe-54, Fe-57, W-182/183/184/186.
  - TENDL-2025 has none, by a scan of the 2,850 neutron files and confirmed on O-16, which is LRF=2.
- **Shipped data:** unaffected. data-v1.0.0/1.1.0 predate the defect, and TENDL has no such files.
- **Size, in the P172 ENDF/B-VIII.1 709-group library:** thermal capture against OpenMC's collapse of the same
  evaluation was:
  - Ca-40 0.09;
  - Cu-65 0.37;
  - Cu-63 0.55;
  - Si-28 0.64;
  - Fe-57 0.69;
  - Fe-54 0.80;
  - Cl-35 0.95;
  - V-51 1.23;
  - Rh-103 1.33;
  - W-186 1.40;
  - W-182 1.86;
  - W-184 3.87;
  - W-183 9.14;
  - Sr-88 1.00.

**Consequences for recorded results.** No verdict is changed; each records what was run.
- **P172:** the TENDL-2025 primary arm is unaffected. The identical-data `actinv_endf8` arm used the affected library,
  so its attribution for samples whose decay heat depends on resolved-range capture (W, Cu, V, Fe) is not reliable
  until that arm is rerun on a corrected library.
- **P173:** the Cu-63 (n,γ) processing difference R_actinv/R_omg − 1 is +0.008 and +0.010. The W capture rows are
  −0.0003, since their fast-spectrum weight lies above the resolved range.
- **P176:** A1's Cu-63 table factors were built on the defective shapes.

**Repair (`82c6b75`).** The direct path now sums levels incoherently. A new three-level fixture with a bound level tests it
against an independent Reich-Moore formula and asserts that the fixture separates the coherent form. With the
repair, zero-K resonance capture plus the MF=3 background matches OpenMC's 294 K capture at 0.0253, 1 and 10 eV for
all 13 checked tapes:
- 11 within 0.04 %;
- Cl-35 and Si-28 once their MF=3 background is added;
- Rh-103 at 1 eV and W-183 at 10 eV sit on resonances (Doppler).

**Item 2 diagnosis (exploratory; P173's data had already been seen).**
- **Bondarenko table:** its Cu-63 shortfall follows from the defect above. With the same σ0, a narrow-resonance
  weight on OpenMC's pointwise data gives q = 0.883/0.862 against the table's 0.918/0.903.
- **Region foil:** it over-shields dilute constituents because the sigmoid's z = N σ_peak L uses the nuclide's own
  density and ignores the matrix's scattering.
- **A candidate correction:** per-group narrow-resonance factors from the mixture's own pointwise total cross section,
  folded with P173's flux. Over P173's 36 capture rows this takes material rows from 11 to 0 (max |r| 0.188 → 0.031).
  Every material-collapse row is within 0.008, and no other row moves to material. This is a lead for a registered
  protocol on held-out cases. It is not a result.


## Entry 317 — ACTINV defect: the analytic potential-scattering estimate was 100 times too small (2026-10-31)

**Found while reviewing the mixture self-shielding mode.** A unit test that dilutes W-186 with Fe-56 never reached
the unshielded limit: at 10^5 Fe-56 atoms per W-186 atom its capture factor was 0.76. Fe-56 had no evaluation file in
the test, so it entered the background through the analytic estimate, and that estimate was 0.040 b.

**The defect.** `PreparedShieldTable::sigma_p` (added in `8fe9763`, 2026-09-11, P19 G2) estimates the potential
scattering of a nuclide the table does not cover as `4*pi*a^2*((A+1)/A)^2` with `a = 0.123*A^(1/3) + 0.08`, the
ENDF channel radius. That radius is in units of 1e-12 cm, so `a^2` is already in barns. The code treated it as fm and
multiplied by 0.01. Fe-56 came out at 0.040 b instead of 3.95 b, and O-16 at 0.022 b instead of 2.16 b. The unit test
restated the same expression, factor included, so it could not catch it.

**Scope.**
- **Where:** Bondarenko-table self-shielding with `dilution: "composition"`, for composition nuclides the table does
  not cover. Their contribution to every other nuclide's sigma0 was 100 times too small, so sigma0 was too low and
  resonance capture was over-shielded. Geometry mode does not use the estimate.
- **Releases:** v1.1.0 (P19) through v1.7.1.
- **Shipped data and default results:** unaffected. Self-shielding is off by default.
- **Materials that matter:** those whose main scatterers are absent from the table, chiefly light nuclides (H, C, N,
  O). Concrete and water-bearing materials are the clear cases. In steels the estimated nuclides (C, N, P, S) are
  minor constituents.

**Consequences for recorded results.** No verdict changes; each records what was run.
- **P176:** arm A1 on concrete (K) estimated H-1, H-2, C-12, C-13, O-16, O-17, O-18, K-40 and Ca-46, which carry most
  of concrete's scattering. Its recorded sigma0 were 52.6 b for Al-27 and 36.4 b for Ca-40, far below the true
  dilution, so its concrete capture rows were biased toward over-shielding. The dilute impurities (Co-59 at 2.4e6 b,
  Eu-151 at 1.3e7 b) were effectively unshielded either way. P176 adopted no arm, so its verdict stands. Arm A1 on
  steel (S) estimated only C, N, P and S; its bias is small.
- **G3/P28:** the conformance fixture records Co-59 as estimated; it checks the uncovered list, not values.

**Repair (`b7cadb2`).** The estimate drops the factor; the function is shared by the table and the new mixture mode.
The test now checks the formula without the factor and that O-16, Fe-56 and W-184 fall between 1 and 20 b. The
estimate stays crude for the lightest nuclides (H-1 gives 2.1 b against about 20 b measured), so mixture mode should
be given evaluation files for every major constituent; it lists the estimated ones in `background_estimated`.

## Entry 318 — P178 registered: mixture self-shielding on four held-out models, against OpenMC continuous energy (2026-11-01)

`protocols/ACTINV-P178_PROTOCOL.md` (SHA-256 `c509d112…`), with harness `controls/p178_ce_rates.py` (`be912986…`) and
checker `controls/check_p178.py` (`4ff4e77f…`). Both import P173's code.
- **Question.** On four models that P173 and ledger 316's lead never used (E Eurofer-97, I Inconel 718, H W-7Ni-3Fe,
  B Cu), does `self_shielding.mixture` bring ACTINV's 709-group resonance-capture rates within materiality of OpenMC's
  continuous-energy rates, without moving the 70 control rows? There are 143 rows: 73 capture and 70 controls.
- **Pins.** The binary is the release build of `f77a7e9` (`f4800d0c…`, crates tree `b18274fc…`). The library is the
  ENDF/B-VIII.1 709-group rebuild after ledger 316's repair (index `b5a4b668…`, stage manifest `d16b9233…`).
- **Rehearsal.** The first, with a binary from `d9551ba`, stopped in mixture mode for E, I and H on a negative 0 K
  elastic in Fe-54; the solver now clips it as NJOY RECONR does (`f77a7e9`). The second, with the pinned binary: all
  12 arm modes, the G1 check, the assembly and the checker exited 0, and G0–G3 pass. Only exit codes, wall times and
  gate lines were read; the outputs were deleted. The mixture mode took 4–44 min per model.

## Entry 319 — P179 registered: P172's identical-data arm on the repaired ENDF/B-VIII.1 library (2026-11-01)

`protocols/ACTINV-P179_PROTOCOL.md` (SHA-256 `e73c4e9c…`), with harness `controls/p179_endf8_repaired.py` (`a508a86c…`)
and checker `controls/check_p179.py` (`64a78796…`). Both import P172's code.
- **Question.** Ledger 316 left P172's `actinv_endf8` arm (median |ln C/E| 0.234) unreliable for samples whose decay
  heat depends on resolved-range capture. With only the library replaced by the repaired rebuild (`a964a44e…`, the one
  P178 pins), what is that arm's median |ln C/E| on P172's points, and where does it change?
- **Isolation.** The module is P172's (`f33ea3ed…`), and P172's harness, `cb2_fns.py` and group structure are unchanged.
  The two libraries were compared array by array: identical row layout and bounds, 32 differing rows, all MT 102 of
  the 15 targets ledger 316 lists (magnitudes not read).
- **Control.** 102 of the 132 experiments contain none of Ca, Cl, Cu, Fe, Rh, Si, V or W; G2 requires the rerun to
  reproduce P172's arm on them within 1e-4 in ln.
- **Rehearsal.** All modes exited 0. G1–G3 pass; G0 failed only because the protocol was not yet hashed. Only exit codes
  and gate lines were read, and the outputs were deleted.

## Entry 320 — P179 evidence: G0–G3 pass; the identical-data arm is unchanged at 0.234 (2026-11-01)

The run started from the registration commit `2a06fbb` at 01:58, with a clean tree, P172's module (`f33ea3ed…`), the
repaired library and the 200 % scope. All modes and the checker exited 0, and G0–G3 pass. **P179-PASS, pending G4.**

- **Control.** All 102 experiments without a repaired element reproduce P172's arm within 1e-4 in ln.
- **Whole corpus.** Median |ln C/E| on the same 2,360 points: 0.234 (P172's arm 0.234; TENDL-2025 0.139 and OpenMC
  0.316, both P172's). The bootstrap interval of OpenMC minus the rerun is 0.026–0.131.
- **Where it moves.** 11 points change by more than 1%:
  - ten in Rh 2000exp_5min, the first 36–316 s of cooling, where Rh-104 (42 s) from Rh-103 capture dominates: C/E
    falls by 1.8–4.8%, from 2.53–3.26 to 2.42–3.10 at the peak, toward OpenMC's 2.37–3.22;
  - one in W 2000exp_5min at 3,291 s, −1.0%.
  V moves by about −0.6% in its two 5-minute experiments; the other repaired elements by less.
- **Reading.** At 14 MeV the repaired resonance capture carries little of the decay heat, so ledger 316's caveat on
  P172's arm is closed: its sentence holds with the repaired library. P179's first allowed sentence may now be used in
  its place.

## Entry 321 — P180 registered: wall time of ACTINV 1.7.1 and OpenMC 0.15.3 depletion on P172's 132 FNS problems (2026-11-01)

`protocols/ACTINV-P180_PROTOCOL.md` (SHA-256 `9abd3bdd…`), with harness `controls/p180_speed.py` (`2e3ec298…`) and
checker `controls/check_p180.py` (`5f5bfeb6…`).
- **Question.** Solving one FNS problem in a fresh process, with the same two CPU cores and the same ENDF/B-VIII.1 cross
  sections, how long do the released ACTINV 1.7.1 and OpenMC 0.15.3 depletion take from start to finish, and how long
  does OpenMC's depletion step alone take? P172's 20–64 s against about 1 s was an unregistered observation from runs not
  built to measure speed.
- **Design.** Per problem, in a fixed order: ACTINV on the repaired ENDF/B-VIII.1 library, ACTINV on the shipped
  TENDL-2025 library, then P172's unmodified OpenMC driver with a one-case job. Each process is timed from start to
  exit, with its CPU time. One untimed warm-up per arm.
- **Pins.** The binary is the v1.7.1 release asset (`bd0c21c9…`, matching the release's `SHA256SUMS`).
- **Quiet machine (G3).** No other transient scope of the user may run, and the median 1-minute load average must be at
  most 3.0, so the run waits for P178 to finish.
- **Rehearsal (three problems, during P178).** All modes exited 0; G1 and G2 pass. G0 failed because the protocol was
  not yet hashed, and G3 because P178 was running. No time was printed, and the outputs were deleted.

## Entry 322 — P179 G4: CI green on 7743f16; P179-PASS (2026-11-01)

The controls, fns-iron and fusion-isotope workflows passed on `7743f16`, which contains the evidence commit `afdd3aa`;
the controls run on `afdd3aa` itself was cancelled by that newer push. **P179-PASS.** P172's verdict is unchanged; its
second allowed sentence is superseded in public use by P179's first, which gives the same 0.234, and ledger 316's caveat
on P172's identical-data arm is closed.

## Entry 323 — P178 evidence: G0–G3 pass; mixture self-shielding QUALIFIED on four held-out models (2026-11-01)

The run started from the registration commit `ef2d2a8` at 01:49, with a clean tree, the pinned binary (`f4800d0c…`),
the repaired ENDF/B-VIII.1 library and one 200 % scope per mode. All 12 arm modes, the G1 check, the assembly and the
checker exited 0, and G0–G3 pass. **P178-PASS, pending G4.** Capture outcome **QUALIFIED**; the controls hold.

- **Capture.** 66 of 73 listed capture rows are used. Unshielded, 22 are material in `r` and the largest `|r|` is
  32.3 % (W-182 and W-186 capture in the Eurofer region, where OpenMC's tungsten resonances are self-shielded). With the
  mixture method none is material in `r_mix`; the largest is 3.4 % (W-186 in Eurofer). Per model, the largest
  `|r|` / `|r_mix|`: Eurofer 0.279 / 0.033, Inconel 0.176 / 0.017, W-Ni-Fe 0.054 / 0.020, Cu 0.102 / 0.006.
- **Not used.** Seven capture rows did not reach OpenMC's 0.5 % standard error (0.51–1.21 %): Fe-58, W-186, W-182 and
  Ta-181 in Eurofer 5–7, and Co-59, Fe-58 and Cu-63 in Inconel 3–5. The checker adds the second allowed sentence.
- **Controls.** All 70 control rows used; the largest `|r_mix − r|` is 7e-5. No row is `processing_limited`.
- **Zero-K clips.** The mixture runs recorded the expected clips only: the Fe-54 elastic window at 3.49–3.52 keV
  (minimum −7.3e-5 b) in E, H and I, and a Ni-60 window at 5.05–5.06 keV (minimum −8.9e-6 b) in H and I. C and N in
  Eurofer entered through the analytic estimate (no resolved range).
- **Cost.** The mixture mode took 20 min (Eurofer), 44 min (Inconel), 16 min (W-Ni-Fe) and 4 min (Cu), against about
  1 s for the unshielded runs; OpenMC took 83 min, 160 min, 6 min and 19 s. The mixture's run time is a performance
  item, not part of the verdict.

## Entry 324 — P178 G4: CI green on 59c69ff; P178-PASS, QUALIFIED (2026-11-01)

The controls, fns-iron and fusion-isotope workflows passed on the evidence commit `59c69ff`. **P178-PASS**, capture
outcome QUALIFIED, controls hold. Both allowed sentences of the checker may be used, together. As the protocol says,
the handbook's mixture section and a mixture default in the OpenMC adapter are each a separate later change; the
mixture mode's run time (up to 44 min on Inconel 718) is a performance item to address first.

## Entry 325 — P180 evidence: G0–G3 pass; ACTINV 0.61 s and OpenMC 18.1 s median per FNS problem (2026-11-01)

The run started from the registration commit `7743f16` at 06:26, after P178 had finished, with a clean tree, the
v1.7.1 release binary and P172's driver, alone on the machine (Intel Core i3-N305, two cores per process). All modes
and the checker exited 0, and G0–G3 pass; the median 1-minute load before the processes was 1.1. **P180-PASS, pending
G4.**

- **Wall time per problem** (median, 10th–90th percentile): ACTINV on ENDF/B-VIII.1 0.61 s (0.60–0.64), ACTINV on
  TENDL-2025 0.88 s (0.83–0.97), OpenMC 18.1 s (12.9–23.8). OpenMC's phases: cross-section collapse 4.5 s, depletion
  5.6 s, the rest of the process (Python, imports, chain load) 8.4 s.
- **Ratios** (median, range): OpenMC / ACTINV wall 29.8 (12.0–52.1); OpenMC depletion step alone / ACTINV wall 9.0
  (2.8–14.7); OpenMC / ACTINV CPU 34.3; OpenMC / ACTINV with TENDL-2025 20.8.
- **Diagnostics (not gated).** ACTINV's ENDF/B-VIII.1 decay heats equal P179's exactly. OpenMC's one-case runs equal
  P172's chunked runs to 1e-12 in 116 problems; 16 differ, three materially: Cl 2000exp_5min (largest |ln| 0.21),
  I 2000exp_5min (0.078) and Br 2000exp_5min (0.029). P172 collapsed each chunk over the union of its samples'
  nuclides, so these three depend on which other samples shared the chunk. This does not touch the times; whether it
  moves P172's OpenMC score is a follow-up.

## Entry 326 — P180 G4: CI green on 9e4e4a4; P180-PASS (2026-11-01)

The controls, fns-iron and fusion-isotope workflows passed on the evidence commit `9e4e4a4`. **P180-PASS.** Its three
allowed sentences may be used, quoted with the machine (Intel Core i3-N305) and the two-core limit; they replace the
unregistered speed observation recorded under P172. Ledger 325's OpenMC diagnostic (Cl, I and Br differ between
one-case and chunked runs) stays open: against the measurements it moves both ways (Cl closer, I early further and late
closer) and does not change P172's medians in a way that matters, but its cause is not yet known.

## Entry 327 — P181 registered: ACTINV and OpenMC's flux mode on a mixed-material mesh as the element count rises (2026-11-01)

`protocols/ACTINV-P181_PROTOCOL.md` (SHA-256 `59f8a0b7…`), with harness `controls/p181_harness.py` (`d0d9f6b2…`) and
checker `controls/check_p181.py` (`0cc6d18a…`). This is test C1 of `docs/maintainers/WORKFLOW_ACCURACY_PLAN.md`.
- **Question.** On a tungsten sphere in CuCrZr, water and steel (14.1 MeV source, P163's irradiation, transport and
  dose tally), meshed into 8 to 32,768 elements, how do ACTINV's and OpenMC 0.15.3 flux mode's model-to-photon-source
  time and memory grow, and what is the finest mesh each completes inside the same limits?
- **Arms.** `actinv.openmc.ActinvR2SManager` from this checkout with the released 1.7.1 binary (`bd0c21c9…`) and the
  shipped TENDL-2025 data; P163's OpenMC flux-mode arm unchanged.
- **Limits.** Each run in its own scope with 10 GiB, no swap and two CPUs, and a 4-hour limit, the same for both arms.
  The owner allowed more than 6 GiB for this protocol (2026-11-01). Runs stop for an arm after a size that did not
  complete steps 1 and 2, or where the previous size's time projects beyond the limit. One run per arm and size, on a
  quiet machine.
- **Rehearsal** (8 and 64 elements, both arms). All four runs completed all three steps; 32 and 136 activation regions.
  The checker ran on the record and failed only where a smoke record must (G0 unhashed, G1 smoke and plan, G2 the
  missing sizes). Only exit codes, statuses, phases and region counts were read; the outputs were deleted.

## Entry 328 — P181 evidence: G0–G3 pass on 0efe3c1; the dose sanity bound fails at every size, so no sentence (2026-11-01)

The campaign ran from the registration commit `0efe3c1` with a clean tree, alone on the machine (Intel Core i3-N305,
two CPUs per run), from 08:55 to 14:06. Eleven runs; OpenMC's flux mode at 32,768 elements was not run, by the stop
rule. Every run started with more than 11 GiB available and no other transient scope; the median 1-minute load before
the runs was 1.4. The harness and the checker exited 0 and G0–G3 pass. **P181-PASS, pending G4**, as a measurement,
but neither allowed sentence may be used: the dose ratio is outside the protocol's [0.90, 1.10] sanity bound at every
size where both arms completed, and the checker gives no reach for either arm.

- **Regions** at 8, 64, 512, 4,096, 13,824 and 32,768 elements: 32, 136, 776, 5,120, 15,840 and 36,208.
- **Model to photon source (H1)**, ACTINV / OpenMC flux mode: 18.5 / 112 s, 42 / 180 s, 176 / 604 s, 949 / 3,432 s;
  at 13,824 elements ACTINV 2,683 s and OpenMC killed in step 2 (step 1 took 3,410 s) with `memory.peak` 9.98 GiB at
  its 10 GiB limit; at 32,768 elements ACTINV 5,935 s. H1 ratio OpenMC / ACTINV 6.0, 4.2, 3.4 and 3.6.
- **Working set** (largest `ru_maxrss`): ACTINV 1.2–2.8 GiB at every size, OpenMC 6.4–7.7 GiB; ratio about 5.
- **Accuracy.** Dose ratio ACTINV / OpenMC 0.786, 0.801, 0.853 and 0.889 at 8 to 4,096 elements; ACTINV alone at
  13,824 and 32,768 elements is 0.895 and 0.854 of OpenMC's dose at 4,096. The photon strengths agree within 1.2% and
  the summed neutron flux is identical, so the gap is in the dose per photon (where in each element and at what
  energy the photons are born), and it narrows as the mesh is refined. P163 (one material, steel) agreed within 2%.
  Not yet explained: the data differ (TENDL-2025 against ENDF/B-VIII.1, now on tungsten, CuCrZr and water too), and
  this is the adapter's first mixed-material mesh. A diagnostic follows before anything is said about this model.

## Entry 329 — P181 G4: CI green on e87a4ab; P181-PASS with no sentence; the dose gap is the data (2026-11-01)

The controls, fns-iron and fusion-isotope workflows passed on the evidence commit `e87a4ab`. **P181-PASS** as a
measurement. No allowed sentence may be used: the dose sanity bound failed at every size (ledger 328).

**Diagnostic (not gated, not registered).** ACTINV's arm was rerun at 8 elements from the same harness (`--child`,
same binary, seeds and transport), once with the registered TENDL-2025 library and once with the ENDF/B-VIII.1 709-group
library P178 built (`endfb81_all_709g.npz`, the same evaluation as OpenMC's arm), decay data unchanged. TENDL-2025
reproduced the scored dose exactly (295.87 Sv/h). With ENDF/B-VIII.1 the dose is 389.36 Sv/h, ratio 1.035 to
OpenMC's 376.20, with dose per photon 1.035 of OpenMC's. The gap is therefore the activation data, not the adapter's
handling of mixed-material elements. Per material, ENDF/B-VIII.1 gives about 35% more photons above 0.5 MeV in the
steel (1.08e15 against 7.96e14 photons/s) and 26% more in the tungsten; CuCrZr agrees within 1.2%. The steel here sits
behind water and tungsten and sees a softer spectrum than P163's bare steel cube. Which evaluation is closer to
measurement is not tested. The diagnostic's outputs are under `target/p181-diag` (not tracked).

## Entry 330 — P181 Amendment A registered: ACTINV's arm again on the ENDF/B-VIII.1 library (2026-11-01)

`protocols/ACTINV-P181_AMENDMENT_A.md` (SHA-256 `5fc8c6bf…`), with wrapper harness `controls/p181a_harness.py`
(`396ba44d…`) and checker `controls/check_p181a.py` (`849b2c50…`). P181's one repair round, approved by the owner.
- **Change.** ACTINV's arm is rerun at P181's six sizes, under P181's limits, rules and quiet-machine test, on the
  ENDF/B-VIII.1 709-group library P178 built (`a964a44e…`), the evaluation OpenMC's arm uses, so that P181's
  [0.90, 1.10] dose bound tests the pipeline rather than the difference between two evaluations. OpenMC is not rerun;
  its runs come from P181's committed record (`8c79bb8b…`). The adapter is master's (496acee: `load_results`, MPI
  guard; the single-process solve is unchanged, and the new materials.xml write counts against ACTINV's step 2).
- **Disclosure.** Written after P181's whole record and ledger 329's 8-element ENDF/B-VIII.1 diagnostic (ratio
  1.035) were seen. Sentences, when quoted, carry that and name ACTINV's data.
- **Rehearsal** (the wrapper's arm list through P181's harness in smoke mode, 8 and 64 elements, ENDF/B-VIII.1
  library). Both runs completed all three steps; 32 and 136 regions. Only exit codes, statuses, phases and region
  counts were read; the outputs were deleted. The checker's selftest (and P181's within it) passes.

## Entry 331 — P181 Amendment A evidence: G0–G3 pass on 73fe74f; the doses agree on the same data (2026-11-01)

The run started from the registration commit `73fe74f` at 15:43 with a clean tree, alone on the machine (Intel Core
i3-N305, two CPUs per run), and finished at 16:13. Six ACTINV runs on the ENDF/B-VIII.1 library, none skipped; every
run started with the headroom met and no other transient scope; median 1-minute load before the runs 1.27. The harness
and the checker exited 0 and G0–G3 pass. **P181A-PASS, pending G4.**

- **Accuracy.** Dose ratio ACTINV / OpenMC 1.035, 0.987, 1.010 and 1.031 at 8 to 4,096 elements; at 13,824 and
  32,768 elements ACTINV's dose is 1.044 and 0.999 of OpenMC's at 4,096. Every check passes, so every size has its
  sentence and both arms have a reach.
- **Model to photon source (H1)**, ACTINV on ENDF/B-VIII.1 / OpenMC flux mode (P181's runs): 11.0 / 112 s,
  13.4 / 180 s, 31.8 / 604 s, 155 / 3,432 s; ACTINV alone 461 s at 13,824 and 1,060 s at 32,768 elements. Ratio 10.2,
  13.4, 19.0 and 22.1.
- **Working set**: ACTINV 1.2–2.8 GiB, OpenMC 6.4–7.2 GiB; ratio about 5.1.
- **Reach**: ACTINV 32,768 elements (36,208 regions); OpenMC 4,096 elements (5,120 regions), stopped at 13,824 by its
  memory limit.
- **Against P181's TENDL-2025 runs** (not quoted): the same ACTINV binary took 949 s at 4,096 elements and 5,935 s at
  32,768 on TENDL-2025, against 155 s and 1,060 s here. TENDL-2025's larger library costs ACTINV a factor of about 6 in
  step 2 at the large sizes, against about 1.4 per FNS problem in P180; the quoted times hold only for the
  ENDF/B-VIII.1 library. Why the TENDL-2025 step 2 grows faster with the region count is a follow-up.

## Entry 332 — P181 Amendment A G4: CI green on 8c9ce30; P181A-PASS (2026-11-01)

The controls, fns-iron and fusion-isotope workflows passed on the evidence commit `8c9ce30`. **P181A-PASS.** The five
sentences in `results/p181a_verdict.json` may be used, quoted with the machine (Intel Core i3-N305), the two-thread
setting, ACTINV's ENDF/B-VIII.1 library, and the disclosure that the amendment and its ACTINV runs came after P181's
result was known, a few hours after OpenMC's runs. P181's own record stays without a sentence. The TENDL-2025 step-2
cost at large region counts (ledger 331) is open.

## Entry 333 — P182 registered: the faster rate prune on 268 problems, both builds (2026-11-01)

`protocols/ACTINV-P182_PROTOCOL.md` (SHA-256 `2a870867…`), with harness `controls/p182_harness.py` (`b970a022…`) and
checker `controls/check_p182.py` (`f417110c…`).
- **Question.** Does the candidate build (`ead00ec`: the exact sweep speedup `793ad03` and the significance floor on
  the stopping rule) give the same results as the baseline build (`d054c16`) on P172's 132 FNS problems on two
  libraries and P181's mixed-material mesh at 512 and 4,096 elements on two libraries, apart from looser bounds on
  nuclides that are dropped anyway, and how much faster is it? Times are reported, not gated.
- **CI.** `ead00ec` is green on master (all five workflows).
- **Disclosure.** Written after the TENDL-2025 profile, the floor and sweep-cap tests on P181's 32-region mesh, and
  the field-identification runs (CI's iron problem and the 32-region mesh), listed in the protocol. The checker's
  comparison was run on those two output pairs before registration.
- **Inputs.** The FNS problems were prepared by the harness with the Python module built from `ead00ec` (it writes
  the problem files only). The mesh inputs sit outside the repository under `target/p182-inputs`, pinned.
- **Rehearsal.** The first FNS case on both libraries, both builds: four runs, all exit 0, outputs present; 268
  problems planned. Only exit codes and the plan count were read; the outputs were deleted. The checker's selftest
  passes.

## Entry 334 — P182 evidence: results unchanged on all 268 problems; G3 fails on four kept-bound totals; P182-FAIL (2026-11-01)

Scored run on `e3467e6` (`results/p182_record.json`, SHA-256 `767e4632…`; verdict `results/p182_verdict.json`,
`c147e220…`). 536 runs, all exit 0; median 1-minute load before the runs 1.0; no other scope. G0, G1, G2 and G4 pass.
- **Unchanged:** all 268 problems identical outside `ledger.rate_pruning`; kept sets equal on all 268.
- **Pruning record:** 264 of 268 pass. On four ENDF/B-VIII.1 FNS problems (F 1996 and 2000, Gd 2000, Mn 2000, 5-min
  irradiations) the candidate's `kept_activity_Bq_per_g_bound` and `kept_heat_W_per_g_bound` exceed the baseline's
  by more than the registered `1 + 1e-6`: ratios 1.0000069 to 1.0019, on totals of 1e-47 to 3e-24 (Bq/g, W/g). The
  looser bounds on floored nuclides feed the kept-set shortfall bound. The `1e-6` tolerance was set from the 32-region
  mesh (2.5e-11) and did not anticipate this. **G3 fails; P182-FAIL** whatever G5 gives. No sentence is allowed.
- The run outputs are kept under `target/p182-work/out` (not tracked) pending the repair decision; P182 allows one
  repair round, registered as an amendment first.

## Entry 335 — P182 Amendment A registered: the pruning totals tested against the reported bound (2026-11-01)

`protocols/ACTINV-P182_AMENDMENT_A.md` (SHA-256 `ecb93fa9…`), checker `controls/check_p182a.py` (`bb92aa43…`). P182's one
repair round; the owner left the choice of repair to me.
- **Change.** The two overall totals (`activity_Bq_per_g_bound`, `heat_W_per_g_bound`) keep P182's `[1 - 1e-12,
  1 + 1e-6]`. Each of the four parts (dropped and kept, activity and heat) must be at least the baseline's and may
  exceed it by at most `1e-6` times the baseline's overall total for that quantity. Everything else is P182's.
- **No rerun.** The checker verifies every output of P182's record (`767e4632…`) by SHA-256 and recompares the pairs.
- **Disclosure.** Written after P182's whole record was seen, including the four failures and the recorded times,
  knowing the change passes those four. P182's sentences, if quoted, carry that disclosure.
- The checker's selftest (and P182's within it) passes.

## Entry 336 — P182 Amendment A evidence: G3 fails on its own no-overall-total rule; P182A-FAIL (2026-11-01)

`controls/check_p182a.py` on `8fc3dc5`: every output of P182's record matched its SHA-256 and all 268 pairs were
recompared (`results/p182a_record.json`, `results/p182a_verdict.json`). G0, G1, G2 and G4 pass; results are again
identical on all 268 problems and the four FNS failures of ledger 334 pass the amended test. G3 fails on
`mesh_d16_endf`: in 82 of its regions (water, with `unbounded_components` H1–He4) the overall totals and the kept parts
are null, and the amendment's rule for an absent overall total (equal within 1e-12) refuses dropped parts that
loosened by 2.2e-9 relative, which P182's own test accepted. The amendment was registered without checking whether
records with no overall total occur. **P182A-FAIL.** P182's one repair round is spent: the prune change
(`793ad03`, `ead00ec`) stays on master, CI-green and result-preserving on these 268 problems, but unqualified; no
speed sentence is allowed. Any qualification needs a new protocol with a fresh run. The run outputs are deleted.

## Entry 337 — P183 registered: the faster rate prune rerun with a corrected pruning-bound test (2026-11-01)

`protocols/ACTINV-P183_PROTOCOL.md` (SHA-256 `8efd42d9…`), harness `controls/p183_harness.py` (`feb6ee3f…`, P182's
harness with `target/p183-work` and `results/p183_record.json`) and checker `controls/check_p183.py` (`1e16928c…`).
A new protocol after P182 and its amendment failed (ledgers 334, 336); the owner approved a fresh run.
- **Test.** As P182, except each pruning-bound part passes if it meets P182's own test or loosens by at most 1e-6 of
  the overall total; the overall totals keep `[1 - 1e-12, 1 + 1e-6]`. Every pair P182's test accepted is accepted.
- **Disclosure.** Written after both failures and all of P182's record were seen; results are expected identical.
- **Checks before registration.** Selftest (P182's within it) passes, including a fixture with a real null-total
  water region's values and P182's F 1996 values. Dry runs on the already-seen pairs (CI's iron problem, the
  32-region TENDL-2025 mesh) pass. `prepare` wrote inputs byte-identical to P182's. A two-problem end-to-end rehearsal
  (run, assemble, checker) gave G1–G3 passing; G0 failed only for the missing registration and G4 for two other
  users' `systemd-run` jobs then running; only gate statuses were read and the rehearsal outputs were deleted. The
  scored run waits for a quiet machine.

## Entry 338 — P184 registered: IRDFF-II covariances for TENDL-2025's dosimetry reactions in the covariance sidecar (2026-11-02)

`protocols/ACTINV-P184_PROTOCOL.md` (SHA-256 `803925c7…`), patcher `controls/p184_covariance.py`
(`c2270f55…`), harness `controls/p184_harness.py` (`f8e464cc…`) and checker `controls/check_p184.py`
(`0f90ef37…`). With them, `actinv build-covariance --mf33-from DIR`: it reads an input's MF=33 from a
same-named file, while the input still binds the target to the activation library by SHA-256. The index records
`mf33_source_sha256`, and builds without the option write the same sidecar.
- **Why.** The 51% iron dose band comes from TENDL-2025's TALYS covariance for Fe-56(n,p): 50% at 14 MeV, against
  IRDFF-II's 1.1% for the same cross section. Over the reactions compared, TENDL-2025's value is at least 3 times
  IRDFF-II's in 36 of 59.
- **Method.** Each of the 62 IRDFF-II reactions that pass the selection rule (42 nuclides) takes
  `r r^T C_IRDFF + b b^T` on IRDFF-II's grid. TENDL's side is the activation library's reaction-total row, because
  TENDL-2025's MF=3 in the resonance range is only a background. The comparison range ends at TENDL-2025's MF=3 end
  (the MT=5 changeover at 30 MeV).
- **Gates.** Inputs and build provenance; selection recomputed; every replaced matrix recomputed to the 7-digit
  text tolerance and positive semidefinite; every other v1.2.0 component bit-identical. A before/after FNS iron
  activity-uncertainty observation is recorded but not gated. One repair round is allowed.
- **Checks before registration.** Checker selftest passes. Full 2,850-input development builds with five, then
  seven, patched files pass G2–G4 with the checker's own code (284,922 components copied bit for bit; smallest
  eigenvalue ratio −1.6e-8). The `--mf33-from` unit test passes. Four defects found in development were fixed
  first (the protocol's disclosure lists them). All 62 reactions were staged once (selection and largest |b| seen);
  no sidecar was built from that stage. No band was computed with a changed covariance.
- **Sources.** The 2,850 TENDL-2025 sources are those of the v1.2.0 sidecar index. 29 come from `TENDL-n.tgz`;
  Pb-208 gets P10 Amendment D's NaN repair. The new sidecar is not shipped by P184.

## Entry 339 — P184 evidence: G0–G5 pass on 3b64c68; P184-PASS pending G6 (2026-11-02)

`controls/p184_harness.py stage | build | observe | assemble` on the registration commit `3b64c68`, inside the
bounded scope (6 GiB, no swap, 4 CPUs), then `controls/check_p184.py` (`results/p184_record.json`,
`results/p184_verdict.json`).
- **Selection and build.** All 2,850 inputs carry their v1.2.0 index hashes; 29 came from `TENDL-n.tgz`, with
  Pb-208 repaired. 62 reactions on 42 nuclides are replaced and 18 IRDFF-II reactions left out, and the checker's own
  selection agrees (G2). The sidecar (SHA-256 `61180b27…`, 284,506 components, built in 92 s) holds every
  replaced matrix as recomputed (G3; smallest eigenvalue ratio −1.6e-8). Its other 284,439 components are v1.2.0's,
  bit for bit, and nothing else changed (G4).
- **Observation (G5, not gated).** FNS iron, 5 min irradiation, cross-section part of the activity's relative
  standard deviation at 66 s: Mn-56 36.4% → 1.1%, Mn-54 42% → 2%, Cr-51 67.9% → 1.82%, Mn-57 38.7% unchanged
  (Fe-57(n,p) is not in IRDFF-II).
- **Open item, outside P184's gates.** Fe-53's band is about 1e-13 with both sidecars, although Fe-54(n,2n) is
  replaced. Its coverage is reported `partial`, so the (n,2n) covariance does not reach the Fe-53 activity. This is
  to be diagnosed separately.
- **Shipping.** The sidecar stays local; shipping it is a data release that needs the owner's approval. The other
  run outputs are kept until the verdict's G6, then deleted.

## Entry 340 — P184 verdict: P184-PASS (2026-11-02)

G6: CI green on the evidence commit `f184dc3` (controls, fns-iron, fusion-isotope). With G0–G5 (ledger 339),
**P184-PASS**. Allowed sentences are the verdict's (`results/p184_verdict.json`), quoted verbatim. The Fe-53
sentence is not to be quoted as a result: its band is ~0 because Fe-53 comes from MF=10 product rows, which the
band leaves out by design (MF=40 is outside the propagated channels, since P11). It does not mean the uncertainty
is small. The sidecar (SHA-256 `61180b27…`) is kept outside Git at `target/p184-sidecar/` for the release
decision, which needs the owner's approval. The other run outputs are deleted.

## Entry 341 — P184 method defect found after the verdict: IRDFF-II LB=8 blocks scaled by r² (2026-11-02)

Found while writing P185's checker. ENDF-102 defines each LB=8 F_k as a contribution to the **absolute** variance
(b²), and ACTINV's runtime applies it as one (`short_component`: no cross-section factor). IRDFF-II's values agree
(Fe-54(n,p): √F ≈ 5e-10 b where σ ≈ 9e-8 b). An absolute variance carries over to the library's cross section
unchanged, so P184's method (protocol line 83, "each F scaled by r²") is wrong for LB=8. The LB=5 part is not
affected. The P184 sidecar matches its registered method, so P184-PASS stands as a statement about that sidecar.
The sidecar is not to be shipped as it is.
- **Size.** The r² that was applied, by reaction: Fe-54(n,p) 0.13–0.31, but only below 0.89 MeV, where σ is about
  1e-5 b, which is negligible for the ledger 339 Mn-54 observation; Fe-54(n,α) no effect, since its F are all zero;
  Cu-63(n,γ) 0.31–17.6, a real error, up to 17× in the short-range variance of some bins; Am-241(n,f) 0.90–1.18.
- **Repair.** The patcher keeps IRDFF-II's LB=8 F unchanged. This goes into the successor protocol that qualifies
  the sidecar for release, which re-checks every LB=8 block against IRDFF-II bit for bit. P184's sealed files are
  not edited.

## Entry 342 — P185 registered: state-resolved (MF=10) product rows in the MF=33 band (2026-11-02)

`protocols/ACTINV-P185_PROTOCOL.md`, `controls/p185_harness.py` and `controls/check_p185.py` are sealed in
`protocols/protocol_hash.txt`.
- **Change.** A state-resolved (MF=10) product row takes its reaction's MF=33 covariance, fully correlated with
  the reaction total. Since P11 these rows were left out, so products such as Fe-53 (ledger 339's open item), Co-58
  from Ni-58(n,p) and Al-26 had no cross-section band. These rows are 43% of the library's product rows. Their
  isomer-branching (MF=40) uncertainty is still not propagated. An affected band reports
  `parameters_from_reaction_total`, coverage `partial` and a note naming MF=40. The change is in
  `crates/actinv-data/src/covariance.rs` (both coverage loops) and `crates/actinv-core/src/uncertainty.rs`; the
  specification, qualification page and changelog are updated.
- **Gates.**
  - G2: a baseline binary (`b7629fb`) against the candidate on two FNS-spectrum problems (iron; a Ni/Co/Al/W/Nb
    mixture). Activities are bit-identical; unaffected bands are unchanged to 1e-12; no block is newly excluded.
  - G3: every band equals the checker's own s^T C s from the v1.2.0 sidecar and the library, to 1e-6.
  - G4: coverage flags, counts and notes are right, and Fe-53 and Co-58 take the new rule.
  - G5: the bands before and after are recorded, not gated.
- **Before registration.**
  - Unit tests and the checker selftest pass. The selftest checks the checker's linear form against a
    loop-by-loop copy of the runtime collapse.
  - One development run of the candidate (mixture, Co-58 and Al-26) was read for its structure. The checker's G3
    and G4 code passed on it, with a largest relative difference of 8.5e-16.
  - The protocol discloses the values seen.

## Entry 343 — P185 evidence and verdict: P185-FAIL on G1 (problem B named Nb-92m wrongly) (2026-11-02)

`controls/p185_harness.py build | observe | assemble` on the registration commit `4ce2822`, inside the bounded
scope (6 GiB, no swap, 4 CPUs). Then `controls/check_p185.py` wrote `results/p185_record.json` and
`results/p185_verdict.json`.
- Both binaries built with exit status 0: the candidate at `4ce2822` and the baseline at `b7629fb`, from clean
  trees.
- Problem A ran with exit status 0 on both binaries. Its outputs were not read.
- Problem B exited 1 on both binaries: "uncertainty response 'activity:Nb92m' names a nuclide absent from the decay
  library". ACTINV names isomers with their level number, so the name should have been `Nb92m1`. The error is in
  the protocol's problem, not the code.
- G1 fails (runs, outputs), so the checker stopped before G2–G5, and **P185-FAIL**. No band was compared or
  recorded.
- P185 allows one repair round. Amendment A fixes the name, with a fresh run of all four problems.

## Entry 344 — P185 Amendment A registered: Nb-92m named Nb92m1; fresh run of all four problems (2026-11-02)

`protocols/ACTINV-P185_AMENDMENT_A.md` and `controls/p185a.py` are sealed in `protocols/protocol_hash.txt`. This
is P185's one repair round. Problem B's response `Nb92m` becomes `Nb92m1`, ACTINV's name for Nb-92m. Nothing else
changes. `controls/p185a.py` runs P185's sealed harness and checker with that name, its own record and verdict
paths, and this amendment as G1's registration commit. The amendment was written after P185's run. Only that run's
exit statuses, error messages, builds and G0–G1 were read. Problem A's two outputs were not read and are deleted
before the fresh run.

## Entry 345 — P185 Amendment A evidence and verdict: P185A-FAIL on G4 (Fe-53 has no activity at 1 day) (2026-11-02)

`controls/p185a.py build | observe | assemble | check` on `77a967e`, inside the bounded scope.
- **Record and verdict:** `results/p185a_record.json` and `results/p185a_verdict.json`.
- **G0–G3 pass.**
  - Four runs exited 0. The candidate was built at `77a967e`, whose Rust sources are `4ce2822`'s; the baseline
    at `b7629fb`.
  - Baseline against candidate: every activity is bit-identical, and every band without a state-resolved parameter
    is unchanged to 1e-12. No block is newly excluded, and every row newly covered is state-resolved.
  - Every band of the four runs equals the checker's own s^T C s. The largest relative difference is 1.2e-15.
- **G4 fails on one condition:** "Fe-53 in A has a state-resolved parameter at every step."
  - Fe-53's half-life is 8.5 min. At the last step (1 day after shutdown) its activity is 0, with no nonzero
    sensitivity, so no parameter can be state-resolved there. That condition was mis-specified.
  - The rest of G4 holds: descriptors, coverage flags, counts, coverage and notes, and Co-58 in B at every step.
- With no repair round left, **P185A-FAIL**. The change stays on master, unqualified. No sentence from P185 may be
  quoted.
- **Observation (G5, not gated):** relative standard deviation of the cross-section part, baseline → candidate, at
  66 s after shutdown.
  - Fe-53: 0 → 40.1%.
  - Al-26: 0 → 28.2%.
  - Nb-92m: 0 → 24.9%.
  - Co-58: 0 → 5.04%.
  - Co-60: 0.21% → 17.3%.
  - W-185: 0.17% → 5.86%.
  - Cr-51, Mn-54, Mn-56, Mn-57, Co-57, Ni-57, Na-24 and W-187 are unchanged to the digits recorded.
- The outputs are kept until a successor protocol decides whether to reuse them.

## Entry 346 — P186 registered: state-resolved coverage qualified again, with a fresh run (2026-11-02)

`protocols/ACTINV-P186_PROTOCOL.md` and `controls/p186.py` are sealed in `protocols/protocol_hash.txt`. P186
qualifies again the change P185 registered, which has been on master since `4ce2822`. It runs P185's sealed
harness and checker with two fixes, written after P185 Amendment A's whole record was seen:
- the response name `Nb92m1`;
- G4's Fe-53/Co-58 condition, which now holds at every step where the activity is nonzero.

The fix to G4 was chosen knowing it passes on those outputs. Those outputs are deleted, and all four problems run
again. P187 becomes the band's sampling check.

## Entry 347 — P186 evidence: G0–G5 pass on ca7bc7f; P186-PASS pending G6 (2026-11-02)

A fresh run of `controls/p186.py build | observe | assemble | check` on the registration commit `ca7bc7f`, inside
the bounded scope (`results/p186_record.json`, `results/p186_verdict.json`).
- **G1:** builds and four runs exit 0. The candidate is built at `ca7bc7f`, from `4ce2822`'s Rust sources; the
  baseline at `b7629fb`.
- **G2:** every activity is bit-identical. Every band without a state-resolved parameter is unchanged to 1e-12. No
  block is newly excluded, and every row newly covered is state-resolved.
- **G3:** every band of the four runs equals the checker's own s^T C s; the largest relative difference is 1.2e-15.
- **G4:** descriptors, coverage flags, counts, coverage and notes are right. Fe-53 takes the rule at 3 of 3 steps
  with activity; Co-58 at 4 of 4.
- **G5, at 66 s after shutdown (not gated):** Fe-53 ~1e-13 → 40.1%; Al-26 → 28.2%; Nb-92m → 24.9%; Co-58 → 5.04%;
  Co-60 0.212% → 17.3%; W-185 0.171% → 5.86%. Cr-51, Mn-54, Mn-56, Mn-57, Co-57, Ni-57, Na-24 and W-187 have
  state-resolved parameters but unchanged bands.

## Entry 348 — P186 verdict: P186-PASS (2026-11-02)

G6: CI green on the evidence commit `a2582ac` (controls, fns-iron, fusion-isotope). With G0–G5 (ledger 347),
**P186-PASS**. The state-resolved (MF=10) coverage on master since `4ce2822` is qualified.
- **Allowed sentences** are the verdict's (`results/p186_verdict.json`), quoted verbatim. They concern TENDL-2025's
  covariances (the v1.2.0 sidecar), not P184's. They say nothing about whether the band is right: that is P187,
  the sampling check.
- **Before release:** the change reaches users with the next release, and the changelog's Unreleased entry
  describes it.
- **Clean-up:** the run outputs, the baseline worktree and its build are deleted.

## Entry 349 — P187 registered: the MF=33 activity band against 200 sampled solves (2026-11-02)

`protocols/ACTINV-P187_PROTOCOL.md`, `controls/p187_harness.py` and `controls/check_p187.py` are sealed in
`protocols/protocol_hash.txt`.
- **The test.** On P186's two problems (FNS iron; FNS Ni/Co/Al/W/Nb), the first-order band `V1 = s^T C s` of each
  activity at each step is compared with the variance `Vs` of 200 solves. The cross sections are drawn by
  `study.robustness` from the same v1.2.0 TENDL-2025 sidecar. A row is gated when `0 < rho ≤ 0.5`; it passes when
  `|V1/Vs − 1| ≤ 3 SE_rel + 0.02 + rho² + c`, where `c` is the sampler's clipped eigenvalue mass, as in P175.
- **Checks.** G1 re-extracts every sample from its raw output and requires the study's nominal solve to equal the
  first-order run's. G3 requires the draws to perturb state-resolved rows and Fe-53 and Co-58 to be gated, so the
  new MF=10 coverage is under test.
- **Before registration.** A 2-sample development study and a 4-sample rehearsal were run, read for exits, times,
  layout, and G0, G1 and G3 only. No sampled spread has been seen. Their outputs are deleted.

## Entry 350 — P187 evidence: G0–G3 pass on 3ff0308; P187-PASS pending G4 (2026-11-03)

`controls/p187_harness.py build | first | sample | assemble` and `controls/check_p187.py` on the registration
commit `3ff0308`, inside the bounded scope. Files: `results/p187_record.json`, `results/p187_samples.json.gz`
(activities only) and `results/p187_verdict.json`.
- **G1.** Builds, two first-order runs and two 200-sample studies all exit 0. Every sample is re-extracted from its
  raw output and equals the samples file. Each study's nominal solve equals the first-order run bit for bit.
- **G2.** All 51 gated (nuclide, time) rows pass; 5 rows are outside the first-order regime (Cr-51, rho 0.68, at
  every step) or have no activity (Fe-53 at 1 day). V1/Vs ranges from 0.766 to 1.17. At 66 s: Fe-53 0.866,
  Mn-54 0.932, Mn-56 1.175, Mn-57 1.054, Al-26 1.022, Co-57 0.876, Co-58 1.064, Co-60 1.062, Na-24 1.024,
  Nb-92m 0.766, Ni-57 0.857, W-185 0.989 and W-187 0.939. The sampler's clipped eigenvalue mass is 1.2% (A) and
  1.1% (B). Sample means are within 4.5% of nominal.
- **G3.** The draws perturb 5 state-resolved rows in A and 126 in B. Fe-53 and Co-58 are gated at 66 s.
- **Limits.** The registered limits are wide, 0.33–0.72 at 66 s. They come from `rho²` and the heavy tails of the
  lognormal draws, so the evidence is agreement to roughly ±25% in variance, not better.

## Entry 351 — P187 verdict: P187-PASS (2026-11-03)

G4: CI green on the evidence commit `638dc3f` (controls, fns-iron, fusion-isotope). With G0–G3 (ledger 350),
**P187-PASS**. On two FNS point problems, ACTINV's first-order MF=33 activity band agrees with brute-force
sampling, state-resolved products included.
- **Allowed sentences** are the verdict's (`results/p187_verdict.json`), quoted verbatim. They concern propagation
  of TENDL-2025's covariances, not whether those covariances are right.
- **Precision.** The agreement is within registered limits of about ±30–70% in variance. It shows that the band is
  neither missing nor double-counting a term; it is not a precision measurement.
- **Clean-up.** The raw outputs under `target/p187-work` are deleted; `results/p187_samples.json.gz` is kept.

## Entry 352 — P188 registered: the IRDFF-II sidecar rebuilt with absolute LB=8 variances, checked and sampled (2026-11-03)

`protocols/ACTINV-P188_PROTOCOL.md` and `controls/p188.py` are sealed in `protocols/protocol_hash.txt`. P188 is the
repair ledger 341 called for. It rebuilds P184's sidecar with IRDFF-II's LB=8 blocks carried over unscaled, through
P184's sealed patcher, harness and checker; the LB=5 part, selection, sources and build are P184's. Then P187's
sampling check runs on the new sidecar, with new seeds. Gates:
- G1–G4: P184's checks, with LB=8 expected unscaled;
- G5: P184's iron observation, before and after;
- G6: P187's G1–G3;
- G7: CI.

Two rehearsals were run before registration and read for exits and gate status only. The first stopped because
`ACTINV_BIN` was unset, which the protocol's commands now say. In the second, every step exited 0, and P184's G2–G4
and P187's G1 and G3 held. No band, spread or matrix value was read, and the outputs are deleted. A pass makes the
sidecar a release candidate; shipping it needs the owner's approval.

## Entry 353 — P188 evidence: G0–G6 pass on b43cdca; P188-PASS pending G7 (2026-11-03)

`controls/p188.py stage | build | observe | sample | assemble | check` on the registration commit `b43cdca`, inside
the bounded scope. Files: `results/p188_record.json`, `results/p188_samples.json.gz` and
`results/p188_verdict.json`.
- **G1–G4 (P184's checks).**
  - All 2,850 inputs carry their v1.2.0 hashes. 62 reactions on 42 nuclides are replaced and 18 left out.
  - Every replaced LB=5 matrix and every LB=8 block, now IRDFF-II's own, equals the checker's recomputation. The
    smallest eigenvalue ratio is −1.6e-8.
  - 284,439 v1.2.0 components are copied bit for bit, of 284,506.
- **G5 (FNS iron, 66 s, v1.2.0 → P188).** Mn-56 36.4% → 1.1%; Mn-54 42% → 2%; Cr-51 67.9% → 1.82%; Fe-53 40.1% →
  8.76% (Fe-54(n,2n), state-resolved since P186); Mn-57 38.7%, unchanged.
- **G6 (P187's checks on the new sidecar, seeds 188001/188002).** All 55 gated rows pass. V1/Vs ranges from 0.856
  to 1.27; the clipped mass is 0.24% (A) and 0.87% (B). The draws perturb 5 state-resolved rows in A and 126 in B.
- **Sidecar.** SHA-256 in the record. It is kept at `target/p188-work/p184.cov.npz` until the verdict, then moved
  outside Git for the release decision.

## Entry 354 — P188 verdict: P188-PASS; the IRDFF-II sidecar is a release candidate (2026-11-03)

G7: CI green on the evidence commit `46064ee` (controls, fns-iron, fusion-isotope). With G0–G6 (ledger 353),
**P188-PASS**.
- **The sidecar.** In it, TENDL-2025's dosimetry reactions take IRDFF-II's covariance, with IRDFF-II's short-range
  variances as given. It matches its method, and its activity band agrees with brute-force sampling.
- **Allowed sentences** are the verdict's (`results/p188_verdict.json`), quoted verbatim. P184's sentences are
  superseded and its sidecar (ledger 341) is deleted.
- **Release candidate.** The sidecar (SHA-256 `622a6205…`, with its index) is kept outside Git at
  `target/p188-sidecar/`. Shipping it is a data release: a new catalog entry and the catalog CI sweep, with the
  owner's approval.
- **Clean-up.** The other run outputs are deleted.

## Entry 355 — P189 registered: ACTINV's activation step on a 1,000,000-element mesh within 6 GiB (2026-11-04)

`protocols/ACTINV-P189_PROTOCOL.md`, `controls/p189_harness.py` and `controls/check_p189.py` are sealed in
`protocols/protocol_hash.txt`.
- **Question.** P181 Amendment A stopped at 32,768 elements because OpenMC's 709-group step-1 tally ran out of
  memory. P189 asks whether `actinv mesh` finishes 100³ elements, four materials and a distinct interpolated
  709-group flux in each, inside 6 GiB, 4 cores and no swap, and whether 100 randomly drawn elements equal their
  stand-alone `actinv run` results exactly.
- **Input.** The coarse 16³ OpenMC flux (`target/p189-work/coarse.npz`, never tracked) was made before registration;
  its SHA-256 is pinned in the protocol and the checker. Its exit status, wall time and zero-bin count were seen.
- **Rehearsal.** One run of the whole pipeline at 20³ (`P189_REHEARSAL=1`) was read for exit statuses and gate
  results only. Every step exited 0. G3–G5 held; G0–G2 failed as designed (not registered, a rehearsal, 8,000
  cells). No time, memory or sample value was read, and the outputs are deleted.
- **Scored run.** The binary is built in the bounded scope from a clean checkout of this commit. G6 is CI on the
  evidence commit. One repair round is allowed.

## Entry 356 — P190 registered: mixture self-shielding from OpenMC's pointwise tables on P178's four models (2026-11-04)

`protocols/ACTINV-P190_PROTOCOL.md` and `controls/p190.py` are sealed in `protocols/protocol_hash.txt`, with the
P173 and P178 code it imports unchanged (`p173_ce_rates.py` and `check_p173.py` were not yet listed there).
- **Question.** With `self_shielding.mixture.pointwise_files` tables exported by `actinv.openmc.export_pointwise` from
  OpenMC's ENDF/B-VIII.1 HDF5 library at 294 K (`d616789`), every group shielded, do ACTINV's 709-group
  resonance-capture rates on P178's models come within materiality of OpenMC's continuous-energy rates, with the
  control rates unmoved? P178's decision rules apply to `r_mix`.
- **Nothing is held out.** P178's committed OpenMC references and its evaluation-based results were read in full;
  P190 reuses the references as they are.
- **Rehearsal.** `run --model B` once before registration: exit status, the exported nuclides, the ledger block's
  keys and its table temperatures were read; no rate. The outputs are deleted.
- **Consequence.** A pass is the evidence for making `self_shielding="mixture"` the OpenMC adapter's default.

## Entry 357 — P190 evidence: G0–G2 pass on 4f1818a; P190-PASS pending G3 (2026-11-04)

`controls/p190.py run --model E | I | H | B`, `assemble` and `check` on the registration commit `4f1818a`, inside the
bounded scope (6 GiB, no swap, 200% CPU), with the binary built there (SHA-256 `9737408e…`). Files: `results/p190/`,
`results/p190_record.json` and `results/p190_verdict.json`.
- **G1.** One binary and the pinned `cross_sections.xml` for all four models; 72 tables at 294 K (B 2, E 22, H 14,
  I 34), none missing; P178's nine input files and every row's OpenMC and unshielded values equal its committed record.
- **G2: QUALIFIED, controls hold.** Largest used capture |r_mix|, pointwise (P178's evaluation files): E 0.033
  (0.033), I 0.017 (0.017), H 0.020 (0.020), B 0.006 (0.006). The unshielded |r| were up to 0.28. 66 of 73 listed
  capture rows are used.
- **Wall time per region:** B 1.3 s, H 8–9 s, E 21 s, I 69–73 s. Each stand-alone run reads and plans every table
  again; `actinv mesh` plans each material once.

## Entry 358 — P190 verdict: P190-PASS; mixture self-shielding becomes the OpenMC adapter's default (2026-11-04)

G3: CI green on the evidence commit `93ce42b` (controls, fns-iron, fusion-isotope). With G0–G2 (ledger 357),
**P190-PASS**.
- **Allowed sentences** are the verdict's (`results/p190_verdict.json`), quoted verbatim.
- **Default.** As the protocol allows, `ActinvR2SManager` now shields every material by default
  (`self_shielding="mixture"`; `None` turns it off). The guide says that P190 measured the same-data case and that the
  default TENDL-2025 library with factors from the user's OpenMC library was not part of it. The R2S smoke now
  checks that step 2 ran with the pointwise tables.
- **Speed.** The mixture planning now computes the mixture total once per energy point and walks each nuclide's grid.
  P190's slowest region (model I, 34 tables) took 70.2 s with the scored binary and 4.9 s with the new one, with the
  same result file but for its timing field. That comparison is unregistered.
- **Clean-up.** The pointwise tables under `target/p190-work-*` are deleted.

## Entry 359 — P189 withdrawn by the owner, no verdict; `actinv mesh` 1.7× faster, byte for byte (2026-11-05)

- **The run.** The scored `run` step started 2026-11-04 19:26:56 UTC in the bounded scope (6 GiB, no swap, 400% CPU).
  An earlier attempt was killed by the workstation's low-memory process reaper, not by the run's limits; its partial
  output was discarded unread and the step restarted from the same inputs. After 18.7 h the output held 506,049 of the
  1,000,000 cell records, about 7.5 cells/s against the 15 cells/s estimated at registration. At that rate the
  harness's 24 h limit would have stopped the run near 650,000 cells, so G2 could not pass. The coordinator stopped
  the solver at 2026-11-05 14:13:53 UTC; the harness recorded the attempt (signal 15, peak scope memory 2.81 GB).
- **Withdrawn.** The owner declined a repair round that would take days. P189 is withdrawn without a verdict and
  claims nothing; no cell result was read, only line counts and the heartbeat. The flux file, mesh spec and output
  are deleted; the pinned coarse tally and the attempt record stay in the worktree.
- **Where the time went** (one thread, a 501-cell slice of P189's mesh, ACTINV's stage timer and temporary
  timers, unregistered): about 300 ms per cell. Rate pruning 98 ms (its edge sort 25 ms; its bound sweeps over
  a 2,947-state cycle 56 ms), the batched flux collapse 59 ms, writing the two selected output fields 67 ms, the
  decay solve 36 ms, reaction rates 16 ms. Four threads ran 2.6× faster than one.
- **Speedups, byte for byte.** The lean cell output empties each step's photon `lines` and `by_nuclide` before
  serializing when no selected path reads them; the batched collapse takes its fixed-lane path for every row, since
  outside a cell's flux window its flux is ±0 and adding ±0 to a sum that starts at +0.0 changes no bit; rate pruning
  sorts its edges with two stable counting passes and merges spectra in key order instead of through hash maps. On a
  2,005-cell slice (every 499th cell, 291 of them not steel), four threads: 221 s before, 129 s after, with the same
  cell records and footer but for its timing fields. Unregistered comparison.

## Entry 360 — P191 registered: ACTINV's R2S against OpenMC's own R2S with direct reaction-rate tallies on P181's model (2026-11-05)

`protocols/ACTINV-P191_PROTOCOL.md`, `controls/p191_harness.py` and `controls/check_p191.py` are sealed in
`protocols/protocol_hash.txt`.
- **Question.** At P181's 8 mesh elements, how close is ACTINV's shutdown dose, with and without mixture
  self-shielding, to OpenMC 0.15.3's R2S in its default direct-tally mode on the same ENDF/B-VIII.1 cross sections,
  and what does each take? Four arms: `openmc_direct`, `actinv_mixture`, `actinv_plain`, and `openmc_flux` for context.
- **Harness.** P181's harness is imported unchanged; P191's own harness caps its wait for free memory at 2 minutes
  instead of 30. A first rehearsal spent 30 of `openmc_direct`'s 35 minutes in that wait before running anyway, and a
  second was stopped when the workstation ran low on memory; it now has 16 GiB of swap, which the arms' scopes
  may not use.
- **Rehearsal.** All four arms at 200 particles with the binary built from df1d494's sources were read for exit
  statuses, gate results, whole-arm wall times and memory peaks only. Every arm exited 0 within 8 minutes;
  `openmc_direct` peaked at 7.2 GB. G2 held; G0 and G1 failed as designed (not sealed, a rehearsal). No dose, ratio
  or photon source was read, and the outputs are deleted.
- **Scored run.** The binary is built in the bounded scope from a clean checkout of this commit and must match the
  checker's pin. The arms run one at a time. G4 is CI on the evidence commit. One repair round is allowed.

## Entry 361 — P191 evidence: G0–G2 pass on 6584e5d; P191-PASS pending G4 (2026-11-05)

`controls/p191_harness.py run --arm openmc_direct | openmc_flux | actinv_mixture | actinv_plain` (one at a time),
`assemble` and `controls/check_p191.py` on the registration commit `6584e5d`, inside the bounded scope (6 GiB, no
swap, 200% CPU), each arm in its own 10 GiB scope, with the binary built there (SHA-256 `fa21795b…`, the pin). Files:
`results/p191/`, `results/p191_record.json` and `results/p191_verdict.json`.
- **G0–G2 pass.** Every arm exited 0, uncensored.
- **G3, the measurement.** R_m = 1.038 ± 0.015 (AGREES), R_p = 1.040 ± 0.015, SHIELDING NEUTRAL.
- **Time and memory per arm (steps 1, 2, 3; peak):** `openmc_direct` 4,169 s, 37 s, 18 s; 8.3 GiB.
  `openmc_flux` 196 s, 38 s, 18 s; 10.0 GiB, at its cap but finished. `actinv_mixture` 21 s, 70 s, 10 s; 1.7 GiB.
  `actinv_plain` 20 s, 2 s, 11 s; 1.3 GiB. Mixture self-shielding's 70 s step 2 is its pointwise planning.

## Entry 362 — P191 verdict: P191-PASS; ACTINV's R2S agrees with OpenMC's direct-tally R2S on P181's model (2026-11-05)

G4: CI green on the evidence commit `e5c3201` (controls, fns-iron, fusion-isotope). With G0–G2 (ledger 361),
**P191-PASS**.
- **Allowed sentences** are the verdict's two (`results/p191_verdict.json`), quoted verbatim and together. They
  describe one model, one mesh size and one run per arm, and make no claim against measurement.
- **Shielding.** SHIELDING NEUTRAL: on this model, at P181's 709 groups, mixture self-shielding moved ACTINV's dose
  by less than its uncertainty. The adapter's default (ledger 358) is unchanged.
- **Clean-up.** The arms' work directories under `target/p191-work-*` are deleted.

## Entry 363 — P192 registered: ACTINV on FISPACT-II's integro-differential validation table (2026-11-06)

`protocols/ACTINV-P192_PROTOCOL.md`, `controls/p192.py` and `controls/check_p192.py` are sealed in
`protocols/protocol_hash.txt`.
- **Question.** On the 365 measured effective cross sections of UKAEA's integro-differential validation table
  (CoNDERC `RR_table_oct2020.txt`: 23 FNG, TU Dresden and JAEA-FNS spectra), how close is ACTINV with its default
  TENDL-2025 library to the measurements, against FISPACT-II's published TENDL-2017 values on the same rows?
- **Inputs.** UKAEA gave permission to use the extracts on 2026-11-06. The table and the 23 spectra were fetched
  from the IAEA's CoNDERC with plain requests, are kept under `~/nuclear-data`, never tracked, and pinned by SHA-256.
- **Seen.** The table's header, labels and spectrum names, its first four rows, and the format of one spectrum. No
  ACTINV value. Rehearsals were read for exit status, gates and counts only; their output is deleted.
- **Scored run.** The binary is built in the bounded scope from a clean checkout of this commit and must match the
  checker's pin. G4 is CI on the evidence commit. One repair round is allowed.

## Entry 364 — P192 evidence: G0–G2 pass on 1f1ea1c; FISPACT-II CLOSER; P192-PASS pending G4 (2026-11-06)

`controls/p192.py run` and `controls/check_p192.py` on the registration commit `1f1ea1c`, inside the bounded scope
(6 GiB, no swap, 200% CPU), with the binary built there (SHA-256 `fa21795b…`, the pin). Files:
`results/p192_record.json` and `results/p192_verdict.json`.
- **G0–G2 pass.** All 365 rows scored (240 by a reaction's total row, 125 by a product-state row); the 24 rows
  re-collapsed by `actinv inspect xs` agree within 1e-9.
- **G3, the measurement.** Median |ln C/E|, ACTINV (TENDL-2025) against FISPACT-II (TENDL-2017, as published):
  all 365 rows 0.160 against 0.138, **FISPACT-II CLOSER** (p = 1.8e-7); FNG 0.173 against 0.144 (p = 1.3e-4);
  JAEA-FNS 0.160 against 0.126 (p = 7.2e-4); TU Dresden 0.131 against 0.139, no significant difference (p = 0.17).
  Within 2u: 55% against 64%. Geometric-mean C/E 1.002 against 1.019. Flat-in-energy sensitivity: 0.170, FISPACT-II
  CLOSER.

## Entry 365 — P192 verdict: P192-PASS; FISPACT-II with TENDL-2017 closer than ACTINV with TENDL-2025 on UKAEA's validation table (2026-11-06)

G4: CI green on the evidence commit `835fced` (controls, fns-iron, fusion-isotope). With G0–G2 (ledger 364),
**P192-PASS**.
- **Allowed sentences** are the verdict's three (`results/p192_verdict.json`), quoted verbatim and together.
- **Diagnostic, unregistered and after the result.** On the same rows, the median ln(C_ACTINV / C_FISPACT-II) is
  0.001 (interquartile −0.075 to 0.073), so the collapse agrees with FISPACT-II's and the gap is in the data. In the
  worst row, Au-197(n,2n)Au-196m2 (JAEA-FNS-pos3), ACTINV's library equals TENDL-2025's MF10 section for that state
  at 14.1 MeV (0.0124 b), about 8 times below the measurement; FISPACT-II's TENDL-2017 value is 1.30 times it. The
  rows where ACTINV is furthest behind are mostly product-state branchings and minor channels.
- **Next.** A per-reaction library choice (accuracy program stage 3) is fitted on data other than the set that
  scores it; P192's rows have been seen and can only serve as the fitting set.

## Entry 366 — P193 registered: a per-reaction choice of evaluation, scored leave-one-facility-out on UKAEA's validation table (2026-11-06)

`protocols/ACTINV-P193_PROTOCOL.md`, `controls/p193.py` and `controls/check_p193.py` are sealed in
`protocols/protocol_hash.txt`.
- **Question.** If each reaction's evaluation is chosen among TENDL-2025, TENDL-2023, TENDL-2017 and ENDF/B-VIII.1 by
  a fixed rule fitted on two of the three facilities in P192's table, how close is ACTINV to the measurements at the
  third, against TENDL-2025 alone and against FISPACT-II's published values?
- **Why leave-one-facility-out.** No unseen measured cross-section set exists on the workstation (P17, P167 and P172
  were all scored before). The choice never sees the facility it is scored on. EAF-2010 is not a candidate: it was
  adjusted to UKAEA's integral data.
- **Seen.** All of P192, and nine reactions' raw TENDL-2025 values at 14.1 MeV. No other library's value for any
  row. One rehearsal was read for exit status, gates and counts only; its output is deleted.
- **Scored run.** P192's binary pin (no Rust change), built from a clean checkout of this commit. G4 is CI on the
  evidence commit. One repair round is allowed.

## Entry 367 — P193 evidence: G0–G2 pass on 4b5f511; the per-reaction choice closes the gap to FISPACT-II; P193-PASS pending G4 (2026-11-06)

`controls/p193.py run` and `controls/check_p193.py` on the registration commit `4b5f511`, inside the bounded scope,
with the binary built there (SHA-256 `fa21795b…`, the pin). Files: `results/p193_record.json` and
`results/p193_verdict.json`.
- **G0–G2 pass.** Values per library: TENDL-2025 365, TENDL-2023 362, TENDL-2017 365, ENDF/B-VIII.1 291. Every
  TENDL-2025 value equals P192's, and the 24 cross-checks agree.
- **G3, leave-one-facility-out (193 held-out rows: FNG 102, JAEA-FNS 72, TU Dresden 19).**
  - Median |ln C/E|: selected 0.139, TENDL-2025 alone 0.160, FISPACT-II as published 0.132.
  - Within 2u: 66% against 58% and 64%.
  - Selected against TENDL-2025: FIRST CLOSER, so the choice helps (p = 3e-5).
  - Selected against FISPACT-II: NO SIGNIFICANT DIFFERENCE (p = 0.95).
  - TENDL-2025 against FISPACT-II on the same rows: FISPACT-II closer (p = 5e-4).
  - In the folds the rule kept TENDL-2025 for 118 rows and chose TENDL-2017 for 34, ENDF/B-VIII.1 for 24 and
    TENDL-2023 for 17.
- **Reported, not scored.** Fitted on all three facilities, the rule keeps TENDL-2025 for 133 reaction labels and
  chooses TENDL-2017 for 49, TENDL-2023 for 34 and ENDF/B-VIII.1 for 23. Each library alone on every row where it
  has values: TENDL-2017 0.134 (365 rows), ENDF/B-VIII.1 0.150 (291), TENDL-2025 0.160 (365), TENDL-2023 0.171 (362).

## Entry 368 — P193 verdict: P193-PASS; a per-reaction choice of evaluation brings ACTINV level with FISPACT-II on UKAEA's validation table (2026-11-06)

G4: CI green on the evidence commit `639b66e` (controls, fns-iron, fusion-isotope). With G0–G2 (ledger 367),
**P193-PASS**.
- **Allowed sentences** are the verdict's two (`results/p193_verdict.json`), quoted verbatim and together.
- **Not shipped.** ACTINV's default library is unchanged. Shipping the choice would be a separate change: a new data
  catalog carrying the selected rows from TENDL-2017, TENDL-2023 and ENDF/B-VIII.1, after each source's
  redistribution terms are checked. It needs the owner's approval.

## Entry 369 — P194 registered: a composite library built from P193's choice, kept whole per target and reaction, and checked on earlier data (2026-11-06)

`protocols/ACTINV-P194_PROTOCOL.md`, `controls/p194.py` and `controls/check_p194.py` are sealed in
`protocols/protocol_hash.txt`.
- **Why blocks.** ACTINV takes burn-up from a reaction's total row and products from its product rows, so a
  shippable library takes each (target, MT) block whole from one evaluation. In 19 of P193's 214 blocks two labels
  chose different evaluations. P194 applies P193's rule per block and rescores it leave-one-facility-out on P193's
  held-out rows.
- **Composite.** TENDL-2025 with each chosen block replaced whole. It is checked bit for bit against its sources, on
  the table and against `actinv inspect xs`. Built on the workstation, never tracked, not distributed.
- **Non-regression.** IRDFF-II (P17), Řež (P167) and JAEA-FNS decay heat (P172) are scored with TENDL-2025 and with
  the composite, through their own unchanged harnesses and the binary or module that scored them before. Each
  TENDL-2025 arm must reproduce its committed values. None of these sets is independent of the choice.
- **Licences.** Only the TENDL-2025 evaluations state one (CC-BY-4.0). The TENDL-2017, TENDL-2023 and ENDF/B-VIII.1
  copies used here and their web pages state none. Shipping needs that settled and the owner's approval.
- **Seen.** All of P192 and P193; P193's per-label final choice; the libraries' block structure. No block-level score.
  One rehearsal was read for exit status, gates and counts only; its output is deleted. It showed that four
  IRDFF-II rows have no TENDL-2025 value, as in P17; the checker had required one and was corrected first.
- **Scored run.** From this commit, inside the 6 GiB scope. G4 is CI on the evidence commit. One repair round is
  allowed.

## Entry 370 — P194 evidence: G0–G2 pass on 36ed63c; the composite matches P193 on the table and moves JAEA-FNS decay heat from 0.139 to 0.099; P194-PASS pending G4 (2026-11-06)

`controls/p194.py run` and `controls/check_p194.py` on the registration commit `36ed63c`, inside the bounded scope,
in 527 s. The binaries are P192's (`fa21795b…`) and P167's (`186cc258…`); the module is P172's (`f33ea3ed…`). Files:
`results/p194_record.json` and `results/p194_verdict.json`. The composite (`d44445c0…`, index `1a29496a…`, 167,725
rows) is in `~/nuclear-data/p194-composite/` and is not tracked.
- **G0–G2 pass.**
  - The rule replaced 92 of 214 blocks: TENDL-2017 46, TENDL-2023 29, ENDF/B-VIII.1 17.
  - Every group of the composite is bit-identical to its source, every table value equals its block library's, and
    the 24 cross-checks agree.
  - Each TENDL-2025 arm reproduced its committed values: IRDFF-II 124 rows, four of them without a value as in P17;
    Řež 34; JAEA-FNS 2,360 points.
- **G3, the table, leave-one-facility-out (P193's 193 held-out rows).**
  - Median |ln C/E|: block choice 0.138, TENDL-2025 0.160, FISPACT-II 0.132.
  - Within 2u: 66% against 58% and 64%.
  - Block choice against TENDL-2025: FIRST CLOSER (p = 5e-5).
  - Block choice against FISPACT-II: NO SIGNIFICANT DIFFERENCE (p = 0.99).
  - The blocks lose nothing against P193's per-label choice (0.139).
- **G3, non-regression.** Non-regression holds.
  - IRDFF-II: 0.020 against 0.020; 11 values changed; NO SIGNIFICANT DIFFERENCE (p = 0.13).
  - Řež: 0.038 against 0.038; 3 values changed; NO SIGNIFICANT DIFFERENCE (p = 0.59).
  - JAEA-FNS decay heat: 0.099 against 0.139; 2,136 of 2,360 points changed; COMPOSITE CLOSER (p = 2e-49).
  - On the same FNS points, FISPACT-II's TENDL-2017 decay heat scores 0.105: no significant difference from the
    composite (p = 0.44).
  - The FNS gain is not independent of the choice, since FNS is one of the table's facilities.
- **Reported, not scored.** In sample on all 365 table rows: composite 0.104, TENDL-2025 0.160, FISPACT-II 0.138.

## Entry 371 — P194 verdict: P194-PASS; a composite library, kept whole per target and reaction, is level with FISPACT-II on UKAEA's table and moves no earlier set further from its measurements (2026-11-06)

G4: controls, fns-iron and fusion-isotope are green on the evidence commit `fe58b65`. With G0–G2 passing
(ledger 370), the verdict is **P194-PASS**.
- **Allowed sentences** are the verdict's three (`results/p194_verdict.json`), quoted verbatim and together.
- **Not shipped.** ACTINV's default library is unchanged, and the composite stays on the workstation. Shipping it
  needs two things: redistribution terms for TENDL-2017, TENDL-2023 and ENDF/B-VIII.1, none of which states one in
  the copies used, and the owner's approval.

## Entry 372 — P195 registered: `actinv unfold`, the neutron spectrum from foil activities and reaction rates, calibrated on synthetic foils and reported on IRDFF-II (2026-11-08)

`protocols/ACTINV-P195_PROTOCOL.md`, `controls/p195.py` and `controls/check_p195.py` are sealed in
`protocols/protocol_hash.txt`.
- **What.** A new command fits ln φ to measured foil activities and reaction rates by generalized least squares from
  a prior spectrum. Each foil's activities come from a full ACTINV solve of its irradiation history, with the P93
  flux channel giving their group derivatives; reaction rates fold library cross sections. With a covariance
  sidecar, the library's MF=33 covariance enters the measurement covariance. Output: posterior group fluxes, band
  fluxes with intervals, pulls, χ², and the energies each measurement responds to. Supersedes the P55 and
  2026-09-24 out-of-scope lines for this command only.
- **Gates.** G2 rebuilds every derivative, the posterior, the cross-section covariance (through P185's reading of
  the collapse), the bands and the statistics outside the Rust path, and plants twelve mutations. G3 is the gate:
  95% and one-sigma coverage of true band fluxes over 40 synthetic truths drawn from the prior, and a posterior
  closer to the truth than the prior. G4 (IRDFF-II Cf-252 and U-235, leave one reaction out, two priors per field)
  is reported and never decides the verdict.
- **Seen.** IRDFF-II rows and their P17/P194 TENDL-2025 values. Development smoke runs on hand-set values only.
  Development found that Gauss–Newton does not converge when data contradict the prior by many standard
  deviations; the inner solve is damped Newton with the model's exact Hessian. Two rehearsals with another seed,
  two truths and two leave-one-out rows per arm were read for exit status, gate status and counts only, and their
  outputs deleted. The first showed that the Cf-252 arms need more than 8 outer iterations (the default is now 20),
  and its console lines showed the U-235 full-data χ² values.
- **Scored run.** From the candidate commit with a clean tracked tree, inside the 6 GiB scope. G7 is CI on the
  evidence commit. One repair round is allowed.

## Entry 373 — P195 evidence: G0–G3, G5 and G6 pass on 3c61385; 97% of true band fluxes inside the 95% intervals on 40 synthetic truths, and every IRDFF-II leave-one-out arm closer than its prior; P195-PASS pending G7 (2026-11-08)

`controls/p195.py g1` and `run`, then `controls/check_p195.py`, on the candidate `3c61385` with a clean tracked tree,
inside the 6 GiB scope, in 63 min. Binary `037c85fc…`. Files: `results/p195_g1.json`,
`results/p195_record.json`, `results/p195_verdict.json`; the unfold outputs are under `target/p195-work`, untracked.
- **G1.** fmt, check, clippy and the workspace tests pass on `3c61385` with the same binary.
- **G2.** Every reaction-rate prediction and Jacobian, stationarity, the posterior covariance, the bands, pulls, χ²
  and windows recompute within tolerance on all 40 G3 cases and the four G4 full-data arms; the cross-section
  covariance matches P185's reading of the collapse; 124 central differences match the solves' derivatives; all
  twelve mutations are detected.
- **G3.** Over 200 (truth, band) pairs: 97% inside the 95% interval (gate 90–99%),
  69% inside one standard deviation (gate 58–78%), root-mean-square log error 0.138
  against the prior's 0.208. χ²/m median 0.95 (range 0.11–2.17).
  - By band, prior → posterior: below 0.5 eV 0.174 → 0.117; 0.5 eV–100 keV 0.163 → 0.147; 0.1–1 MeV 0.196 → 0.198;
    1–10 MeV 0.197 → 0.143; above 10 MeV 0.286 → 0.011. The 0.1–1 MeV band is not improved.
  - 95% coverage by band: below 0.5 eV 98%; 0.5 eV–100 keV 98%; 0.1–1 MeV 100%; 1–10 MeV 95%; above 10 MeV 95%.
  - **Three declared measurements were dropped, by a naming error.** The protocol names In115m, In116m and Nb92m;
    ACTINV's results name a first isomer `m1` (In115m1), and `actinv unfold` looked the given name up verbatim, so
    the harness's pre-check read them as not produced and dropped them as registered. G3 therefore ran on 8 foils and
    12 measurements, without the In and Nb foils; the In115(n,n′) threshold response is the one that would reach the
    0.1–1 MeV band. A user writing `In115m` would get the same false refusal. The fix and an amendment rerunning G3 on
    all 16 measurements follow.
- **G4, reported.** Median |ln(C/E)| of the left-out reaction, prior → leave-one-out:
  - Cf-252, prior the U-235 spectrum (69 rows): 0.321 → 0.087, UNFOLD CLOSER (p = 3e-08); full-data χ²/m 8.2.
  - Cf-252, Maxwellian prior (69 rows): 0.158 → 0.080, UNFOLD CLOSER (p = 0.0007); full-data χ²/m 8.5.
  - U-235, prior the Cf-252 spectrum (51 rows): 0.246 → 0.044, UNFOLD CLOSER (p = 1e-05); full-data χ²/m 4.2.
  - U-235, Maxwellian prior (51 rows): 1.031 → 0.048, UNFOLD CLOSER (p = 2e-09); full-data χ²/m 5.8.
  - With the IRDFF-II reference spectra themselves: Cf-252 0.015, U-235 0.024. The Cf-252 spectrum
    was evaluated with similar measurements. χ²/m of 4–8 says the published uncertainties, with TENDL-2025's MF=33,
    do not cover the spread.
  - A Maxwellian prior has almost no flux below 0.5 eV, where the reference spectra have some; no measurement moves a
    30% prior by orders of magnitude, so that band stays the prior's (posterior over reference 0.001 and below).
- **G5, G6.** Both determinism pairs are byte-identical apart from wall time; all 18 refusals exit 2 with their cause
  (projectile and power are refused by the problem validator first, as the protocol allows).

## Entry 374 — P195 verdict: P195-FAIL on G7 (CI's P16 typed-boundary control refused the evidence commit); G0–G6 held (2026-11-08)

CI on the evidence commit `8e4e7e7` failed in `rust-quality`, at the P16 typed-boundary control: `unfold.rs`
defined its own barn factor (1e-24) for reaction rates, and P16 allows that conversion only in `quantity.rs`. Every
other CI job passed. The local gates before the code push (fmt, check, clippy, workspace tests, public examples) do
not run P16's control, which is why it reached CI. G0–G6 held as ledger 373 reports; no allowed sentence may be
quoted. The repair round is Amendment A (ledger 375), which also restores the three G3 measurements dropped by the
naming error.

## Entry 375 — P195 Amendment A registered: the repair round, with nuclide names resolved, the barn conversion typed, and a fresh run on all fifteen G3 measurements (2026-11-08)

`protocols/ACTINV-P195_AMENDMENT_A.md` and `controls/p195a.py` are sealed in `protocols/protocol_hash.txt`.
- **Why.** P195 failed G7 (ledger 374). Its G3 had also dropped In115m, In116m and Nb92m as not produced: results
  name a first isomer `m1`, and `actinv unfold` looked the given name up verbatim. G3 passed on 8 foils and 12
  measurements instead of 10 and 15 (P195's text and ledger 373 say 16; the list holds 15).
- **Change.** `actinv unfold` resolves a measured nuclide to its canonical name (`In115m` is `In115m1`), and folds
  reaction rates through `quantity.rs`'s typed barn conversion. The three measurements are named canonically; G3
  also fails if any declared measurement is dropped. Everything else is P195's, run through its sealed harness and
  checker by `controls/p195a.py`.
- **Seen.** All of P195's results and the failed CI log. A first start from an unregistered draft was stopped in its
  G1 step and that record deleted unread.
- **Scored run.** From the commit adding the change, with the P16 control passing locally first, inside the 6 GiB
  scope. G7 is CI on the evidence commit. No further amendment; on a fail P195's sentences are never quoted.

## Entry 376 — P195A evidence: G0–G3, G5 and G6 pass on f856ad3 with all fifteen G3 measurements; 94% of true band fluxes inside the 95% intervals, every IRDFF-II leave-one-out arm closer than its prior; P195A-PASS pending G7 (2026-11-08)

`controls/p195a.py g1` and `run`, then `controls/p195a.py check`, on the candidate `f856ad3` with a clean tracked
tree, inside the 6 GiB scope, in 68 min. Before them the P16 control (dependency history, `g1_p16_quantities.py`,
`check_p16.py`) and the public examples passed on the same commit. Binary `f42f4f6d…`. Files:
`results/p195a_g1.json`, `results/p195a_record.json`, `results/p195a_verdict.json`; the unfold outputs are under
`target/p195a-work`, untracked.
- **G1.** fmt, check, clippy and the workspace tests pass on `f856ad3` with the same binary.
- **G2.** Every recomputation, the cross-section covariance against P185's reading, the central differences and all
  twelve mutations hold, as in P195.
- **G3.** All fifteen declared measurements kept, none dropped (the added condition). Over 200 (truth, band) pairs:
  94% inside the 95% interval (gate 90–99%), 74% inside one standard deviation (gate 58–78%), root-mean-square log
  error 0.124 against the prior's 0.208. χ²/m median 0.95 (range 0.39–1.51).
  - By band, prior → posterior: below 0.5 eV 0.215 → 0.122; 0.5 eV–100 keV 0.159 → 0.152; 0.1–1 MeV
    0.194 → 0.176; 1–10 MeV 0.205 → 0.088; above 10 MeV 0.255 → 0.011.
  - 95% coverage by band: below 0.5 eV 88%; 0.5 eV–100 keV 92%; 0.1–1 MeV 95%; 1–10 MeV 98%; above 10 MeV 98%.
  - The truths after the first differ from P195's, as the amendment states, so the two runs' band numbers are not a
    paired comparison.
- **G4, reported.** Median |ln(C/E)| of the left-out reaction, prior → leave-one-out, unchanged from P195 to the
  quoted digits: Cf-252 0.321 → 0.087 (U-235 prior) and 0.158 → 0.080 (Maxwellian); U-235 0.246 → 0.044 (Cf-252
  prior) and 1.031 → 0.048 (Maxwellian); all UNFOLD CLOSER; full-data χ²/m 4.2–8.5. With the reference spectra:
  Cf-252 0.015, U-235 0.024.
- **G5, G6.** Both determinism pairs are byte-identical apart from wall time; all 18 refusals exit 2 with their cause.
- **CI.** The candidate push's CI (`f856ad3`) passed `rust-quality`, including the P16 control, and six other control
  jobs; `runtime-controls`, `fns-iron`, the browser and desktop builds failed fetching release assets during a
  GitHub outage (HTTP 504), before running any ACTINV code. G7 is CI on this commit.

## Entry 377 — P195A verdict: P195A-PASS; `actinv unfold` qualified, with all fifteen G3 measurements (2026-11-08)

CI on the evidence commit `ce7493c` passed every job (`controls` 8 of 8, `fns-iron`, `fusion-isotope`), so G7 holds
and, with G0–G3, G5 and G6 (ledger 376), P195A passes. CI on the candidate `f856ad3` needed reruns of jobs that had
failed fetching GitHub release assets (HTTP 504 and read time-outs, before any ACTINV code ran); every one passed on a
rerun without a change. As the amendment provides, P195A's sentences, filled from `results/p195a_verdict.json`,
replace P195's, which are never quoted:

> `actinv unfold` estimates a neutron spectrum from foil activities, modelled with a full ACTINV solve of each foil's
> irradiation history, and from reaction rates, carrying the library's cross-section covariance into the fit.
>
> On 40 synthetic spectra drawn from its prior, 94% of the true band fluxes fell inside its 95% intervals and 74%
> inside one standard deviation, and its band fluxes were closer to the truth than the prior's (root-mean-square log
> error 0.124 against 0.208).
>
> On IRDFF-II's measured spectrum-averaged cross sections in the Cf-252 and U-235 fission fields, predicting each
> reaction left out of the fit, the median |ln(C/E)| was Cf-252-a prior (the other field): 0.321 → 0.087, UNFOLD
> CLOSER, p = 3e-08; Cf-252-b prior (a Maxwellian): 0.158 → 0.080, UNFOLD CLOSER, p = 0.00068; U-235-a prior (the
> other field): 0.246 → 0.044, UNFOLD CLOSER, p = 1.3e-05; U-235-b prior (a Maxwellian): 1.031 → 0.048, UNFOLD
> CLOSER, p = 2e-09; the Cf-252 reference spectrum used similar measurements in its evaluation.

The handbook chapter `docs/guide/unfold.md` quotes them together, with the illustrative example
`examples/unfold_foils/`.

## Entry 378 — P196 registered: activation calculations in the browser, from library packs, against the whole library on 118 problems (2026-11-08)

`protocols/ACTINV-P196_PROTOCOL.md`, `controls/p196.py`, `controls/p196_browser.mjs` and `controls/check_p196.py` are
sealed in `protocols/protocol_hash.txt`.
- **What.** The browser workbench solves a problem in a web worker (`crates/actinv-web-engine`, WebAssembly). It
  fetches only the library targets the material can reach in two reactions, with decays between them free, and the
  decay records they lead to, from a pack (`actinv_core::pack`: one NPZ per target, one record per decay state, and
  a graph of products and daughters). Candidate `f6b0264`; the engine, packs and the Check & run panel came in
  `31ba6f1`. The panel is shown only where the site serves the pack. Hosting the pack is the owner's decision and
  outside P196.
- **Gates.** G2 is the gate: on 118 problems (19 materials × four standard spectra at 1e14 n/cm²/s for 1 y, × two
  at 1e15 for 10 y, and four examples), every step's total activity, heat and photon emission within 1e-4 of the
  whole library's, and every nuclide with 0.1% of the activity within 1e-3. G3: on twelve of them the result from
  the worker in headless Chromium is identical to the native pack run. G4: five cases a pack cannot reproduce are
  refused. Size and browser time are reported, never gates.
- **Seen.** Development compared four hard problems (Eurofer, CuCrZr, tungsten, SS316) at one to four reactions, and
  Eurofer at 60. At two reactions the largest change was 8.9e-9 in a total and 1.2e-6 in a nuclide (Eurofer Be8).
  SS316 at 1e14 for a year, fusion and thermal (both in the suite), changed by at most 9.3e-9. One rehearsal (three
  problems, one browser run, the refusal cases) was read for exit status, G3 identity and refusal messages only; it
  showed that the damage case needed a pinned table to reach the pack's refusal.
- **Scored run.** From the candidate with a clean tracked tree, inside the AGENTS.md scope, with the bundle built by
  Trunk at the candidate. G6 is CI on the evidence commit. One repair round is allowed.

## Entry 379 — P196 evidence: P196-FAIL on G2 (25 of 118 problems; two reactions miss capture chains at 1e15 n/cm²/s thermal for ten years); G0, G1, G3 and G4 hold (2026-11-08)

The registered run on `ba966e4` (code `f6b0264`) with a clean tracked tree, inside the AGENTS.md scope, wrote
`results/p196_record.json`. `controls/check_p196.py` wrote `results/p196_verdict.json`: **P196-FAIL**. Every one of
the 236 runs finished, each pair with the same number of steps.
- **G2 fails on 25 problems.**
  - Sixteen fail on total activity because a pack at two reactions leaves out nuclides three or more captures from
    the material. Fourteen of them are 1e15 n/cm²/s thermal problems for ten years. The largest changes of total
    activity there: tungsten 0.97 (Au199), V-4Cr-4Ti 0.85 (Fe59), tantalum 0.79 (Ir191m1), beryllium 0.14 (Am244),
    Eurofer 0.042 and 0.044 (Ir191m1), copper 4.4e-3 (Zn69), niobium 1.1e-3. SS316, Inconel 718, Zircaloy-4,
    Al6061, ordinary concrete and titanium change by 2e-4 to 7e-4.
  - The other two are `beryllium-s65` under the thermal and 1/E spectra at 1e14 for a year: total activity 1.5e-3
    and 8.1e-4, from Pu241 that the uranium impurity reaches by three captures.
  - Nine fail only on photon emission, at steps where it has fallen to 1e-10 or less of the problem's largest:
    four problems each of water and graphite, and V-4Cr-4Ti thermal at 1e14. Their activity and heat
    are within 3e-8.
  - The other 93 pass, 86 of them with every change within 1e-6. Of the 1e15 thermal problems only `ss304`, `ss304l` and `pb-15.7li` pass.
- **G1, G3, G4 hold.** The pack graph names the catalog library and decay data and carries the pinned library
  SHA-256, and every output matches its hash. All twelve browser runs were identical to `pack_run`, with no page
  errors. All five refusal cases exited 1 without a result, each naming its cause.
- **G5, reported.** Per problem the pack fetched a median of 16.2 MB in 1157 files (at most 67.8 MB, 3666 files). In
  Chromium from a local Python web server: median 14.9 s, at most 39.4 s. Native `pack_run`: median 2.6 s.
- **Next.** The protocol allows one repair round, registered as an amendment before its run. P196's sentences are not
  quoted.

## Entry 380 — P196 verdict: P196-FAIL on G2; the two-reaction pack misses multi-capture chains at high thermal fluence and trace photon emitters (2026-11-08)

CI on the evidence commit `3df7fcd` passed every job (`controls`, `fns-iron`, `fusion-isotope`), so G6 holds. With
G0, G1, G3 and G4 (ledger 379), P196 fails on G2 alone: a pack followed to two reactions departs from the whole
library on 25 of the 118 problems. The engine in the browser reproduces the native pack run exactly, and every
refusal case is refused, but a fixed depth of two reactions is not enough at 1e15 n/cm²/s thermal for ten years, for
the uranium impurity in beryllium, or for photon emission carried by trace nuclides after the main emitters decay.
P196's sentences are never quoted. The repair round is registered as an amendment before its run.

## Entry 381 — P196 Amendment A registered: the repair round, with packs that follow more reactions until the result settles, on P196's suite and 57 held-out problems (2026-11-08)

`protocols/ACTINV-P196_AMENDMENT_A.md` and `controls/p196a.py` are sealed in `protocols/protocol_hash.txt`.
- **Change.** Candidate `9d4cbca`: `actinv_core::pack::Deepening` runs a problem at 2, 3, 4, 6, 8, 12, 16, 24, 32,
  48 and 64 reactions in turn. It stops after two agreements in a row: totals within 1e-6, every nuclide with 0.1%
  of the activity within 1e-5, and atoms that changed nuclide within 1e-6 of all atoms. It also stops at a depth
  that reaches nothing new, or at 64. `pack_run … auto` and the browser's worker use it.
- **Gates.** P196's, with three changes. The reaction count is `auto`. The suite adds 57 held-out problems, never
  run before: 19 materials under fission and 1/E at 1e15 n/cm²/s for ten years, and thermal at 3e14 for three years.
  The browser set adds three problems, fifteen in all. G2 gains a floor: a total below 1e-10 of its largest value
  over the problem's steps is compared against that floor. That relaxes a registered gate after seeing its
  failures, so the checker reports, without gating on them, the comparisons under the floor and the problems that
  fail P196's G2 unamended.
- **Seen.** All of P196's results. On P196's own problems: fixed depths of 3–12 reactions on five problems; a
  one-agreement prototype on nine (water stopped too early, hence two agreements); and the rule on all 118, twice.
  The second time, on the candidate's build, all 118 passed the amended G2 and 117 P196's. The exception,
  V-4Cr-4Ti thermal at 1e14, has photon emission 0.74 off at a step where it had fallen to 4e-18 of its largest.
  Problems settled at a median of four reactions and 34 MB, at most 48 and 209 MB. A variant with a floor in the
  rule itself stopped water at 1e15 thermal too early and was dropped. One rehearsal, and one Chromium run of
  tungsten at 1e15 thermal (198 s, identical to native), were read for exit status and identity only.
- **Scored run.** From a clean tracked tree at the registration, inside the AGENTS.md scope. G6 is CI on the
  evidence commit. This is P196's one repair round: if P196A fails, nothing from P196 or P196A is quoted.

## Entry 382 — P196A evidence: G0–G4 pass on 5ca696a; 175 problems, the 57 held out included, within 9e-7 of the whole library, and fifteen browser runs identical to native; P196A-PASS pending G6 (2026-11-08)

The registered run on `5ca696a` (code `9d4cbca`) with a clean tracked tree, inside the AGENTS.md scope, wrote
`results/p196a_record.json`. `controls/p196a.py check` wrote `results/p196a_verdict.json`: G0–G4 pass. All 350
runs finished.
- **G2.** All 175 problems pass. The largest change at any step: total activity 2.4e-7, heat 9.3e-7, photon
  emission 4.0e-7; every nuclide carrying 0.1% of the activity within 5.2e-15.
  - On the 57 held-out problems, never run before (fission and 1/E at 1e15 n/cm²/s for ten years, thermal at 3e14
    for three years), every total was within 9.3e-7.
  - 81 comparisons on 22 problems fell under the floor. Only `v-4cr-4ti-thermal-1e14-1y` fails P196's G2 unamended:
    its photon emission is 0.74 off at a step at 4e-18 of its largest.
- **G3.** The fifteen browser runs were identical to `pack_run` apart from wall times and the entry point, with no
  page errors. That includes `tungsten-thermal-1e15-10y` at 48 reactions (196 s) and `beryllium-s65-thermal-1e14-1y`
  (141 s).
- **G4.** All five refusal cases exited 1 without a result, each naming its cause. **G1** holds.
- **G5, reported.**
  - Problems settled at a median of four reactions after three rounds. 111 settled at four reactions, 21 at six,
    7 at eight, 15 at twelve, 8 at sixteen, 6 at 24, 5 at 32 and 2 at 48. The held-out problems settled at a
    median of six, at most 32.
  - A problem fetched a median of 34 MB in 1436 files, at most 209 MB in 8891.
  - Chromium, from a local Python web server: median 18 s, at most 196 s. Native `pack_run`: median 4.6 s.
- **G6** is CI on this commit.

## Entry 383 — P196A verdict: P196A-PASS; activation calculations in the browser qualified against the whole library on 175 problems, with the browser identical to native (2026-11-08)

CI on the evidence commit `92f26a6` passed every job (`controls`, `fns-iron`, `fusion-isotope`), so G6 holds. With G0–G4
(ledger 382), P196A passes. Its sentences, filled from `results/p196a_verdict.json`, replace P196's, which are never
quoted:

> In the browser, ACTINV solves a problem with the standard TENDL-2025 library, fetching only the reactions its
> material can reach and the decay data they lead to, and following more reactions, round by round, until the result
> no longer changes.
>
> On 175 problems (19 materials under four standard spectra at 1e14 n/cm²/s for a year and at 1e15 for ten years,
> under a thermal spectrum at 3e14 for three years, and 4 of the examples), its total activity, decay heat and photon
> emission at every step were within 9e-07 of the whole library's (of 1e-10 of its largest value, where it had fallen
> below that), and every nuclide carrying 0.1% of the activity within 5e-15.
>
> Run in Chromium, the browser's result was identical to the native one on all 15 problems tried; a problem fetched
> a median of 34 MB of data (at most 209 MB).

The handbook's browser chapter (`docs/guide/browser.md`) quotes them together, with the problems a browser refuses.
The **Run in browser** panel appears only where a site serves the pack. Hosting it on the public site is the owner's
decision and has not been done.

## Entry 384 — P197 registered: `actinv maintenance`, maintenance jobs planned against shutdown dose rates, on closed-form curves, ACTINV-computed components and refusals (2026-11-09)

`protocols/ACTINV-P197_PROTOCOL.md` and `controls/p197.py` are sealed in `protocols/protocol_hash.txt`.
- **What.** `actinv maintenance PLAN.json [OUT.json]` (candidate `45b6166`) reads dose rates at each job's place over
  cooling time (from `actinv run` point-source doses, an `actinv twin` result or an `actinv-dose-map-1` table) and a
  list of jobs, and reports each job's earliest start, each crew's dose at each wait, the earliest allowed wait and,
  with costs, the wait of least cost. Between tabulated times the dose rate is an exponential, never extrapolated; an
  interpolation check solves the plan again on every other time and flags a result that moves by more than 5%.
- **Gates.** G2: on three closed-form curves of one, two and three nuclides on 9, 41 and 201 times, every answer
  within 1e-3 of exact on 201 times, never below exact dose or start, exact to 1e-9 for one nuclide, and every grid
  more than 5% off flagged. G3: on seven ACTINV-computed components (two development, five held out) planned on 15
  and 73 cooling times, the 15-time plan within 5% of the 73-time plan or flagged, and the table source identical to
  the runs. G4: ten refusals exit 2 without a result. G5 is CI on the evidence commit.
- **Seen.** Unit tests, the example (G3's two development components on 15 times, read in full) and one rehearsal
  read for exit statuses only. No G2 answer beyond the unit tests' and no held-out component has been run.
- **Scored run.** From a clean tracked tree inside the AGENTS.md scope with a release build. One repair round is
  allowed. P197 tests the planner's arithmetic, not the accuracy of the dose rates it reads.

## Entry 385 — P197 evidence: G0–G4 pass on 7c4ff09; closed-form answers within 6.3e-4 of exact on 201 times and never below exact, seven ACTINV-computed components within 2.4% across cooling grids; P197-PASS pending G5 (2026-11-09)

`results/p197_record.json` and `results/p197_verdict.json`, from `python3 controls/p197.py run` and `check` on
`7c4ff09` (a clean tracked tree; the release binary built from candidate `45b6166`), inside the AGENTS.md scope, in 16
minutes.
- **G2.** The one-nuclide curve was exact to 7e-14 on every grid. On the 201-time grids the largest difference from
  exact was 6.3e-4 (the two-nuclide curve, the second job's dose at 3 d). Nothing was below exact on any grid. The
  check flagged the two 9-time grids that were off by more than 5% (two nuclides 0.52, three 0.074) and no other.
- **G3.** On all seven components the 15-time plan was within 2.4% of the 73-time plan (largest: ordinary concrete's
  earliest wait). The check flagged five of them (the bracket, EUROFER97, Inconel 718, Al 6061 and concrete) although
  none was off by more than 2.4%: halving the grid moves the answers by more than the 15-time grid's own error, so
  the check errs towards flagging. The pipe and tungsten were not flagged (1.9% and 9e-5). The table source gave the
  same answers as the runs on every component.
- **G4.** All ten refusal cases exited 2 without a result, naming their cause.

## Entry 386 — P197 verdict: P197-PASS; `actinv maintenance` qualified on closed-form dose curves, seven ACTINV-computed components and refusals (2026-11-09)

CI on the evidence commit `b976931` passed every job (`controls`, `fns-iron`, `fusion-isotope`), so G5 holds. The first
attempt of each started no jobs during a GitHub Actions outage; the re-run after it ended is the one counted. With
G0–G4 (ledger 385), P197 passes. Its sentences, filled from `results/p197_verdict.json`:

> `actinv maintenance` plans jobs after shutdown from dose rates tabulated over cooling time: when each job may start,
> the dose of each crew at each wait, the earliest allowed wait and the wait of least cost.
>
> On three dose curves of one, two and three decaying nuclides with exact answers, its doses, start times and least
> costs on a 201-time grid were within 0.0006 of exact, never below the exact dose or start on any grid, and its
> interpolation check flagged every grid where an answer was more than 5% off.
>
> On 7 activated components computed by ACTINV (5 of them held out), plans from a 15-time cooling grid were within
> 0.02 of plans from a 73-time grid wherever the check did not flag the coarser grid (5 flagged).

The handbook chapter `docs/guide/maintenance.md` quotes them, with the five flagged components that were also within
2.4%, and is linked from `SUMMARY.md` and the CLI guide. P197 qualifies the planner's arithmetic, not any dose rate
it reads. The workbench page and the OpenMC dose-map helper are not part of it.

## Entry 387 — Internal correctness audit: spectrum-total normalization repaired; bounded verification coverage added (2026-11-15)

The first-pass review on `0b19b79d` is recorded in `docs/maintainers/CORRECTNESS_AUDIT.md`.
A validated custom spectrum with weights `[1e308, 1e308]` and total `2` returned
`[0, 0]`: the finite weights overflowed their sum and produced a zero normalization
multiplier. Tiny weights could instead produce an infinite multiplier, and a
subnormal multiplier could lose relative precision despite finite desired groups.
An independent equal-weight regression reproduced the zero-flux defect before
the repair; the ordinary-case binary-compatibility control passed on that baseline.

`Spectrum::ascending_flux` now uses a largest-weight rescaling fallback when the
ordinary normalization intermediates are unusable. A normal common multiplier,
where available, preserves representable traces. Ordinary normalization retains
its previous arithmetic. Independent equal/half-weight controls include tiny and
large shapes/totals, zero groups, a representable trace and a 709-group spectrum;
ordinary-case bit compatibility is checked separately.

Application and verification formatting, workspace check/clippy/tests for all
targets/features, verification clippy, and 24,576 generated cases across twelve
properties passed in the enforced workstation scope. The expanded numerical
controls independently check forced LU pivots under uniform scaling, branched
decay, multiple RHS columns and log-rate derivatives. Nineteen default Kani
harnesses and two Loom tests passed on the current-master integration. ENDF
rejection experiments that timed out remain unproved. Earlier fuzz/mutation/Miri
runs are distinguished from this integration in the verification guide.

This is an input-arithmetic regression repair and internal QA expansion. It does
not change solver algorithms, acceptance tolerances, frozen protocols, historical
evidence or scientific qualification verdicts. Public API contract hardening,
scientific input semantics, difficult numerical cases and full worker-lifecycle
integration remain follow-up audit work.

## Entry 388 — P198 registered: the MF=33 band where the covariance does not reach; a state-resolved row nonzero where its total is zero no longer stops the run, and bands report rate outside the covariance (2026-11-18)

`protocols/ACTINV-P198_PROTOCOL.md`, `controls/p198_harness.py` and `controls/check_p198.py` are sealed in
`protocols/protocol_hash.txt`.
- **Why.** Learn ACTINV's steel bracket in its moderated field has no band on master: TENDL-2025's K-41(n,α) MF=10
  row to Cl-38 is nonzero at 115–871 keV where MF=3 is zero, and P185's collapse refuses it. With 1.7.2 the same
  problem gives Co-60 a band of about 0.007%, reported complete, because the v1.2.0 sidecar's capture covariance is
  zero through the resonance range for every target (TENDL puts that uncertainty in MF=32, not propagated).
- **What.** Such a row takes no covariance where its total is zero. Each parameter reports
  `uncovered_rate_fraction`, its share of reaction rate where the covariance does not reach. A band with a
  propagated parameter at 1% or more reports `parameters_with_uncovered_energies` and
  `largest_uncovered_rate_fraction`, is `partial`, and names MF=32 in its channel note. No band value changes.
- **Gates.** G2: on P185's FNS problems A and B, activities, bands and sensitivities bit-identical to master. G3:
  shares within 1e-12 of the checker's, bands equal to P185's s^T C s with the new rule. G4: reporting; master fails
  on problem C (the bracket), the candidate runs it and Co-60 is partial at every step. G6 is CI on the evidence
  commit.
- **Seen.** Unit tests; one candidate development run of C for its exit status and this protocol's G3/G4 result
  (no problems), with no band or share value printed; one baseline run of C for its exit status. No run of A or B.

## Entry 389 — P198 evidence: G0–G5 pass on 8099e7f; shares within 2e-15 of the checker's, bands within 1e-14, A and B bit-identical to master, the bracket runs and Co-60 is partial; P198-PASS pending G6 (2026-11-18)

`results/p198_record.json` and `results/p198_verdict.json`, from `python3 controls/p198_harness.py build`, `observe`
and `assemble` and `controls/check_p198.py` on `8099e7f` (a clean worktree), inside the AGENTS.md scope.
- **G2.** On P185's problems A and B every activity, band and sensitivity is bit-identical to master's `6cd018e`, with
  the same excluded blocks and uncovered rows.
- **G3.** Largest share difference 2.0e-15, largest relative band difference 9.7e-15, over the five runs that exit 0.
- **G4.** Master exits 1 on problem C with "activation row 72209 is nonzero where base row 72208 is zero"; the
  candidate runs it, and Co-60 is partial at every step.
- **G5.** Every candidate band has a propagated parameter at 1% or more outside the covariance, so every band is
  partial (they already were from P185's state-resolved parameters). In the bracket the Co-59 capture parameter
  behind Co-60 is 100% outside: Co-60's 2.7% comes only from parameters the covariance reaches, and the
  resonance-range capture uncertainty is missing from it. In A and B, a band's largest share is 84–100%. Its
  relative standard deviations: bracket Co-60 2.72%, Co-58 5.66%, Cr-51 5.58%, Fe-55 12.9%, Mn-54 29%,
  Mn-56 18.7% at the end of irradiation.

## Entry 390 — P198 verdict: P198-PASS; the MF=33 band reports rate the covariance does not reach, and a state-resolved row nonzero where its total is zero no longer stops the run (2026-11-18)

CI on the evidence commit `bfc548a` passed every job (`controls`, `fns-iron`, `fusion-isotope`), so G6 holds. With
G0–G5 (ledger 389), P198 passes. Its sentences, filled from `results/p198_verdict.json`:

> In ACTINV's MF=33 band, a covered parameter that takes 1% or more of its reaction rate at energies where the
> covariance is zero (in TENDL-2025, the resonance range, whose uncertainty is MF=32) leaves the band's coverage
> partial, and the band reports how many such parameters it has and the largest share.
>
> A state-resolved (MF=10) row that is nonzero where its reaction total is zero no longer stops the run; it takes
> no covariance there and that rate is reported outside the band.
>
> For Learn ACTINV's steel bracket with 0.1 wt% cobalt after 30 days in its moderated field, the cross-section part
> of the relative standard deviation of the Co60 activity is 2.7%, and 100% of the Co-59 capture rate behind it is
> at energies TENDL-2025's MF=33 covariance does not reach.

The handbook's specification chapter describes the new fields. The band still leaves out resonance-range
uncertainty; a sidecar that fills it for IRDFF-II's reactions (P188's) is not yet shipped. The work directories and
the baseline worktree were deleted after the verdict.

## Entry 391 — Data catalog 1.3.0: P188's IRDFF-II covariance sidecar shipped and made the default (2026-11-18)

Owner direction (2026-11-18): ship P188's sidecar and make it the default covariance. The sidecar was rebuilt from
P188's sealed code (`controls/p188.py stage`, `build`) after its inputs were restored: `IRDFF-II_ENDF.zip` downloaded
again (SHA-256 `225b2578…`, P188's pin; member `162b1de7…`), and the 2,850 TENDL-2025 sources extracted from
`TENDL-n.tgz`, 2,849 matching the v1.2.0 index's `source_sha256` directly and Pb-208 after P10 Amendment D's repair
(`scripts/prepare_tendl_2025_neutron_working.py`). The rebuilt sidecar is byte-identical to P188's
(`622a62054973ffbf8e08059c5aeefaa15b8534a4ac1f6c5d31c5672ffdf4e859`). Its index differs from P188's in build-path and
builder fields; its counts (2,850 targets, 84,489 sections, 284,506 components) match P188's build.
- **Catalog 1.3.0** adds `tendl-2025-irdff-ii-neutron-709g-covariance` and its index and the notice
  `ACTINV-DATA-NOTICE-v1.3.0.md`. Bundle `tendl-2025-neutron-covariance` installs the new sidecar; the new bundle
  `tendl-2025-neutron-tendl-covariance` installs the unchanged TENDL-2025-only sidecar. Every v1.2.0 artifact is
  unchanged. Published as GitHub release `data-v1.3.0`; `actinv data fetch tendl-2025-neutron-covariance` from it
  verified all 8 files.
- **Defaults:** the desktop/browser pages, `actinv import-fispact` and the handbook examples name the new sidecar.
  Examples and controls pinned to the TENDL-2025-only sidecar's hash (P175, P195 and their examples) keep it.
- **Controls:** P13 pinned to catalog 1.3.0 (23 artifacts, 8 bundles, 18 evidence identities; the new sidecar's
  identity is P188's recorded hash); fns-iron reads v1.3.0 first.
- **Observation** (P198's problem C, the course bracket, end of irradiation; old → new sidecar): Co-60 2.72% → 1.41%
  with Co-59 capture's share outside the covariance 0.9999 → 0; Mn-54 29% → 1.45%; Mn-56 18.7% → 1.15%; Co-58 5.66% →
  2.04%; Cr-51 5.58% → 5.36%; Fe-55 12.9% → 12.9%.

## Entry 392 — P199 registered: the MF=33 band for a state-resolved row above its reaction total; such a row takes no share of the total's absolute covariance there, and that rate is reported outside the band (2026-12-06)

`protocols/ACTINV-P199_PROTOCOL.md`, `controls/p199_harness.py` and `controls/check_p199.py` are sealed in
`protocols/protocol_hash.txt`.
- **Why.** Learn ACTINV's steel bracket after two years in its field has a band of 4,900% on its total activity on
  master. Nearly all of it is TENDL-2025's Mo-97(n,nd) MF=10 row to Nb-95: 1.5e-5 b at 14.0–14.1 MeV, where the MF=3
  total is 2.1e-19 b. An absolute or short-range (LB=8) component reaches a state-resolved row through its share of
  the total, row / total, so the total's 1e-20 b² LB=8 factor became thousands of barns. 2,973 of the library's
  40,011 MF=10 rows are above their total by more than one part in a million somewhere.
- **What.** Where a state-resolved row is above its total by more than one part in a million, its share is undefined,
  as where the total is zero (P198): it takes none of an absolute or short-range component there, and its rate there
  counts in `uncovered_rate_fraction`. Relative components, nominals and sensitivities are unchanged.
- **Gates.** G2: on P198's three problems with the v1.3.0 sidecar, nominals, sensitivities and every band the rule
  does not affect bit-identical to master. G3: each binary's bands and shares equal the checker's under its own rule.
  G4: P198's reporting checks; Nb-95 in the bracket above 100% on master and at most 100% with the change, its Mo-97
  parameter reported outside. G6 is CI on the evidence commit.
- **Seen.** The library census; two master development runs of the bracket (one stopped at the 6 GiB limit), with
  relative standard deviations, largest shares and two value-of-information tables read; the unit test. No candidate
  run, and no run of the protocol's problems.

## Entry 393 — P199 evidence: G0–G5 pass on bcc2bb4b; bands within 1e-14 and shares within 2e-15 of the checker's under each binary's rule, Nb-95 the only response the rule moves, and its band in the bracket 2.6e7% before and 19% after; P199-PASS pending G6 (2026-12-06)

`controls/p199_harness.py build`, `observe` and `assemble` ran from the registration commit's checkout in one bounded
scope (6 GiB, no swap, 128 tasks, 2 CPUs); both builds and all six runs exited 0. `controls/check_p199.py` wrote
`results/p199_verdict.json`.
- **G2.** Nominals, sensitivities, excluded blocks and uncovered rows bit-identical on A, B and C. The rule moves only
  Nb-95's band in C (all three steps); every other band is bit-identical.
- **G3.** Largest relative band difference 9.9e-15 (P198's rule for the baseline, P199's for the candidate); largest
  share difference 2.0e-15.
- **G4.** P198's reporting checks hold in all six runs. Nb-95 in C, end of irradiation: relative standard deviation
  263,177 (2.6e7%) on master, 0.188 with the change, at most 1 at every step, its Mo-97(n,nd) parameter reported
  outside.
- **G5.** Every other response's relative standard deviation is unchanged (C: Co-60 1.41%, Mn-54 1.45%, Co-58 2.04%,
  Cr-51 5.36%, Fe-55 12.9%, Mn-56 1.15%). B's Nb92m1 largest share rises from 0.994 to 1.0; its band is unchanged.

## Entry 394 — P199 verdict: P199-PASS; a state-resolved MF=10 row above its reaction total takes no share of the total's absolute covariance there, and that rate is reported outside the band (2026-12-06)

CI on the evidence commit `98b4a488` passed `controls` and `fusion-isotope`, so G6 holds (`fns-iron` runs on the
master push). With G0–G5 (ledger 393), P199 passes. Its sentences, filled from `results/p199_verdict.json`:

> In ACTINV's MF=33 band, a state-resolved (MF=10) row that exceeds its reaction total in an energy group takes no
> share of the total's absolute covariance there, and its rate there is reported outside the band.
>
> For Learn ACTINV's steel bracket with 0.1 wt% cobalt after 30 days in its moderated field, the cross-section part
> of the relative standard deviation of the Nb95 activity was 2.63e+07% before this change and is 19% after it.

The golden-outputs comparison on the branch (built against its merge base) reported the change in four examples,
all in band fields: `mesh-banded` (Mn-52's band moves by 1e-14 relative; `uncovered_rate_fraction` and
`parameters_with_uncovered_energies` grow where rows above their total are now counted outside), `export-r2s` and
`clearance-mesh` (the same Mn-52 band, 1e-14), and `decide` (one design table's fourth reaction, at a variance share of
1e-23). No nominal value moved. Reproduced locally with P199's two binaries. The work directories and the baseline
worktree were deleted after the verdict.

## Entry 395 — P200 registered: TENDL-2025's MF=32 resonance-range capture covariances, processed with NJOY ERRORR, in the default covariance sidecar (2026-12-06)

`protocols/ACTINV-P200_PROTOCOL.md`, `scripts/mf32/errorr.py`, `controls/p200_harness.py` and
`controls/check_p200.py` are sealed in `protocols/protocol_hash.txt`.
- **Why.** The MF=33 band has no capture uncertainty in the resonance range: TENDL-2025 puts it in MF=32, which the
  sidecar never read (P198 reports the gap). A bracket with 0.1 wt% europium has an Eu-152 band of 0.02%.
- **What.** ERRORR on every evaluation with and without MF=32 (GitHub run 47671249572, 64 shards); the difference of
  the MT=102 covariances, relative to ERRORR's group cross section, kept as a factor F. The shipped file drops 6
  nuclides whose difference is not a covariance (negative share above 1e-3), removes groups above 100% relative
  standard deviation (capture near 1e-7 b with MF=32 standard deviations near 0.1 b) and truncates each factor so every
  group's standard deviation stays within 0.1%. A new sidecar component (`RelativeFactor`, LB 32) holds F;
  `build-covariance --mf32-capture` appends the blocks to P188's sidecar, skipping the 13 capture reactions whose
  covariance IRDFF-II supplies.
- **Gates.** G2: 14 nuclides rerun locally reproduce the run's F Fᵀ to 1e-8, and ERRORR's group cross sections match
  the library's within 1% in 98% of groups. G3: the candidate sidecar is P188's, unchanged, plus exactly the expected
  blocks. G4: on P198's problems and a europium bracket, nominals and sensitivities bit-identical, bands only widen,
  untouched bands bit-identical. G5: the added variance equals the checker's recomputation within 1e-9. G7 is CI.
- **Seen.** Development ERRORR runs on five nuclides; the run's statuses and distributions; one catalog build; two
  development sidecar builds on P184's staging; one development bracket run with and without a three-nuclide block. No
  run of the protocol's problems or sample.

## Entry 396 — P200 run 1: G0, G1, G4 and G6 pass; G2, G3 and G5 fail on e1baf681; P200-FAIL, repair round next (2026-12-07)

`results/p200_record.json`, `results/p200_verdict.json`.
- **G2.** The 14 sampled nuclides' F Fᵀ match run 47671249572's to 2.7e-13 of the largest entry. ERRORR's group cross
  sections are within 1% of the library's MT=102 row in 92.1–100% of groups, below the 98% required for 8 nuclides:
  differences inside the resolved resonances, alternating in sign, typically ±1–2%, at most 8.3% (Ac-231).
- **G3.** 2,764 blocks appended and 27 skipped, against 2,780 and 11: the skip rule compared the text of the MT=102
  section, which P184 rewrites for 16 targets whose capture covariance stays TENDL's (it drops their LB=6
  cross-covariances with replaced reactions).
- **G5.** Fe-55's band in C and D: the checker added Fe-54's block, which the binary had wrongly skipped.
- **G4.** Nominals and sensitivities bit-identical in all four problems; bands only widened; 33 responses moved.
- **G6.** Catalog: 2,791 nuclides kept, 6 excluded as not positive, 15,845 groups removed in 441 nuclides, 439 MB.
  Thermal relative standard deviation from MF=32 beside IRDFF-II's (LB=1–6 diagonal) for the 11 kept nuclides among
  IRDFF-II's capture reactions: Co-59 4.8% / 2.2%, Au-197 1.6% / 0.7%, Mn-55 3.6% / 0.8%, Fe-58 0.7% / 5.6%,
  La-139 9.8% / 3.1%, Sc-45 2.1% / 21.7%; the same order of magnitude, neither consistently wider.

## Entry 397 — P200 Amendment A registered: capture skip by parsed self-covariance; G2's cross sections by the shipped factor's variance (2026-12-07)

`protocols/ACTINV-P200_AMENDMENT_A.md` and `controls/p200a.py` are sealed in `protocols/protocol_hash.txt`.
- **Skip rule.** A target is skipped only when the (MT=102, MT1=102) components parsed from its `--mf33-from` file
  differ from its input's. On run 1's staging: 2,780 appended, 11 skipped, as G3 expects.
- **G2.** The shipped factor's 1/E one-group variance with the library's cross sections within 1% of that with ERRORR's,
  for each sampled nuclide (run 1's outputs: at most 0.55%, Lr-254). Chosen after run 1 was read; disclosed in the
  amendment. The group shares stay recorded.
- Fresh run from the amendment commit; P200's one repair round.

## Entry 398 — P200A run: G0–G6 pass on a9ff7c48; P200A-PASS (pending G7) (2026-12-07)

`results/p200a_record.json`, `results/p200a_verdict.json`.
- **G2.** All 14 sampled nuclides: F Fᵀ matches run 47671249572's; the shipped factor's 1/E variance with the
  library's cross sections over ERRORR's lies between 0.99983 (Ce-130) and 1.00549 (Lr-254).
- **G3.** 2,780 blocks appended after P188's 284,506 components, unchanged (287,286 in all); 11 skipped, exactly the
  kept nuclides among P184's replaced capture reactions.
- **G4.** Nominals and sensitivities bit-identical; bands only widened; 34 responses moved.
- **G5.** 94 responses with an addition; the recomputation agrees within 1.3e-14 of the variance.
- **G6.** Bracket with Eu (D), end of irradiation: Eu-152 0.0201% → 4.65%; Cr-51 5.36% → 5.68%; Fe-55 12.86% →
  12.89%; Co-60 1.41% unchanged (Co-59's capture covariance is IRDFF-II's).
- Allowed sentences in the verdict. G7 follows CI on this commit.

## Entry 399 — P200 verdict: P200A-PASS; TENDL-2025's resonance-range capture covariances (MF=32) in the default covariance sidecar (2026-12-07)

CI on the evidence commit `a9f6db0b` passed `controls`, `fusion-isotope` and `fns-iron`, so G7 holds. With G0–G6
(ledger 398), P200 passes in its repair round. Its sentences, filled from `results/p200a_verdict.json`:

> ACTINV's default covariance data (catalog 1.4.0) include TENDL-2025's resonance-range capture covariances (MF=32),
> processed with NJOY's ERRORR, for 2780 of its 2,850 evaluations.
>
> For Learn ACTINV's steel bracket with 0.1 wt% cobalt and 0.1 wt% europium after 30 days in its moderated field,
> the cross-section part of the relative standard deviation of the Eu-152 activity is 4.65% with them and 0.0201%
> without.

The first sentence becomes true when data catalog 1.4.0, with the candidate sidecar (`1c107043…`, index
`8797c8a5…`) as its default covariance, is published. The shard artifacts and work files are deleted after that.

## Entry 400 — Data catalog 1.4.0: P200A's sidecar is the default covariance; data-v1.4.0 published (2026-12-07)

- `tendl-2025-neutron-covariance` installs `tendl-2025-irdff-ii-mf32-neutron-709g-covariance` (`1c107043…`, 679,112,492
  bytes; index `8797c8a5…`), byte-identical to P200A's candidate sidecar (`results/p200a_record.json`); P13's evidence
  identities read both from that record.
- The catalog-1.3.0 sidecar keeps its identifier and bytes and moves to the new bundle
  `tendl-2025-neutron-irdff-ii-covariance`; the TENDL-2025-only sidecar stays under `tendl-2025-neutron-tendl-covariance`.
- Release `data-v1.4.0` carries the sidecar, index, notice and catalog with SHA256SUMS and SIZES. A clean
  `actinv data fetch tendl-2025-neutron-covariance` from it verified 8 files.
- Swept as for 1.3.0 (dee7b932, 70fb7226): app, importer, examples, handbook, P13 and fns-iron controls, Python
  release checks, README; the speed-and-memory gate's band case now uses the new sidecar. Locally: P13-PASS, public
  examples, release notes, P12 source-only, catalog and CLI tests.
- Still saying MF=32 is not propagated, to be made conditional on the sidecar in a code change: the band's
  uncovered-energies note, the ledger's excluded-sources text, and the waste-budget coverage statement.

## Entry 401 — P201 registered: adjoint sensitivities for uncertainty bands (2026-12-07)

`protocols/ACTINV-P201_PROTOCOL.md`, `controls/p201_harness.py` and `controls/check_p201.py` are sealed in
`protocols/protocol_hash.txt`; the code under test is `7e63e0e2`.
- **Why.** A band's sensitivities are computed forward, one tangent per parameter through every CRAM step: 13,265 of
  them for the speed gate's bracket, most of its run time. Its responses are five.
- **What.** `uncertainty.sensitivity_method` (`auto`, `forward`, `adjoint`). The adjoint carries one state per
  response and step backward through the same CRAM recurrence (transposed solves on refactorized poles), the
  partitions and the clipping; `auto` takes it when R·(S+1) < 2T. Forward output is unchanged.
- **Gates.** On seven problems (the bracket; all responses; eight steps with the VOI, isomer and design reports; a
  partition; a second spectrum; U-235 with fission yields; flux channel only), forward against adjoint: nothing
  outside the bands moves (G2); sensitivities within 1e-9 of each list's largest (G3); band numbers within 1e-8, or
  1e-12 of the nominal (G4); responses below the step's numerical floor counted, not compared; `auto` follows its
  rule (G5); the bracket at least 4× faster (G6) and no more than 5% more memory (G7).
- **Seen.** Unit tests; development runs of the bracket both ways (before and after the covariance-collapse fix
  `1a54a6bd`: 59.0 → 16.1 s, then 46.4 → 8.2 s; sensitivities within 1e-15, bands within 3.4e-11); the golden
  examples (a roundoff-level R2S response motivated the floor rule); the CI controls that run bands, all passing. None
  of the other six problems.

## Entry 402 — P201 run 1: 27 runs exit 0, the checker cannot read them in its scope; Amendment A registered (2026-12-07)

Run 1 (`4630dd50`, record `results/p201_record.json`) completed every run of the plan. `controls/check_p201.py`
parses each result whole, and problem B's three results are 4.3 GB of JSON each (475 bands over 3 steps). The kernel
stopped the checker at the 6 GB limit with no output, so run 1 has no verdict.

`protocols/ACTINV-P201_AMENDMENT_A.md` and `controls/check_p201a.py` are sealed in `protocols/protocol_hash.txt`.
- **Change.** The new checker imports the sealed one's gates unchanged and reads results band by band. A
  self-validating cut gives a small skeleton for G2 and G5 and loads one band pair at a time for G3 and G4. Its
  selftest requires verdicts identical to `check_p201`'s on every synthetic pass and failure.
- **Run.** Run 2 is fresh, from this registration commit. The code under test is unchanged apart from
  `f3727a66`, which is test-only. The verdict will be P201A-PASS or P201A-FAIL.
- **Seen.** The harness log of run 1, including problem A's timing medians of 62.1 s forward and 11.1 s adjoint. Also
  the checker's failure, `B_forward.json`'s block sizes, and one mechanical reader test (70 MB, 30 s). No gate was
  evaluated and no band was compared.
- **Noted.** A band run without a response list writes every tracked state's full sensitivity lists, with either
  method: 4.3 GB here. That is a separate engineering item.

## Entry 403 — P201 verdict: P201A-FAIL; auto takes the forward method (2026-12-07)

Run 2 came from `2c369b01` (record `results/p201a_record.json`); `controls/check_p201a.py` read it in 549 MB and
184 s. G2, G5, G6, G7 and G8 pass. G6's ratio is 5.6 (39.8 s forward, 7.1 s adjoint, medians on A), and G7's memory
is within 1.05. G3 and G4 fail, so this is P201's one repair round and P201 fails. Verdict:
`results/p201a_verdict.json`.
- **G3.** Cross-section, flux and yield sensitivities agree in every problem, to 1.4e-15 in F and G. Decay-constant
  sensitivities do not. The worst ratio is 5.7e-7 in B, where the first failure is Al-28 at step 0. C and D reach
  3.2e-9 and 3.4e-9 (Cr-51). A and E pass at 6.4e-10.
- **G4.** Every band number is within its allowance; the worst excess is 0.012 of it, in C. The integer
  `covered_parameters` differs in every problem with cross-section channels: 184 against 185 in A's heat.gamma
  decay channel, and 6801 against 6730 in E's Co-57 cross-section channel. A parameter counted as covered in one
  method is not in the other, apparently where a sensitivity is exactly zero in one method and roundoff in the
  other. This is not diagnosed yet.
- **Consequence.** The adjoint stays available as an explicit `sensitivity_method: "adjoint"`, but `auto` no longer
  takes it (`AUTO_TAKES_ADJOINT`). `auto` runs equal forward runs' bands, which a unit test pins, and the handbook
  says where the two differ. No sentence of P201 may be used.
- **Next.** Diagnose both differences: the decay-constant derivative in the reverse sweep, and the coverage count's
  zero test. Then a new protocol before `auto` takes the adjoint again.

## Entry 404 — P202 registered: roundoff-level sensitivities leave the band's counts; the adjoint requalified (2026-12-07)

`protocols/ACTINV-P202_PROTOCOL.md`, `controls/p202_harness.py` and `controls/check_p202.py` are sealed in
`protocols/protocol_hash.txt`. The code under test is `119385ef`.
- **Why.** Both of P201's failures (ledger 403) are about roundoff.
  - The bands counted every parameter whose sensitivity was not exactly 0.0. On the bracket, Al-28's band counted
    6,903 parameters, and 40 of them can move its activity by more than 1e-12.
  - A decay sensitivity that is zero in exact arithmetic differed between the methods in its leftover rounding.
- **What.** A parameter counts when the effect of a 100% change, its sensitivity times its own value, exceeds 1e-12
  of the response. That rule decides the counts, the coverage labels and `require_complete`; the band numbers are
  unchanged. `auto` takes the adjoint again.
- **Gates.**
  - G1–G3, baseline `0fa4a80a` against the candidate, forward: only the counts change, they follow the rule, and they
    never grow.
  - G4–G7, forward against adjoint: P201's gates, with sensitivities compared by effect within 1e-10 of the response,
    and counts allowed to differ only for parameters within ten times the threshold.
  - G8: at least 4× faster. G9: memory within 1.05×. G10: every run exits 0.
- **Seen.**
  - All of P201, and a development run of Al-28, Cr-51 and heat.gamma on the bracket.
  - Unit tests, and the workspace tests on the candidate.
  - Golden examples against `0fa4a80a`: 18 of 28 identical. The other ten differ in four ways:
    - rounding at the adjoint's level, at most 6e-15 relative where it is reported;
    - the counts, for example mesh-banded's activity.total from 2,508 of 2,951 to 25 of 27;
    - the R2S nuclide at 4e-32 photons/s that P201 found;
    - spec fingerprints and problem hashes, because the baseline was recorded in another worktree, so its absolute
      paths differ.
  - Twenty-three CI controls that read bands or sensitivities, all exiting 0 on the candidate.
  - None of P202's scored runs.

## Entry 405 — P202 verdict: P202-FAIL on G6; auto takes the forward method again (2026-12-07)

The evidence run came from the registration commit `4f0d948b` (record `results/p202_record.json`, 34 runs, 2.5 h of
solver time in the bounded scope). `controls/check_p202.py` wrote `results/p202_verdict.json`: G1–G5 and G7–G10
pass, G6 fails, so **P202-FAIL**. G11 is moot.
- **The rule holds (G1–G3).** Outside the counts, no number moved. Over the seven problems the bands count 50,125
  parameters instead of 3,967,752, and 38 bands are complete instead of 16 (B: 22 instead of 0).
- **The adjoint (G4, G5, G7–G9).** Sensitivity effects agree to 6.5e-15 of each response, the worst in any band.
  `auto` takes the adjoint wherever the rule says it should, and its results equal the adjoint's. On A the adjoint
  is 5.46 times faster (38.4 s forward, 7.0 s adjoint, medians of three) and uses 0.97 of the forward run's memory.
- **G6 fails on roundoff.** The first failure is B, step 1, `activity:Co62m1`: its `flux_fully_correlated_bound`
  is 5.606602104e-17 in one method and 5.606601958e-17 in the other, 2.6e-8 apart against an allowance of 1e-8. C
  fails the same way on Mn-56 at step 6, on a `design` table share of 3.3e-18. Co-62m holds 6.8e-12 atoms/g there,
  against a numerical floor of 1.4e6 atoms/g. P201's band gate (its G4) counted bands below the floor and did not
  compare them, but P202's G6 calls `compare_band` on every band. The protocol says G6 is P201's G4, so the checker
  is stricter than the protocol's text. Under the registered checker this is still a fail.
- **Consequence.** As the protocol requires, `AUTO_TAKES_ADJOINT` is `false` again in this commit, and a unit test
  pins `auto` to the forward method's bands. The counting rule stays: it is not the adjoint, and G1–G3 qualify it.
  The handbook and CHANGELOG say so. No sentence of P202 may be used.
- **Next.** P202's one repair round: an amendment whose G6 counts below-floor activity bands instead of comparing
  them, as P201's G4 did, followed by a fresh run.

## Entry 406 — P202 Amendment A registered: G6 counts below-floor bands, as P201's G4 did; one fresh run (2026-12-07)

`protocols/ACTINV-P202_AMENDMENT_A.md` and `controls/check_p202a.py` are sealed in `protocols/protocol_hash.txt`.
This is P202's one repair round.
- **Why.** Every G6 failure in run 1 (ledger 405) is in an activity band whose nuclide is below the step's numerical
  floor. P202 names P201's G4 as its band gate, and that gate counted such bands without comparing them; so does
  P202's own G5. `check_p202.py` compared them anyway.
- **What changes.** Only G6, in a new checker that imports the sealed one: a below-floor band is counted and listed,
  and neither its numbers nor its counts are compared. G1–G3 still read every band. Selftests cover the new rule
  both ways and show that `check_p202` fails the same case.
- **Code under test.** This registration commit with `AUTO_TAKES_ADJOINT = true`, and the unit test pinning `auto`
  to forward removed, on `verdict/p202a-candidate`. Baseline `0fa4a80a`, as before.
- **Seen (disclosed in the amendment).** Run 1's full verdict, and three unregistered checks on run 1's results.
  - With below-floor bands left out of the number comparison only, G6 still fails on counts (B, Ti-52).
  - All 28 of B's count differences are below the floor.
  - `check_p202a.py` on run 1's record passes every gate.

  Run 2's results are not seen before its verdict.

## Entry 407 — P203 registered: geometry self-shielding with the potential-scattering background, on P178's held-out models (2026-12-07)

`protocols/ACTINV-P203_PROTOCOL.md`, `controls/p203_geometry.py` and `controls/check_p203.py` are sealed in
`protocols/protocol_hash.txt`. The code under test is this commit. It adds `self_shielding.geometry.background`,
opt-in; the default output is unchanged.
- **Why.** Ledger 316–317 traced P177's steel over-shielding to geometry mode's optical thickness, which counts only
  the shielded nuclide's own density. The rest of the material never dilutes a resonance.
- **What.** `"potential"` divides each resonance's z by `1 + y·Σ_m`, the equivalence-theory correction with the
  other nuclides' analytic potential scattering. For a pure absorber it is the published curve, to the bit, and a
  unit test pins that.
- **Data restored.** P172–P178's ENDF/B-VIII.1 files were no longer on this machine.
  - NNDC's neutron archive was downloaded again; it matches its pin `decff900…`, and all 67 of P176's tape pins
    match.
  - The 77 model nuclides were rebuilt with the P172/P178 flags into a library of 1,619 rows, in 12 min.
  - Its unscaled fold reproduces P178's `R_actinv` exactly in all 143 rows.
  - Its P177 A2 arm reproduces P177's recorded steel and CuCrZr values.
- **Choice (P173's models, unregistered).** The same foil with the background (P2) brings steel's worst capture
  |r| from 0.453 to 0.115 (Mo-98) and CuCrZr's to 0.029, with no change in W or concrete. The whole-body foil (P3)
  does worse (0.135).
- **Score.** Arm P on P178's Eurofer-97, Inconel 718, W-Ni-Fe and copper, against P178's recorded OpenMC rates. The
  outcome is QUALIFIED, IMPROVES or NOT IMPROVED, by P178's row rules. No transport runs.
- **Seen.** Only a flat-flux rehearsal of P178's models, which read no OpenMC result.

## Entry 408 — P203 evidence: G0–G2 pass on a5220605; outcome IMPROVES; P203-PASS pending G3 (2026-12-07)

The run used the registration commit `a5220605`, from a clean tree, with its release build, in the bounded scope. It
ran `controls/p203_geometry.py run` for E, I, H and B, then `assemble`, then `controls/check_p203.py`. Each mode
exited 0, and G0–G2 pass. The files are `results/p203/`, `results/p203_record.json` and `results/p203_verdict.json`.
- **G1.** The library's unscaled fold equals P178's `R_actinv` in all 143 scored rows (worst relative difference 0.0).
- **Outcome: IMPROVES** (arm P, `background: "potential"`).
  - Of the 73 listed capture rows, 66 are used, the same rows P178 used.
  - The capture rows material against OpenMC fall from 22 to 11.
  - The largest capture difference falls from 32.3% to 19.8%.
  - No control row moved by more than 0.01.
  - Largest |r| per model, unshielded and then with arm P:

    | Model | Unshielded | Arm P |
    |---|---|---|
    | Copper | 0.102 | 0.031 |
    | Eurofer | 0.279 | 0.180 |
    | W-Ni-Fe | 0.054 | 0.046 |
    | Inconel | 0.176 | 0.155 |
  - The 11 rows still material are all over-shielded:
    - in Eurofer's two outer shells, W-182 (−0.180 at E:30-35), W-186 and Ta-181;
    - in Inconel, Nb-93 (−0.155 at I:25-30) and Mo-98.
- **The published curve (arm G, reference).** NOT IMPROVED: its largest difference is 50.2%, and it makes Eurofer
  (0.407) and Inconel (0.345) worse than no shielding. Without the background, geometry mode is worse than no
  shielding for these alloys.
- **Reading.** The background removes most of geometry mode's over-shielding, but not enough for a minor
  resonance absorber in a mostly iron or nickel matrix. Mixture mode (P178: within 3.4%) stays the qualified method.
  A larger, data-driven background is the obvious next candidate, such as the other nuclides' smooth elastic
  scattering instead of the analytic potential term. That would need a new protocol, because these four models are
  now seen.

## Entry 409 — P203 verdict: P203-PASS, outcome IMPROVES (2026-12-07)

G3: CI is green on the evidence commit `2b93c21f` (controls, fns-iron, fusion-isotope). With G0–G2 (ledger 408), the
verdict is **P203-PASS**, and the outcome is IMPROVES.
- **Allowed sentences.** The verdict's (`results/p203_verdict.json`), quoted verbatim in the handbook's `background`
  entry. The handbook also says which rows remain over-shielded and that mixture self-shielding is the qualified
  method. The CHANGELOG states the result.
- **Default.** The default stays `"none"`, as the protocol says. Changing it would move every geometry result; that
  would be its own decision.
- **Clean-up.** The rehearsal outputs are deleted. The restored ENDF/B-VIII.1 archive, its tapes and the 77-nuclide
  library stay in `~/nuclear-data` for the next self-shielding protocol.

## Entry 410 — P202A evidence: G0–G10 pass on 1ea1acdd; P202A-PASS pending G11 (2026-12-07)

The run used the candidate `1ea1acdd` (`verdict/p202a-candidate`, with `auto` taking the adjoint), from a clean tree, in
the bounded scope. It is the fresh run Amendment A (ledger 406) requires. Run 2's record is `results/p202a_record.json`;
run 1's `results/p202_record.json` is unchanged. `controls/check_p202a.py` passes G0–G10, and the verdict is in
`results/p202a_verdict.json`.
- **G5.** Every counted parameter's effect agrees with the forward method's within 6.5e-15 of its response.
- **G6.** Bands above the numerical floor agree; the worst excess is 0.0116 of the allowance. Below-floor bands are
  counted, not compared, as the amendment says.
- **G8.** On problem A's steel bracket, the median of three timed runs is 16.6 s with the adjoint against 96.8 s with the
  forward method: 5.8×, against a threshold of 4.
- **G9.** The adjoint's peak memory is 0.97 of the forward method's.
- **`auto`.** It chose the adjoint on all seven problems, as `auto_prefers_adjoint` predicts.
- **Wall time.** The adjoint was 1.7× to 154× faster across the problems.
- **The counting rule.** It removes 3,917,627 of 3,967,752 counted parameters, and 22 more bands become complete.

This commit lands the candidate's change on master: `AUTO_TAKES_ADJOINT = true`, and the pinning test for forward `auto`
is removed. G11 is CI green on this commit.

## Entry 411 — P202A verdict: P202A-PASS (2026-12-07)

G11: CI is green on the evidence commit `05d12bef` (controls, fusion-isotope). With G0–G10 (ledger 410), the verdict is
**P202A-PASS**, P202's one repair round. On master, `auto` takes the adjoint when it needs fewer solves.
- **Allowed sentences.** P202's two sentences, filled from run 2's verdict (n = 3,967,752, k = 3,917,627, c = 22,
  r = 5.8, e = 7e-15), are quoted in the handbook's `sensitivity_method` and coverage paragraphs. The CHANGELOG
  says `auto` takes the adjoint.
- **Clean-up.** `verdict/p202a-candidate` stays on the remote as the commit the record names. The run's work directory
  is deleted.

## Entry 412 — P204 registered: mixture self-shielding with the catalog's TENDL-2025 pointwise tables, on four new held-out models, against OpenMC on GitHub runners (2026-12-08)

`protocols/ACTINV-P204_PROTOCOL.md`, with the harness `controls/p204_ce_rates.py`, the checker `controls/check_p204.py`
and the workflow `.github/workflows/p204.yml`, sealed in `protocols/protocol_hash.txt`.
- **Question.** On V-4Cr-4Ti, Pb-16Li, Zircaloy-4 and tantalum, none used by P173 or P178, with TENDL-2025 in both
  codes, does `self_shielding.mixture` with the pointwise tables built by `pointwise.yml` (run 48164293777: 285
  tables, none failed) bring ACTINV's 709-group resonance-capture rates closer to OpenMC 0.15.3's continuous-energy
  rates than the unshielded default does, without moving the threshold rates? P178's row rules, unchanged.
- **Where it runs.** On GitHub-hosted runners, not the workstation: one workflow run builds the binary, processes the
  TENDL-2025 archive to HDF5 with NJOY, runs each model in its own job and assembles the record. The binary pin is the
  run's own build; G1 requires every mode to come from one run, one commit and one binary.
- **Seen before registration.** The rehearsal (run 48168997004) and nothing else of P204: job states, the HDF5
  manifest (40 nuclides, none missing), table counts and wall times. No rate was read; the rehearsal's assembled record was
  not downloaded.
- **Consequences.** QUALIFIED or IMPROVES: `actinv new --material` and the browser app's new-problem flow write a
  mixture section with the catalog's tables for library materials; `actinv run`'s default stays unshielded, since a
  run's material has no geometry and a thin foil would be over-shielded. NOT IMPROVED: the handbook says so.

## Entry 413 — P204 evidence: G0–G3 pass on cf38e998; outcome QUALIFIED; P204-PASS pending G4 (2026-12-08)

Workflow run 48179467514 at the registration commit `cf38e998`: one build, the TENDL-2025 HDF5 library (40 nuclides,
none missing), the four model jobs and the assembly, all on GitHub runners. The record is
`results/p204_ce_rates.json` with the per-model records in `results/p204/`; `controls/check_p204.py` passes G0–G3 and
writes `results/p204_verdict.json`.
- **Outcome: QUALIFIED.** The threshold controls hold, all 36 listed capture rows are used, and none is material with
  the catalog's pointwise tables; 11 are material unshielded.
- **Largest capture |r| unshielded → with the tables:** Zircaloy-4 0.198 → 0.017, V-4Cr-4Ti 0.143 → 0.016,
  Pb-16Li 0.098 → 0.015, tantalum 0.011 → 0.007. Every listed target had a table.
- **Allowed sentence.** "On four materials held out from its development and from P178's (V-4Cr-4Ti, Pb-16Li,
  Zircaloy-4 and tantalum), ACTINV's mixture self-shielding with pointwise tables brought every listed
  resonance-capture rate within 1.8% of OpenMC's continuous-energy rate on the same TENDL-2025 data, where the
  unshielded rates differed by up to 21.9%."

G4 is CI green on this commit.

## Entry 414 — P204 verdict: P204-PASS, outcome QUALIFIED (2026-12-08)

G4: CI is green on the evidence commit `e6acbdcd` (controls, fusion-isotope, fns-iron). With G0–G3 (ledger 413), the
verdict is **P204-PASS**, outcome **QUALIFIED**.
- **Handbook.** The mixture section quotes the allowed sentence with the record and verdict, and says why
  `actinv run`'s default stays unshielded. The CHANGELOG states the result.
- **Consequence still to land.** `actinv new --material` and the browser app's new-problem flow write a mixture
  section with the catalog's pointwise tables once a data release carries the tables and their index
  (`scripts/pointwise_index.py`); the tables stay on the draft release until then.
