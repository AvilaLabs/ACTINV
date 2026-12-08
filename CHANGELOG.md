# Changelog

## Unreleased

**Added**
- Protocol P204 (P204-PASS, QUALIFIED): with pointwise tables built from the TENDL-2025 evaluations of the default
  library, mixture self-shielding brought every listed resonance-capture rate on four held-out materials (V-4Cr-4Ti,
  Pb-16Li, Zircaloy-4, tantalum) within 1.8% of OpenMC's continuous-energy rates, where the unshielded rates differed
  by up to 21.9%. The comparison ran on GitHub runners.
- Pointwise self-shielding tables through the data catalog. A bundle may list a `pointwise-index` artifact;
  `actinv data fetch --pointwise LIST` (`all`, or element symbols and nuclide names such as `Fe,Cr,Ni,Mn`) installs
  the index and the listed tables, each checked against the size and SHA-256 the index gives. A problem can set
  `self_shielding.mixture.pointwise_files` to `"catalog:<id>"`: the run expands it to the tables of its material's
  nuclides, fetching those it lacks, and nuclides without a table enter `background_estimated` as before.
- `actinv build-pointwise LIBRARY.npz OUT_DIR TAPE...` writes `actinv-pointwise-1` tables for
  `self_shielding.mixture.pointwise_files` from ENDF-6 evaluations, with the reconstruction `evaluation_files` uses.
  The tables are deflated NPZ files by default, about a third of the size of the JSON form (`--format json`); a
  pointwise table may be either, told apart by content, with identical values and the same validation.
  A table now records the evaluation's resolved ranges (`resolved_ranges_eV`) and its zero-clipped reactions, so a
  run from the tables gives the same shielding factors and results as the run from the evaluations, in seconds instead
  of minutes (an iron-chromium-tungsten-tantalum mixture on TENDL-2025: 2.7 s instead of 125 s). Tables without the
  new fields are read as before.

- Data catalog 1.4.0 (data-v1.4.0): the default covariance data include TENDL-2025's resonance-range capture
  covariances (MF=32), processed with NJOY's ERRORR, for 2,780 of its 2,850 evaluations; IRDFF-II's capture covariance
  stays for the 11 nuclides where it replaced TENDL's, and groups whose relative standard deviation exceeds 100% are
  left uncovered. P200 qualified it: in Learn ACTINV's steel bracket the cross-section band of the Eu-152 activity is
  4.65% with them and 0.0201% without. The sidecar is about 680 MB instead of 244 MB, and the catalog-1.3.0 sidecars
  stay under their own bundles. `actinv build-covariance --mf32-capture FILE.npz` appends the blocks.
- `actinv unfold PROBLEM MEASUREMENTS OUT`: the neutron spectrum from measured foil activities and reaction rates.
  Each foil is modelled with a full ACTINV solve over its irradiation and cooling, the fit is generalized least
  squares on ln φ with the MF=33 covariances, and the result gives each energy range's uncertainty. P195A qualified
  it: 94% of fifteen measurements inside their 95% intervals, closer than the prior in every IRDFF-II arm. Handbook
  chapter and `examples/unfold_foils`.
- `actinv maintenance PLAN [OUT]`: when jobs inside a shut-down machine may start, each worker's and crew's dose at
  each wait, the earliest wait every job allows, and, with a cost per person-sievert and per outage day, the cheapest
  allowed wait. It reads dose rates from run results, twins or tables. P197 qualified it against closed-form dose
  curves and seven ACTINV-computed components. The desktop app and the browser workbench have a **Maintenance**
  page that plans from the open result.
- Problems can run in the browser workbench where the site serves the browser's nuclear data: the page fetches the
  reactions a material reaches, solves, and repeats with more reactions until two rounds agree, keeping fetched
  files for later runs. P196A qualified it on 175 problems (57 held out): totals within 9e-7 of the whole library,
  and Chromium results identical to native. The library pack is not hosted yet.
- The desktop app's help links to the Learn ACTINV course and the handbook.
- `self_shielding.geometry.background: "potential"` lets the rest of the material dilute a resonance in geometry
  self-shielding: each resonance's optical thickness is divided by `1 + y * Sigma_m`, with `Sigma_m` the other
  nuclides' macroscopic potential scattering. A pure absorber is unchanged, and the default, `"none"`, keeps the
  published curve. The ledger records each nuclide's `Sigma_m`. On P178's four held-out models it cut the largest
  resonance-capture difference from OpenMC from 32.3% to 19.8% (P203); mixture self-shielding remains the qualified
  method.
- `uncertainty.sensitivity_method`: `"adjoint"` computes a band's sensitivities by one backward sweep per response
  instead of one forward tangent per parameter, about five times faster on a steel bracket with thousands of
  parameters. Its sensitivities agree with the forward method's to 7e-15 of each response on P202's problems. `auto`,
  the default, takes the adjoint when it needs fewer solves: 5.8x faster on that bracket (P202A).
- `uncertainty.sensitivity_lists: "counted"` writes only the sensitivities a band counts (those whose 100% change
  moves the response by more than 1e-12 of its value) and leaves roundoff out of the lists, so results with many
  parameters get much smaller. The band's numbers and reports are unchanged, and the default, `"full"`, keeps every
  list as before.
- `actinv build-covariance --mf33-from DIR` reads an input's MF=33 covariances from the file of the same name in
  `DIR`, so a sidecar can carry another evaluation's covariances for some reactions while the input still binds each
  target to the activation library by its SHA-256. The index records the file's SHA-256 as `mf33_source_sha256`; a
  build without the option writes the same sidecar as before.
- Mixture self-shielding takes pointwise tables instead of ENDF-6 evaluations: `self_shielding.mixture.pointwise_files`
  lists `actinv-pointwise-1` tables already at the run temperature, used as given over their whole energy range, so
  nothing is reconstructed. `actinv.openmc.export_pointwise` writes them from an OpenMC HDF5 library, and
  `ActinvR2SManager` shields every material with them by default (`self_shielding=None` turns it off). P178's copper
  case runs in 1.2 s instead of 71 s. P190 compared the mode with OpenMC's continuous-energy rates on P178's four
  models (see the OpenMC guide).
- An output path of `-` writes to standard output for every command that writes one text, JSON or CSV document
  (`waste`, `twin`, `eval-spread`, `maintenance`, `decide`, `budget`, `impurities`, `assimilate`, `reverse`, the
  exports, `inspect`, `new` and more); when it does, the human summary goes to standard error, so
  `actinv twin SPEC - | jq` works. Commands that write a directory or a binary file refuse `-` with a clear error.
- Unknown options suggest the nearest one (`--tabel`: did you mean `--table`?), `--option=value` works wherever
  `--option value` does, `--out`/`--output` and `--table`/`--tables` are accepted alike, and `--version` works after
  any command.

**Changed**

- A band counts a parameter only if a 100% change in it would move the response by more than 1e-12 of its value.
  Smaller sensitivities are roundoff from the solve: they are still reported and propagated, but
  `covered_parameters`, `total_parameters`, the coverage labels and `require_complete` ignore them, so more bands
  are complete. The band numbers do not change.
- Data catalog 1.3.0 (data-v1.3.0): the default MF=33 covariance sidecar takes IRDFF-II covariances for TENDL-2025's
  62 dosimetry reactions, with IRDFF-II's absolute variances (P188). Uncertainty bands of results that use those
  reactions change. The TENDL-2025-only sidecar stays available under its own bundle.
- MF=33 bands say where the covariance does not reach: a band reports `uncovered_rate_fraction`, the share of a
  reaction's rate at energies its covariance doesn't cover (MF=32 resonance ranges, for now), and a state-resolved
  row that is nonzero where its reaction total is zero no longer stops the run (P198).
- `actinv mesh` is about 1.7× faster on a P189-style mesh (TENDL-2025, rate pruning, photon groups as the cell
  output): the lean cell output no longer serializes photon lines and per-nuclide tables it then drops, the batched
  flux collapse uses its fixed-lane path for every library row, and rate pruning sorts its edges by counting. Results
  are unchanged, byte for byte.
- MF=33 uncertainty bands now cover state-resolved (MF=10) products. They take their reaction's covariance, fully
  correlated with the reaction total, where before they were left out of the band. This covers 43% of the TENDL-2025
  library's product rows, among them Co-58 from Ni-58(n,p), Al-26 from Al-27(n,2n), W-185, Ta-180 and Nb-92m. Bands
  that include such products widen. Their isomer-branching (MF=40) uncertainty is still not propagated, so their
  coverage reads `partial` and the response counts them in `parameters_from_reaction_total`.
- Mixture self-shielding (`self_shielding.mixture`) reconstructs each nuclide's pointwise cross sections once per run,
  not once per solve, and plans each material once. `actinv mesh` plans every distinct material before its cells
  solve in parallel. A 6-cell copper mesh took 123 s instead of 630 s. Results are unchanged, byte for byte.
- Mixture self-shielding computes the mixture's total cross section once per energy point, not once per nuclide,
  and walks each nuclide's grid instead of searching it. P178's Inconel 718 region (34 nuclides from pointwise tables)
  plans in 5 s instead of 70 s. Results are unchanged, byte for byte.
- Uncertainty runs use far less memory and run faster: `actinv run` writes its result as it is produced instead of
  building it as one string first, a band keeps only the nonzero entries of its collapsed covariance (20,672 of 126
  million for the TENDL-2025 bracket), and a band reads only the activation rows of the targets it reaches. On
  TENDL-2025 a one-band run peaks at 0.72 GB instead of 1.56 GB and takes 42 s instead of 58 s; a 128-band run peaks
  at 2.6 GB instead of 4.6 GB. Results are unchanged, byte for byte.
- A band now reads only its covered targets' values from the covariance sidecar instead of the whole file: with the
  TENDL-2025 + IRDFF-II + MF=32 sidecar (894 MB of values), an iron run with two banded responses peaks at 175 MB
  instead of 1.04 GB and takes 5.8 s instead of 10.2 s. A sidecar whose `values.npy` is stored uncompressed (written by
  `write_npz_stored_values`) is read by seeking to those values. Results are unchanged, byte for byte.
- Argument errors read the same everywhere: `--x needs a value`, `--x was given more than once`, and a stray word
  after a value is named as such (`unexpected 'b' after the value of --out`).
- Problem-file errors name the file and schedule step, list the allowed units and bases, and suggest the nearest
  field name for a misspelt one.

**Fixed**

- A spectrum whose group weights overflow or underflow when summed (for example two weights of 1e308) was normalized
  to zero flux. It is now rescaled first; ordinary spectra give the same bits as before.
- The browser workbench's sidebar has a fixed width; a width saved in the browser could widen it over the page.
- Several commands (`waste`, `twin`, `maintenance`, `eval-spread`, `mesh`, `doctor`, `reverse`) took an unknown
  option for an output path and wrote a file by that name; they now refuse it.
- `actinv study` counted a case as a contract gap when its error message happened to contain words like
  "coverage" or "not found", so a missing file could be filed as a gap. A case is now a gap only when its run was
  refused for missing data coverage (damage, KERMA or self-shielding tables, geometry or mixture resonance data, an
  uncertainty channel); geometry and mixture coverage refusals, filed as failures before, now count as gaps.
- The problem digest printed numbers between 0.001 and 0.1 with four fixed decimals, as few as one significant
  figure (0.00105 read 0.0011); they now keep at least four.
- `actinv build-library` lost digits when it collapsed a cross section times its product yields (MF=9 and MF=10
  rows, isomer branches among them) over log-log or log-lin segments that fall by many decades: the slope was taken
  as ln(1 + (y2 - y1)/y1), which cancels there, up to 1e-4 relative on a twelve-decade drop. It is now ln(y2/y1)
  unless the segment changes by less than a factor of two, where results are unchanged bit for bit. Libraries
  already built keep their values until rebuilt; the examples' outputs did not move.
- MF=33 uncertainty bands could grow to thousands of percent in a 14 MeV field. A state-resolved (MF=10) product
  row took its share of its reaction's absolute covariance as row / total, group by group; near thresholds TENDL-2025
  has such rows far above their total (Mo-97(n,nd) to Nb-95 by 7e13 at 14 MeV), and the share carried the total's
  variance up with it. A row above its total by more than one part in a million now takes no share there and that
  rate is reported outside the band, as where the total is zero (P199).

## v1.7.2 — 2026-11-02

**Added**

- `actinv.openmc`: the OpenMC R2S adapter is now part of the `actinv` Python package. After `pip install actinv`,
  `from actinv.openmc import ActinvR2SManager` replaces copying `contrib/openmc_r2s/actinv_openmc_r2s.py` (kept as a
  shim). It needs OpenMC 0.15.3 or newer, and `import actinv` still never imports OpenMC.
  - The library, decay data and solver default to the installed data catalog (`actinv data fetch`) and the `actinv`
    command of the installed package; `library=`, `decay_primary=`, `decay_fallback=` and `actinv_bin=` override.
  - Step 1 tallies only the flux and needs no depletion chain. `micro_kwargs={"chain_file": ...}` runs OpenMC's own
    cross-section step as before.
  - `load_results(path)` reopens a finished ACTINV-backed R2S run without re-solving; step 2 now also writes
    `activation/materials.xml`.
  - Under MPI, step 2 runs `actinv mesh` once, on rank 0, which alone writes the activation files; the other ranks
    read its result (a shared filesystem is assumed), and a failure on rank 0 is raised on every rank.
  - `uncertainty={}` adds a first-order band to every photon tally, in `results["dose_uncertainty"]`. It covers
    activation cross sections (MF=33), decay constants and flux-tally noise, plus the photon tally's own statistics.
    The run splits each photon tally by birth region and removes the copies afterwards. Tested on OpenMC 0.15.3 and
    0.16.0; not yet qualified against sampling.
- `self_shielding.mixture`: resonance self-shielding factors computed at run time from the material's own pointwise
  cross sections (narrow-resonance flux `1 / Sigma_t` of the whole mixture, integrated over each library group), from
  hash-pinned raw ENDF-6 evaluations. Overlapping resonances of different nuclides shield each other, which the table
  and the sigmoid model do not treat. Not yet qualified against measurements; see the specification.

**Changed**

- The `actinv` Python extension module is now `actinv._actinv`, re-exported by the `actinv` package. `import actinv`
  and the `actinv` command are unchanged.
- `build-shielding` no longer records the input directory in the table, so identical inputs give a byte-identical
  table wherever they are read from.
- Rate pruning is faster on large reaction networks: bounds already below a millionth of the keep threshold no
  longer hold the tightening of a cyclic group open, and the sweeps recompute only what changed. Results are
  unchanged; `ledger.rate_pruning` may list more dropped nuclides, with looser (still valid) bounds on nuclides that
  are dropped anyway.

**Fixed**

- `actinv data fetch` installs the two IAEA decay archives (ENDF/B-VIII.0 and JEFF-3.3) again for first-time users.
  The IAEA site now answers automated downloads with HTTP 403. When the IAEA URL fails, fetch takes ACTINV's
  byte-identical copy from the `decay-sources-v1` release, held to the same size and SHA-256. The catalog is
  unchanged.
- The Python source distribution's top-level `Cargo.toml` listed `crates/actinv-gui`, which the sdist does not
  ship, so tools that read the workspace from it failed. The workspace now lists `crates/*`.
- Self-shielding with `dilution: "composition"`: the analytic potential-scattering estimate for nuclides the table
  does not cover was 100 times too small (the ENDF channel radius was taken as femtometres), so materials whose main
  scatterers are light nuclides absent from the table (concrete, water) were over-shielded. Present since 1.1.0;
  default runs, which do not self-shield, are unaffected. Ledger entry 317.

## v1.7.1 — 2026-10-31

ACTINV 1.7.1 fixes resonance capture in libraries and shielding tables you build from R-matrix-limited evaluations,
fixes the cross-section sampler of `study.robustness`, and adds national clearance tables, a shutdown-dose source
covariance export, and options for building and applying self-shielding. The bundled TENDL-2025 data and default
results are unchanged.

**Fixed (libraries and shielding tables you build)**

- Capture from R-matrix-limited (LRF=7) resonance parameters summed the eliminated photon channels coherently across
  levels. Reich-Moore needs an incoherent sum. One level was right; with several, capture between resonances and in
  the thermal range was wrong.
  - **Affected releases:** 1.5.0–1.7.0.
  - **Affected commands:** `build-library` and `build-shielding`, for evaluations in this format.
  - **ENDF/B-VIII.1:** Ca-40, Cl-35, Cu-63, Cu-65, Fe-54, Fe-57, Pu-239, Rh-103, Si-28/29/30, Sr-88, V-51 and
    W-182/183/184/186. Thermal capture was off by factors from 0.09 (Ca-40) to 9.1 (W-183).
  - **FENDL-3.2c:** Fe-54, Fe-57 and W-182/183/184/186.
  - **Not affected:** TENDL-2025 has no such evaluations, so the shipped data is unaffected.
  - **Rebuild:** a library or shielding table built from these evaluations with 1.5.0–1.7.0.
  - **Check:** capture now matches NJOY/OpenMC at 0.0253, 1 and 10 eV for 13 of the affected ENDF/B-VIII.1 tapes.
- `study.robustness` cross-section sampling (MF=33):
  - Jacobi diagonalization now converges per pair. A 1e20 variance on a threshold row had stopped the sweeps early.
  - The log-normal covariance is moment-matched as ln(1 + relative covariance).
  - An indefinite block is repaired in correlation space, so every evaluated variance is kept.
- `actinv clearance --confidence` accepts only values in (0.5, 1). At or below 0.5 a cell could both clear and fail.
- Every command that writes a result refuses an output path that resolves to one of its own inputs. Before,
  `actinv run problem.json problem.json` replaced the problem with its result.
- `surrogate` keeps responses in the order given.
- `optimize --resume` checks that the run it resumes is the same problem and steps.
- Library index keys are read strictly.
- ENDF record allocations are bounded.
- NaN repair applies only to literal NaN fields.
- The library builder's fingerprint covers the tape normalization.
- The desktop app exports the problem as it was run, and does not open another problem while a run is in progress
  (in the next desktop preview; 0.6.0-preview.1 is built from 1.7.0).

**Added**

- `actinv clearance --jurisdiction de|uk|ca` evaluates against Germany's StrlSchV 2018 Anlage 4, the United Kingdom's
  EPR 2016 Schedule 23 Part 3 Table 2, or Canada's NSRDR Schedule 2. `--route` chooses among a table's routes.
  `--negligible` sets the level below which unlisted nuclides are not reported. `iaea` (RS-G-1.7) stays the default.
  The tables are converted from the official XML, and an independent reader checks every shipped value.
- `actinv export-r2s-cov` writes the shutdown-dose photon source and its covariance in factored form
  (`actinv-r2s-cov-1`): MF=33, half-life and yield columns shared by every region, and flux-tally columns per region.
- `build-shielding --profile none|endfb8|tendl` applies the same tape normalization as `build-library`.
  `build-shielding --workers N` processes evaluation files in parallel; the table is identical for any N.
- `self_shielding.geometry.profile` (`none`, `endfb8` or `tendl`) normalizes each resonance file before it is read, so
  ENDF/B-VIII.1 files such as Cu-63 are accepted. The app's geometry card has a Profile choice.
- Browser: one toolbar for file actions and appearance, a sidebar listing the setup steps in order, studies opened
  from a page of cards, and a Menu button in place of the sidebar on narrow windows.

**Changed (tables you build)**

- `build-shielding` integrates the resolved range to quadrature depth 16, so a table built with 1.7.1 can differ from
  one built with 1.7.0 for the same files.

## v1.7.0 — 2026-10-29

ACTINV 1.7.0 adds impurity screening for fusion materials (`actinv impurities`): which impurities of an alloy matter, at
which cooling times, and how much of each can be tolerated, with optional bounds over the nuclear-data uncertainty
(P158). The data catalog now ships a damage table, so dpa works with
no setup, and the FISPACT-II parity additions P152-P155 extend photon, fission-yield, uncertainty and damage handling.
The desktop and browser app is reorganised into numbered steps and now reaches most of the command line: new problems
from a cited material library and standard spectra (P162), Export, Impurities, Certify, Optimize, Compare, four waste
questions, Mesh & transport and Measurements pages, and results solved ahead of time in the browser.

**Added (desktop and browser app, presentation only; results unchanged)**

- The app is organised as numbered steps: Start, then five setup steps (Material, Irradiation & cooling, Source &
  spectrum, What to compute, Check & run) ticked as they become ready, with Summary first among the result pages.
  Guided tours cover setup and results; numbers and times are readable across pages; empty pages say what to do next.
- A new **Export** page saves, into a new folder (desktop) or one zip (browser): a report page `report.html` to read,
  share or print (the problem in sentences, activity, decay heat, contact dose and damage at shutdown and round cooling
  times, charts, what dominates, plain-language caveats, the waste classes when classified), SVG charts, the FISPACT-II
  style tables of `actinv report` in CSV, TSV, Markdown or text for all steps or one, and `result.json`/`problem.json`.
  The result bar is Open result…, Compare with…, Save result…, Export…; the inventory CSV button is replaced by Export.
- A new **Impurities** page, under Studies, sets up an impurity screen from the open problem (balance, fixed and
  impurity elements with their ranges, the steps, the endpoints with optional limits, the waste class to meet, and
  optional nuclear-data uncertainty with the number of calculations it takes), runs it with verification on the
  desktop, and reads results: each endpoint's worst case, largest contributor and tightest limit, and per step every
  impurity's contribution, nuclides and limits, with the bounds beside them. The browser sets up screens and reads
  results but does not run them.
- The sidebar groups pages as Start, Set up, Results, Studies and Tools; Studies and Tools fold away. **Start** asks
  what you want to find out and opens the page that answers each question.
- **New problem** opens an empty problem, and three cards fill it: a library material on Material (19 cited
  compositions, P162), a standard spectrum at the flux you type on Source & spectrum (D-T fusion, Watt fission,
  thermal Maxwellian, 1/E), and a standard schedule on Irradiation & cooling.
- **Check & run** lists every setting changed from its default, each with an Edit button. Nuclear-data paths and
  installation move to a new **Data** page under Tools, with **Verify the data** (every installed file against the
  catalog) and the commands that build your own libraries. Validate and Run show their outcome in a chip beside the
  buttons, and Run reads Running… N s while it works.
- **Certify** (`actinv decide`) checks limits at the edge of the nuclear-data band and ranks the measurements that would
  narrow the answer; **Optimize** (`actinv optimize`) searches up to 6 varied things for the best value of one quantity
  under limits; **Compare** (`actinv study run`) ranks up to 200 combinations of library materials, standard spectra
  and irradiation lengths. Optimize and Compare show their progress.
- **Waste class** asks which waste question you have: the class of this result, with the draft intrusion screen
  (`actinv waste`, `waste intrusion-screen`); the class of a container of items (`waste package`); every class
  reachable when activities are ranges (`waste bounds`); and how sure the class is (`waste uncertainty`).
- **Mesh & transport** imports a transport flux tally (OpenMC, MCNP meshtal or mctal, FISPACT-II, `actinv
  import-flux`), activates every cell with optional bands and resume (`actinv mesh`), writes the shutdown-dose source
  for OpenMC, MCNP, Serpent or ALARA (`export-r2s`, `export-r2s-joint`, `export-source`, `export-openmc-mesh`) and checks
  which cells clear their limits (`actinv twin`); any cell opens on the result pages. **Export** also writes a step's
  decay photons as an OpenMC or MCNP source (`export-openmc`, `export-mcnp`).
- **Measurements** replaces Assimilation. It fits the irradiation flux to measured activities (`actinv reverse`, or
  `reverse-qualified` with the nuclear-data uncertainty) and puts the fitted flux into the schedule, or narrows the
  loaded result's bands with a measured value. What to compute gains **Unmodeled error**, with **Estimate from library
  disagreement** (`actinv eval-spread`, over the responses that carry bands).
- The browser's Start page opens two results solved ahead of time with 1.7.0 (the iron example, and an impurity screen
  of a reduced-activation steel), served beside the app with a manifest of their version and SHA-256
  (`scripts/web_examples.py`). Small windows: content stays within the window, Start cards wrap, and the desktop toolbar
  wraps instead of covering Run.

**Added (P162: a material library and standard spectra; existing commands unchanged)**

- `actinv new OUT.json --material ID --source SHAPE --flux F [--irradiate DURATION]` writes 1 g of a library material
  under a standard spectrum at total flux F, irradiated for DURATION (default 1 y) and cooled to 1 h, 1 d, 30 d, 1 y and
  10 y; `actinv new --list` prints the materials and shapes. The library (`crates/actinv-core/data/materials-v1.json`)
  has 19 cited compositions, each marked as nominal, specification maxima or a measured heat, with its density and a
  note naming the trace elements it leaves out. The shapes (`fusion-14mev`, `fission`, `thermal`, `one-over-e`) are
  computed on the 709-group structure and agree with their analytic integrals to 6e-14.

**Fixed (P164)**

- The measurement-design report (`design.top_reactions`) solved each covariance block by Cholesky factorisation, which
  fails on the positive semi-definite blocks MF=33 often gives, so `actinv decide examples/decide/decision.json`
  reported every block, Fe-56 included, as `ill_conditioned` and ranked the nulls as zero (Ca-43 to Ca-47 first). The
  solve is now a pseudo-inverse with a range check, and computed blocks rank before uncomputed ones. Values of blocks
  the old solve computed are unchanged to 1e-12; no other field, band, verdict or nominal result changes.

**Added (CLI)**

- `actinv report RESULT.json --format html [--problem PROBLEM.json] [--out DIR]` writes the same report page, and with
  `--out` one SVG per chart beside `report.html`; `--tables`, `--step` and `--nuclides` are refused with `html`. Bare
  `actinv` and `actinv help` group commands by task.
- `examples/export_r2s` gives its flux mesh cell bounds, so its `export-source` commands run.

**Fixed (P161)**

- `pathway_closure` counts only populations above 1e-12 of the step's largest, the noise cut the code already applied
  to nuclides without chains. Residues of the rational decay approximation had made the quick start
  (`examples/fns_fe_5min.json`) report 4.117 (Mn-58 at 2.7e-28 atoms/g); it now reports 3.9e-15, and no other result
  field changes. The Pathways page shows the selected nuclide's own coverage and describes `pathway_closure` as
  whole-result.

**Fixed (P157 Amendment A)**

- `examples/impurities_ra_steel/base_spec.json` names its photon response `photon-response/nist-xcom-all.json`, a file
  the user builds with `scripts/build_photon_response.py`; no data catalog ships it.

**Changed (CLI)**

- `actinv waste budget` now writes its full result, with the verification block showing the miss, and exits 3 when a
  verification point misses, as `actinv budget` and `actinv impurities` do. It used to exit 1 and write nothing.
  `actinv waste budget uncertainty` now exits 3, after writing, when `verification_pass` is false; it used to exit 0.
- `actinv help study` says what `study run` does when a case fails: the case is recorded in `study_record.json`,
  whose verdict is then `incomplete`, and the command exits 0. Exit 1 means the study could not run.
- `actinv decide` resolves `catalog:` data names in its run spec, as `actinv run` does; it used to refuse them.
- Help: `export-r2s-joint` names its third argument `MESH_SPEC.json` (an `actinv-mesh-spec-1` document), and the
  `export-source openmc` example writes `source.xml`, the `<sources>` XML fragment it produces.

**Added (P158, an optional block; outputs without it unchanged)**

- `actinv impurities` takes an optional `sampling` block (the block of `actinv waste budget uncertainty`) and
  `confidence_level` (0.5 to 0.999, default 0.95). The factors of each correlated draw of the nuclear data are drawn
  once from the sampling plan of the full alloy at the plan composition (matrix, every impurity at its range maximum,
  balance remainder) and applied to every element solve of that sample, so the screen is again linear within a sample
  and P157's algorithm runs on each sample's responses. Each per-target endpoint entry gains an `uncertainty` object:
  median and k-th largest upper bound of the matrix-only, nominal and worst-case values and of each impurity's
  contribution, k-th smallest lower bound of each limit and of `joint_k` (statuses as `waste budget uncertainty`),
  class frequencies and the probability of meeting the target class with a Clopper-Pearson lower bound, and the
  fraction of samples in which each impurity is the largest contributor. A top-level `uncertainty` block carries the
  order statistic, coverage, failed samples and what is not claimed. The composition channel, a base spec with its
  own rate, decay or yield scales or gas production, and fewer samples than the order-statistic minimum (72 at 0.95)
  are refused before any solve. Verification re-solves the samples at ranks k - 2 to k + 2 of every established limit
  at 0.99 and 1.01 times their own limit with their own factors, and the sample behind every upper bound at its own
  composition, to 1e-6 relative above an absolute floor of 1e-12 times the endpoint's largest value in that sample
  (Amendment A: round-off far below the solver's numerical floor is not a disagreement); a miss exits 3 after
  writing. `keep_samples` writes each sample's factors, element responses and screen.
- `sample_stats::order_index`, the order-statistic index of `waste budget uncertainty`, is now shared.
- With bounds, the line `actinv impurities` writes to stderr gives the sample count and the re-solves of the samples
  behind the bounds, with how many missed.
- Worked example `examples/impurities_ra_steel/impurities_uncertainty.json` and the handbook section "Add nuclear-data
  uncertainty".

**Added (P157, a new command; existing commands unchanged)**

- `actinv impurities SPEC.json [OUT.json] [--no-verify]` (schema `actinv-impurities-1`, result
  `actinv-impurities-result-1`). From one coupled solve per element it reports, at each target step and for each
  endpoint (`activity.total`, `heat.total`, `activity:<nuclide>`, `dose.contact_proxy`, `clearance_index`,
  `waste_class`), the value with the matrix alone, at nominal and at the worst case over the declared impurity
  ranges, each impurity's gradient and contribution with the top product nuclides, a ranking, and with a `limit` each
  impurity's limit alone, with the others at nominal and at their worst case plus the joint scale factor. The Part 61
  class is given at nominal and over the ranges, with per-impurity class limits as `waste budget` reports them. Every
  reported composition is re-solved in full; a miss exits 3 after writing. `self_shielding`, `options.screen`,
  schedule `feed` and `uncertainty` are refused.
- `photon::contact_proxy_of_groups`: the contact proxy of a photon source summed from grouped nuclide sources, using
  the arithmetic of a run (the run path now calls the same per-group term). Run outputs are unchanged.
- Worked example `examples/impurities_ra_steel/` (illustrative values) and the handbook chapter "Screen a
  material's impurities".

**Changed (P156: damage defaults)**

- `build-damage --method kinematic` defaults each element's `E_d` to the per-element table NJOY2016 HEATR applies when
  no `ed` is given (heatr.f90 at tag 2016.80: Be 31, C 31, Mg 25, Al 27, Si 25, Ca 40, Ti-Cu 40, Zr 40, Nb 40, Mo 60,
  Ag 60, Ta 90, W 90, Au 30, Pb 25 eV; 25 eV otherwise), so an NRT value agrees with an NJOY-processed MT=444 library
  at the same energies. The flat 25 eV default is gone; `--displacement-energy EL=eV` still overrides it.
- arc-dpa displacements are counted at the reference `E_d` of the Nordlund et al. (2018) fit the constants come from
  (Fe 40, Cu 33, Ni 39, Pd 41, Pt 42, W 70 eV), whatever `E_d` the NRT quantities use. Tables built at the reference
  energy are unchanged.
- With an `actinv-damage-table-2` file, an element that `damage.displacement_energy_eV` omits takes the energy the table
  records; an explicit value must still equal it. The damage ledger names each element's source in
  `displacement_energy_source` (`spec` or `table`), and `displacement_energy_eV` there lists the energies used.
- `build-damage --method kinematic` sets a finite negative 0 K resonance reconstruction to zero as NJOY RECONR does
  (recorded in `channels.zero_k_clipped`) instead of aborting, and `--continue-on-error true` lists a failing evaluation
  in the table's `failed` array instead of stopping the build. Tables without either event are unchanged.

**Fixed (P156)**

- Reich–Moore (LRF=3) reconstruction keeps resonances of opposite AJ sign in separate channels, since the sign selects
  the channel spin, as NJOY RECONR does. Before, they shared one R-matrix and interfered. TENDL-2025 Al-27, Cl-37,
  Mn-55 and Si-29 are affected: Al-27's 0 K elastic moved by up to 10.9 % in 709-group groups between 0.33 and
  0.8 MeV, and its capture by up to 16 % pointwise near 345 keV. Thermal values are unchanged, and capture resonance
  integrals moved by at most 3e-5. The shipped v1.1.0 activation libraries predate the fix and are not rebuilt.

**Added (P156: shipped damage table)**

- Data catalog 1.2.0 adds the artifact role `damage-table` (optional, one per bundle) and the artifact
  `tendl-2025-neutron-damage`, a kinematic damage table on the 709-group structure for the stable and long-lived
  (half-life of at least one year) TENDL-2025 neutron targets, referenced by the four neutron bundles. Every v1.1.0
  artifact keeps its id and hash. A superseded notice may stay in the catalog unreferenced.
- `actinv data fetch` copies a file already present under an older version directory when its SHA-256 matches the
  catalog's, re-verifies the copy, and reports it as `copied` instead of downloading it.
- `actinv new` writes a `damage` section naming `catalog:tendl-2025-neutron-damage`, with no displacement energies.
  `new --data-dir` now writes paths under the catalog's own version directory.
- `actinv import-fispact` uses the catalog table when a neutron deck gives `ALLDISPEN` or `ATDISPEN` and `--damage`
  is not given; the energies are compared with the installed table's, or at run time when it is not installed.

**Added (P152, opt-in; defaults unchanged)**

- `photon.missing_spectra: "estimate"` (FISPACT-II `SPEK`). A nuclide with a mean electromagnetic energy and no photon
  spectrum gets an exponential spectrum `exp(-14 E / E_max)`, integrated exactly into the photon groups and scaled to
  its energy. `E_max` follows the dominant decay mode and is capped by the largest Q-value. Each step reports the
  estimated power, and the contact proxy and point-source dose as the value from evaluated spectra, the estimate and
  lower and upper bounds that hold for any spectrum of the same power below the cap. The point-source dose is given
  instead of withheld.
- `photon.exclude_xrays` (FISPACT-II `NOXRAY`). X-ray spectra are removed from the photon source after scaling to the
  mean electromagnetic energy; the removed power is reported per step.
- `actinv inspect decay DECAY_PATH NUCLIDE --estimated-spectrum` prints the estimated grouped spectrum beside the
  evaluated one.

**Added (P155: `actinv import-fispact`; an import without the new options is unchanged)**

- Four options that supply data a deck does not name, each file hashed into the spec: `--fission-yields FILE...`
  (ENDF neutron-induced yield files), `--self-shielding-table FILE` (Bondarenko table), `--resonance FILE...` (ENDF
  resonance evaluations) and `--damage TABLE` (a damage table; its recorded displacement energies, when it is an `actinv-damage-table-2` file,
  are compared with the deck's).
  An option the deck never uses is listed under `options_unused` in the import report.
- Fission keywords: `USEFISSION` fills `fission_yields.files` (else `unsupported`, naming `--fission-yields`),
  `NOFISS` forces no yield files, `CUMFYLD` sets `yields: "cumulative"`, `FISYIELD` sets `fission_yields.parents`
  (the parents are read from the yield files' own headers; the default U-235, U-238, Pu-239 set is intersected with
  the files and the dropped names are reported), `FISCHOOSE` sets `pathways.fission_parents`.
- Uncertainty keywords: `UNCTYPE` sets `uncertainty.channels` (type 2 is `approximated`: ACTINV propagates MF=33
  whenever a covariance is present), `SENSITIVITY SIGMA` sets `uncertainty.voi` (`approximated`; `LAMBDA` stays
  `unsupported`), `MCSAMPLE` and `MCSEED` are noted beside it and `unsupported` without it, `ERROR` sets per-reaction
  `cross_section_uncertainty` overrides (`approximated`; -1 is noted), `COVARIANCE` is noted.
- Self-shielding keywords: `SSFGEOMETRY` (with `SSFCHOOSE`) sets `self_shielding.geometry` from `--resonance` and
  `DENSITY`; `PROBTABLE` sets `self_shielding.table` from `--self-shielding-table` (`approximated`); `SSFDILUTION`
  sets `dilution_overrides`, converting FISPACT-II's group numbers (1 is the highest energy) to ACTINV's 0-based
  ascending index. Without the option each is `unsupported` and names it.
- `XSTHRESHOLD` and `DEPLETION` are noted; `RESULT` is noted (a converted deck always runs its own
  inventory). The `IRON`, `READSF`, `USESPALLATION` and `USEXSEXTRA` reasons were corrected.
- Photon keywords: `NOXRAY` sets `photon.exclude_xrays` (`mapped`), `SPEK` sets `photon.missing_spectra: "estimate"`
  (`approximated`: a mean-energy exponential shape by decay mode, with certified lower and upper dose bounds), and
  `READGG` sets `photon.group_structure: "custom"` with `group_boundaries_eV` read from the files file's `ggbins` entry
  (`mapped`; `unsupported`, naming `ggbins`, when the file is missing, unreadable or malformed). The importer writes
  no `options.outputs` list, so the default outputs build the photon source.
- Damage keywords: `ALLDISPEN` and `ATDISPEN` set `damage.displacement_energy_eV` over the deck's elements (an
  `ATDISPEN` value overrides `ALLDISPEN` whatever the order) and `damage.table` from `--damage`. They are `mapped` when
  the table records the same energy for each element (or is a table 1, which records none) and `unsupported` otherwise,
  with the `actinv build-damage --method kinematic --displacement-energy EL=eV` command that builds a matching table.
  An element the deck gives no energy for takes the table's recorded energy, else FISPACT-II's default (25 eV outside
  its table 8). With `--damage` and neither keyword, the `damage` section uses those defaults, as FISPACT-II computes
  displacement rates by default.

**Added (P153; all opt-in, default results unchanged)**

- `fission_yields.energy: "rate_weighted"` mixes the evaluation's tabulated yield sets by each parent's fission rate
  in the spectrum, per parent and per distinct step spectrum, with piecewise-linear weights over the incident-energy
  grid (FISPACT-II `FISYIELD`). The weights are in `ledger.fission_yield_weights` and the certificate.
- `fission_yields.parents` (`include` or `exclude`) selects which parents' fission feeds products (`FISCHOOSE`).
  A deselected parent's fission rate goes to leakage and is booked in `ledger.fission_unselected_to_leakage`.
  Naming a parent without a yield file or without fission in the library is refused.
- `fission_yields.yields: "cumulative"` uses the MF=8/MT=459 tables (`CUMFYLD`) and reports the double counting it
  introduces in `ledger.fission_cumulative_overlap`.
- `pathways.fission_parents` limits route attribution to fission edges of the named parents; the inventory is
  unchanged and the rest is unexplained in the closure.

**Added (P154)**

- `actinv build-damage --method kinematic` computes damage energy from the evaluation's own angular and energy
  distributions (ENDF MF=3, MF=4, MF=6) instead of requiring a processed MT=444: elastic scattering, discrete
  two-body levels, single-particle continua and capture, on the 0 K reconstructed grid, through the
  Lindhard-Robinson partition. Channels it cannot compute are reported with their cross section and a kinematic
  upper bound on their damage energy, never as zero. The output is an `actinv-damage-table-2` file; `--displacement-energy
  EL=eV` (repeatable, default 25 eV) sets the displacement energy, `--capture-photons evaluated|one-photon|per-photon` the capture
  recoil treatment, `--continuum-recoil kinematic|evaluated` whether continuum channels take the recoil from momentum
  conservation (default) or from the evaluation's own recoil spectrum (NJOY HEATR's treatment).
- A run with a table-2 file adds exact-NRT and arc-dpa displacement outputs (`dpa_nrt`, `dpa_arc`, rates and
  cumulative, per element too), the uncovered upper bounds and, when gas output is requested, `he_appm_per_dpa`. The
  linear `dpa` is unchanged and equals the table-1 value for the same totals; a spec displacement energy that
  differs from the table's build value is refused.
- Default `build-damage` and runs with table-1 files are unchanged.

## v1.6.1 — 2026-10-21

**Fixed**

- A trace-mode run with pathway output (the default outputs) could stop with `index out of bounds` in the pathway
  decomposition. This happened when a bulk nuclide's reaction product has no decay data, so the product is the
  leakage state, and that source's column held a positive round-off value at a real nuclide. Found on unpruned W, 7 h
  (P149 S6). A source whose first product is the leakage state feeds only that sink, which is never a pathway
  target, so it now carries no chain. Runs that completed in 1.6.0 give the same results.

## v1.6.0 — 2026-10-20

**Changed (default results)**

- Rate pruning drops a nuclide only when a proven bound on its population over the whole schedule is below
  `bmin_atoms_per_g`. The bound sums every converging parent, limits each edge by its share of the parent's losses,
  and bounds cycles only through a certified contraction; otherwise they are kept and listed in
  `unbounded_components`. The previous rule took the largest converging path and could under-estimate a population.
  `ledger.rate_pruning` replaces `removed_heat_W_per_g_bound` with `dropped_*`, `kept_*` and total
  `activity_Bq_per_g_bound` / `heat_W_per_g_bound` bounds, and each dropped nuclide carries `atoms_per_g_bound` and
  `feed_atoms_per_g_s_bound`; the `options.screen` certificate widens heat and activity responses by these bounds.
  The CI end-to-end case keeps 38 states instead of 40. Over the 132 FNS experiments at the default threshold,
  19 change heat by more than 1e-6 (at most 1.38 %) and activity by up to 48 %, only at the end of irradiation
  (Be-8 from C-12(n,n'α)); every change is inside its bound (P148; P148 closed FAIL on its CI gate and P150 qualified
  the same solver).

**Added**

- Python: `actinv.waste.classify`, `budget`, `bounds`, `composition`, `composition_solve` and `intrusion_screen`, and
  `actinv.twin`, take a spec path or a dictionary with `base_dir` and return the result the CLI writes (or its exact
  text with `text=True`); `actinv.waste.summary` flattens a classification result to one row per component and target
  step. Refusals raise `ValueError`; calls print nothing (P143).
- `actinv waste uncertainty SPEC [OUT]` (and `actinv.waste.uncertainty`): Part 61 class probabilities under
  nuclear-data uncertainty. The problem is re-solved for each correlated draw of the `study.robustness` channels
  (MF=33 cross sections, decay constants, fission yields, flux, composition) and every sample is classified with the
  nominal evaluator. The result gives class frequencies with two-sided Clopper-Pearson intervals, the class
  established at a confidence level (at least 72 samples at 0.95), nearest-rank percentiles of each table sum, and
  the coverage of the sampled channels. The probabilities are conditional on the sampled channels (P145).
- `actinv waste budget uncertainty SPEC [OUT]` (and `actinv.waste.budget_uncertainty`): impurity budgets under
  nuclear-data uncertainty. Each sample draws the `study.robustness` channels once and applies the same factors to
  every element solve of the class budget; the budget at a confidence level is the order-statistic bound of the
  per-sample suprema of each impurity and of the joint specification scale factor (at least 72 samples at 0.95),
  with binding-constraint tallies, a verification re-solve around the reported rank, and the coverage of the sampled
  channels. Upper bounds only: a positive lower bound leaves the budget not established (P146).
- `actinv waste package SPEC [OUT]` (and `actinv.waste.package`): the class of one container of discrete items under
  the NRC concentration-averaging and encapsulation BTP (Revision 1, 2015). Items (activated metal, contaminated
  material, design-radioactivity components, sealed sources, cartridge filters) are tested against BTP Tables 2 and 3
  and the Factors of 2 and 10 at each candidate class, failing items are removed and classified alone, sectioned
  components are merged, the 37 MBq and highest-item screens are optional, and encapsulation earns the BTP volume and
  mass credit under the 14 % loading, 331 ft3, 0.2 m3 and 500 kg rules and the Class C cap. The BTP numbers are bundled
  as `waste_us_nrc_btp_2015_v1.json`. The result holds only under the readings recorded in it; blending, alternative
  approaches, 10 CFR 61.58 and site licence conditions are not covered (P147).

**Added (desktop and browser)**

- Waste classification in the desktop and the browser workbench (P144; the look is unchanged). The desktop gains
  a **Waste class** page in the EXPLORE group: from the loaded result it builds an ordinary `actinv-waste-spec-1`
  document, fills the nuclide properties from the run's decay data (marked overrides allowed), classifies it with
  the CLI's own evaluator in process, and shows each selected step's class, governing table and column, sum,
  margin and binding nuclides, a class-by-cooling-time strip and the earliest step within each class. Save the
  spec with its result input and the result exactly as `actinv waste` writes it. The browser workbench opens waste
  results, intrusion-screen results and twin results with `waste_classification`, shows the same tables, and
  opens, edits and downloads waste specs; it never classifies. Fourteen desktop pages; desktop 0.5.0-preview.1.

## v1.5.0 — 2026-10-16

**Changed (dependencies)**

- `zip` 9.0.4. Upstream yanked 8.6.0 and every earlier release on 2026-10-16 after security advisories about archive
  extraction; ACTINV calls no extraction API. Library and covariance builds are byte-identical to 8.6.0 builds, and
  all three shipped libraries read identically (P141). `cargo install actinv-cli` works again without `--locked`.

**Added (desktop and browser)**

- Desktop 0.3.0-preview.1 and the browser workbench: optional Avila Labs account sign-in. The
  browser has a Sign in button and a first-visit prompt; the desktop uses a device sign-in
  approved in the browser. Nothing from a calculation is sent, and every feature works without an
  account. Handbook page "Avila Labs account (optional)".
- Tool launcher, new application icon and tool marks (window icon, favicon, installer icons).

**Changed (desktop 0.4 interface; the look is unchanged)**

- Thirteen pages in three groups. Setup gains **Outputs**, one place for everything a run computes (step summary
  and depletion, decay photons and dose, production pathways and routes, regulatory tables, geometry
  self-shielding, uncertainty), with the solver's own conflict message. Results: **Charts** (the old Results page),
  **Tables** (the `actinv report` tables per step, CSV identical to the CLI), **Photons & dose**, **Pathways** (first
  products and full routes with closure), Ledger & certificate, with one shared result bar. Tools: Sweep,
  Assimilation, Advanced JSON.
- The browser workbench gains the same pages and controls (it still never runs the solver). Files pinned in the
  browser are recorded by file name and SHA-256.
- **Import FISPACT-II deck** in the toolbar (Ctrl/Cmd+I): the importer's per-keyword report, Strict, required
  additions linked to the page that fixes them.
- Outputs also covers the 1.4 options that were JSON-only: gas production, and each uncertainty channel (MF=33,
  half-lives, fission yields, flux tally statistics, with the per-group relative errors pasted on the card; flux
  alone needs no covariance file). The gamma projectile is on Overview & data.
- Irradiation & cooling: a Drive per step (flux multiplier, wall loading, power W/cm3 or W/g) with the kerma-table
  and density requirements shown; Material gains an optional density.
- Fixed: with no `options.outputs` the output switches showed three outputs while the solver computed five, and the
  first click turned photons and pathways off; wall-loading and power steps were labelled Cooling and could not be
  edited.

**Added (library structure for the 0.4 interface)**

- `actinv report --tables regulatory`: a new opt-in table of the non-dose radiological responses (clearance and
  waste indices, A2 and activity limits) per step, with activity coverage. The default table set is unchanged.
- The report tables and the FISPACT-II deck importer moved into `actinv-core` (`actinv_core::report`,
  `actinv_core::fispact_import`), and the data catalog into `actinv-data` (`actinv_data::catalog`), so the browser
  workbench can use them. `actinv report`, `actinv inspect` and `actinv import-fispact` output is byte-identical.
- Problems that name `catalog:` data now resolve against `ACTINV_DATA_DIR` or `actinv-data` beside the problem in
  the desktop app's input resolution, and `check_files` names an unknown catalog id.

**Fixed (2026-10-15)**

- Trace mode held radioactive initial material constant (P133): `auto` now also weighs bulk decay over the
  schedule and selects coupled when any initial nuclide decays by 1e-6 or more; explicit trace is refused there.
  Restart or cooling runs from an activated inventory that did not set `coupled` should be rerun.
- Trace-mode pathway attribution (P134) ignored the step's flux multiplier and spectrum override, and lost
  production after a cooling gap; `pathway_closure` showed the error. It now uses the solve's own matrices, and
  power-driven steps report pathways over their realized sub-intervals.

**Changed (P140 hardening pass; affects default results)**

- The ledger gains `unmodelled_decay_branches_to_leakage`, the decay branches with a mode the chain does not model
  (present only when nonzero).
  A fission after another transition (RTYP 2.6, beta-delayed fission) is counted there and is no longer counted as
  spontaneous fission of the parent, so `spontaneous_fission_branches_to_leakage` falls (129 to 126 on the shipped
  data). Inventories are unchanged.
- Pathway attribution (`pathways`, trace mode) now includes production fed by the decay of a radioactive bulk
  nuclide, and `pathway_closure` is 1 when a nuclide in the inventory has no chain at all. Results change only for
  materials with such a nuclide: Mo-100 double-beta decay is the leading Ru-100 route in SS316, W-186 alpha decay
  feeds Hf-182 in tungsten (the shipped shielding example's closure falls from 0.98 to 5e-16), and the natural-uranium
  closure falls from 1.0 to 4e-15. Inventories are unchanged.

**Fixed (P140 hardening pass; opt-in features)**

- Geometry self-shielding uses a resolved resonance only inside its range's [EL, EH] and reports the others as
  `resonances_outside_range`. TENDL-2025 W-186 (resolved to 4341 eV) loses its factors above that energy; ENDF/B-VIII.1
  W-186 loses one group above 10 keV. `geometry.density_g_cm3` defaults to the material density and a disagreement is
  refused. Multi-isotope MF=2 files are keyed by isotope.
- `summary.depletion`: a declared removal is a channel of the table; trace fractions use a cumulative exponent (FNS Fe
  fractions moved by 2.6e-5 relative); no uncertainty is invented for an excluded covariance block. `actinv report`
  gains a `depletion` table and says when the summary trimmed a row.
- Schedule controls and power: refusals for a rebin that lands no flux or reaches outside the spectrum, the 14 MeV
  wall-loading fallback for non-neutron projectiles, `kerma` in decay-only runs and damage rows without heating; an
  empty partition is no partition and a partition moves composition isotopes outside the chain; power steps that do
  not converge warn on stderr.
- Sampling statistics: one sample has no standard deviation, correlations and bootstrap errors need at least three
  samples, and `first_order` reads `not_comparable` when channels beyond `cross_section_mf33` are sampled. The route
  search no longer lets one source starve others and reports truncation per target.
- `actinv import-fispact`: three-letter keyword abbreviations (`TOL`, as in the CoNDERC fission decks), NOHEAD, MCSEED and the legacy
  switches; an unknown word ends a nuclide list; superseded `TIME` lines, `OVER` after a step and `DOSE 1` after
  `DOSE 2` are reported as they act; deeply nested or huge `PULSE` loops are refused before expansion; 10,000 `OVER`
  sub-keywords import in linear time; BOM, bare CR and non-UTF-8 bytes are handled.
- `actinv inspect` knows every named group structure, honours `rebin`, and compares boundaries at the solver
  tolerance; `resolve_inputs` and `--files` checks cover every path-bearing field.

**Fixed (P140, photon outputs and regulatory tables; all opt-in features, defaults unchanged)**

- `photon.bremsstrahlung` used the decay record's STYP 1 average energy (per decay of the parent) as the energy of
  one electron per decay. It now uses `f` electrons per decay (the beta-minus branching) of energy `ER / f`; a nuclide
  with no beta-minus mode is a missing input. Partial beta emitters such as Cu-64 (about 2.6 times more energy) and K-40
  change; pure beta-minus emitters do not. New `electrons_per_decay`, `zero_lower_edge_energy_fraction` and
  `energy_closure` fields.
- The point-source dose is `null` while decay-record gamma power has no photon spectrum, and for a distance, mass or air
  density that is non-finite or out of range. `photon.point_source` and `photon.bremsstrahlung` are refused when
  `options.outputs` excludes both `photons` and `dose`.
- Radiological tables: optional per-response `unlimited` and `covered_by_parent` lists. Unlimited A1/A2 rows and
  progeny included in a parent's value are covered with zero contribution instead of being reported missing or counted
  twice, so `require_complete` works for activation inventories. The bundled tables were regenerated, so their SHA-256
  values changed; specs that declare a bundled hash must use the new one. A misspelled `radiological.responses`
  selector for a bundled table now fails at validation.

**Added (FISPACT-II parity program, 2026-10-15; all opt-in, default results unchanged)**

- Step summary (`summary`, `material.density_g_cm3`; P122):
  - full inventory with grams, Bq, α/β/γ W and half-life;
  - Ci, activity and heat ex-tritium, per-cm³ and absolute totals;
  - an exact branching-weighted activity split by decay mode;
  - element table;
  - dominant lists with cumulative percent and counts to 90/99 %;
  - MIND/NOSTABLE filters.
- Depletion table (`summary.depletion`; `DEPLETION`): per step and initial nuclide, atoms at start and end,
  step and cumulative depleted fraction, and the removal rate split into decay and reaction channels by MT with
  each channel's share. The rates are the solver's own, so the shares sum to one. With an MF=33 covariance each
  channel also reports the relative standard uncertainty of its one-group rate, and the total includes the
  correlation between channels.
- `actinv inspect {decay, xs, yields, library, groups}` (P131): query decay data, group and one-group
  cross sections for a spectrum, independent and cumulative fission yields, and group boundaries, as JSON or a
  table.
- `actinv report RESULT.json` (P132b): FISPACT-style `TAB1` to `TAB4` tables, step totals, dominant
  and element tables, and a plot-ready `timeseries` (`GRAPH`, `NUCGRAPH`), rendered from an existing
  result as csv, tsv, markdown or text. Exact `{:e}` values with units in the headers; columns the
  result lacks are omitted and named, never filled in.
- All FISPACT-II neutron group structures, fispact-66 to fispact-1102 (to 1 GeV), and an opt-in high-energy
  residual-production splice for `build-library` (P130).
- Geometry self-shielding (foil, wire, sphere, cylinder) by the universal sigmoid curve, and per-group dilution
  overrides (P129).
- Geometry self-shielding reads R-matrix-limited (LRF=7) evaluations (ENDF/B-VIII, FENDL-3.2c), deriving the
  neutron and capture widths from the spin-group channel widths or reduced-width amplitudes (P139).
- `study.robustness.statistics` (FISPACT-II `SENSITIVITY`/`MCSAMPLE` output): per-response sample distribution
  (mean, std, skewness, exact order-statistic percentiles, histogram), input-output Pearson and Spearman
  correlation tables by sampled parameter, a response-response correlation matrix, and bootstrap standard errors
  of the sampled std and percentiles next to the first-order std. Absent by default; existing records unchanged.
- Photon and regulatory outputs (P123): the Steiner 22-group photon structure, point-source dose rate in air at a
  distance (`photon.point_source`), a separately reported bremsstrahlung component (`photon.bremsstrahlung`), the A2
  index, and opt-in bundled tables (IAEA SSR-6 A1/A2/exempt values from 49 CFR 173.435/436; Euratom 2013/59 Annex VII
  clearance and exemption levels). ICRP 119 dose coefficients are not shipped; `scripts/regulatory/fetch_icrp119.py` builds the table locally.
- Schedule and data controls (P124): in-run spectrum conversion between group structures (`spectrum.rebin`),
  first-wall-loading normalization (`wall_loading_MW_m2`), instantaneous elemental partition at step start,
  per-nuclide and per-MT cross-section, half-life and uncertainty `overrides`, and decay-only runs without a library.
- Fission (P125): spontaneous-fission products from MT=454 yields, cumulative fission count, burn-up (% FIMA and
  MWd/kg HM) and the spontaneous-fission neutron source (`options.fission`).
- Power normalization (P126): a groupwise kerma table (`scripts/build_kerma_table.py` from NJOY HEATR output),
  instantaneous nuclear heating per step, and `power_W_cm3`/`power_W_per_g` steps whose flux is renormalized on
  adaptive sub-intervals. FISPACT-II normalizes once per step; `max_substeps: 1` reproduces that.
- Pathways and routes (P127): multi-link routes with loops and generic pathways, each integrated exactly through
  every schedule step, with a per-target closure of what the listed routes leave unexplained.
- Triton and helion projectiles, and schedule-level library switching (P128).
- `actinv import-fispact DECK.i` (P132, P138): converts a FISPACT-II input deck into an ACTINV spec, with a sidecar
  reporting every keyword as mapped, approximated, noted or unsupported (`--strict` fails on unsupported). All 132
  public FNS decks import; POWER, WALL, PARTITION, OVER, GRPCONVERT, DOSE 2, GROUP, BREMSSTRAHLUNG, PATH/ROUTES and
  ATWO are mapped.

**Added**

- `actinv waste composition solve SPEC.json [OUT.json]` creates pure-element
  responses with native ACTINV runs, projects the declared bounded mixture,
  and verifies each distinct extremum witness composition plus a canonical
  feasible reference with full runs. It retains solver/audit evidence and
  preserves P108 projections. This checks selected points; it does not bound
  solver or nuclear-data error, infer probability, or qualify disposal
  acceptance. See the public waste handbook for schema, limits, and scope.

- `actinv waste composition COMPOSITION.json [OUT.json]` projects caller-declared
  fixed-rate affine pure-element responses over explicit natural-element
  wt-percent bounds summing to 100%. It reuses the conservative P107 activity-box
  evaluator; it does not run activation or qualify the caller's physical
  linearity assumption. See the public waste handbook for the schema and limits.

- `actinv waste bounds BOUNDS.json [OUT.json]` classifies whole-component,
  caller-declared absolute activity intervals under the bundled U.S. Part 61
  pack. It emits endpoint evaluations, row and constraint ranges, coverage, and
  a conservative class superset. These rectangular bounds are not probabilities
  or propagated uncertainty; see the public waste handbook.

- `actinv waste` and `actinv waste budget`: nominal U.S. Part 61 component
  classification and verified class-specific impurity limits under an explicitly
  selected rule pack. Component mass/volume, aggregate categories, table margins
  and external-tritium coverage are reported. (P105; nominal single-component scope)

- `actinv export-source alara`: adds ALARA to the pinned `export-source` photon-source adapter
  surface (P57). Writes one `.photonSrc` file per cell (`TOTAL\t<time>\t<densities…>`) under
  `OUT_DIR`, plus a provenance index `actinv-alara-index.json` carrying the group centroid grid
  and per-cell σ. `--shutdown-t-s T` is required; cooling is `step_t_s - T`, refused if cells
  disagree on `step_t_s` or cooling is negative. Verified against `nucleide` 0.16.0's own ALARA
  photon-source reader and `r2s` zone-tagging API (`contrib/nucleide_r2s`), and against PyNE's
  `photon_source_to_hdf5` splitting/indexing rules (PyNE itself not installed). (P102)

## v1.4.0 — 2026-10-01

**Added**

- `actinv budget`: impurity budgets for the IAEA clearance index from one coupled solve per element,
  with the spec margin factor, single-impurity limits (or the reason none exists), top nuclides and
  uncovered activity per target. Every emitted limit is re-solved at its composition and compared
  with the prediction; `--no-verify` skips that. See `docs/BUDGET.md`. (P79)
- `contrib/openmc_r2s`: an OpenMC 0.15.3 `R2SManager` subclass that replaces OpenMC's depletion step
  with an `actinv mesh` run and hands the decay photon sources back to OpenMC. Step 1 tallies only
  the flux, so 709-group runs do not tally every chain reaction. Unit tests run without OpenMC
  installed (skipped) or with it; known limits are listed in its README.
- Python: `actinv.budget(budget, base_dir=None, verify=True)` runs an `actinv-budget-1` mapping or file
  and returns the `actinv-budget-result-1` document, identical to `actinv budget` apart from timing
  keys. A file is passed through verbatim, so `budget_sha256` is the file's hash, as on the command
  line. A failed verification is returned in the document, not raised (P87, P89).
- `options.gas` (off by default): hydrogen and helium isotope production. Light ejectiles of every
  covered MT, and decay alphas and protons, enter the chain as ordinary nuclides (H1, H2, H3, He3,
  He4). Each step reports per-species `atoms_per_g`, `produced_atoms_per_g`, produced `appm` and
  `inventory_appm`, the FISPACT-II `APPM OF` convention with initial content included. Against
  FISPACT-II/TENDL-2017 on the 132 FNS experiments, 403/403 gated pairs agree within ±10 %.
  With gas off, output is byte-identical (P92, P95).
- Transport-tally statistical error as an uncertainty channel: `uncertainty.channels: ["flux"]` with a
  per-group `spectrum.relative_error` propagates each group's declared relative error to first order
  (sensitivity dR/d ln φ_g, diagonal), flux-only with `covariance` omitted or alongside MF=33. Each
  response reports `flux_sensitivities` and the fully correlated bound `flux_fully_correlated_bound`.
  Checked against central finite differences on an unseen spec set (2097/2097 within tolerance) and
  against sampling on the P32 cube (P93, P96, P97).
- Mesh `cell_result_fields` accepts dotted `steps.<field>[.<key>...]` entries, built directly from the
  selected fields without serializing the whole result. The OpenMC R2S adapter now keeps only
  `steps.photon_source.groups` per step: `ss316_r2s` cells are 1.26x faster at 1 thread and write 4.6 %
  of the bytes. Output without dotted entries is unchanged (P90).
- Photonuclear (incident-gamma) activation: `build-library --projectile gamma` builds 162-group libraries
  from the TENDL `g` sublibrary, and `projectile: "gamma"` runs them with photon-labelled flux, including
  OpenMC photon tallies and mesh runs. Single-neutron production is counted once, MTs without MF=8 resolve
  their ground-state residual from the MT definition, and photofission is a total only (yields fail
  closed). Under `--profile tendl`, the TENDL-2017 IZAP=0 photofission total is accepted (P98) and MF=3
  tables that start above threshold are extended below their first point by the MF=10 state sum, so the
  threshold group is kept (P100). Against FISPACT-II's processed TENDL-2017 `gxs-162` records on 8
  nuclides, 95/95 non-MT5 one-group values agree within 2e-3 (max 1.3e-6). FISPACT-II's MT5 residual
  production follows a different processing rule, which is reproduced within its printed precision on all
  1,002 sections; ACTINV integrates the MT5 product exactly (P101). Gamma libraries are not yet
  published through `actinv data fetch`.

**Fixed**

- `build-library` without `--decay` could label two physically different isomer states with one
  canonical LISO: rank-compressed labels collided with catalog-matched ones. Such rank-mapped rows are now
  explicit leakage with a ledger line recommending `--decay`. Builds with decay data are byte-identical
  (P99).
- Trace mode dropped production into nuclides that are also bulk constituents: from a tracked precursor
  (Fe-59 → Co-59 in a cobalt-bearing alloy) silently, from another bulk nuclide into the
  `bulk_production_dropped` ledger. Such products now get a tracked state beside their constant reservoir,
  so trace mode approximates only the constancy of the bulk. Composition additivity in trace mode went
  from 0.51 to 6.8e-12 (P75b → P77). Trace-mode results for multi-element materials move; coupled mode is
  bitwise unchanged.
- A tracked nuclide's activity overwrote the bulk activity of the same nuclide in the output and the
  response snapshot instead of adding to it.

**Performance**

- Groupwise collapse loops only over the intersection of the flux window and each row's stored span:
  bitwise identical, mesh runs 2.0–3.4× faster (P77).
- Mesh runs collapse the cross sections of up to 16 cells in one pass over the library, each cell
  in its own accumulator in the original order, and single runs no longer clone the decay table
  when no `decay_scale` is given: bitwise identical, one-thread mesh runs 1.33–1.77× faster (P81).
- Mesh cell records carry the cell's result text verbatim instead of parsing it back and serializing
  it again on the writer thread: byte-identical output; SS316 with photon output 1.77× faster at
  3 threads, small records unchanged (P83).
- Prepared-run cache (workbench sweeps, `actinv worker` and the other cached-run commands): once a
  cache has seen two spectra for otherwise identical inputs, it keeps groupwise prepared data in
  memory and collapses each new spectrum from it. Before this change, every new flux level built,
  wrote and read back a 6.9 MB collapsed artifact under the prepared cache. Results are bitwise
  identical. A flux-only slider move on SS316 went from about 2.5 s to about 0.15 s (17×). The
  groupwise slot holds about 275 MB in memory for TENDL-2025 at 709 groups (P85, P86).

**Changed**

- Study `first_order_comparison`: the internal first-order leg now solves tangents only for
  covariance-covered cross-section rows with nonzero variance and contracts the covariance over its
  nonzero entries. Uncovered and zero-variance parameters contribute exactly zero, so first-order
  standard deviations are bitwise identical to the dense path (Fe gate 7/7,
  `results/g1_d2_tangent_restriction.json`); the leg reports `tangents_integrated` and
  `active_parameters`. Ordinary runs are unchanged. `ACTINV_DENSE_COMPARISON_TANGENTS=1` forces the
  dense path. Restricted mode refuses `voi`, `design` and `isomer`, which index sensitivities
  positionally. The U-235 end-to-end comparison remains unverified.

- Workbench live sweep: the P70 flux-scaling shortcut is removed, so every slider position is
  solved, including positions that change only `spectrum.total`. Its optical-depth bound did not
  cover bulk burn-up or second-order production, and on TENDL-2025 it never certified at realistic
  fluence (P75). The v1.3.1 release notes describe this as `options.flux_scale`; no such spec option
  existed, only the workbench path. (P78)

## v1.3.1 — 2026-09-28

**Fixed**

- `actinv-core` crate packaging: the bundled IAEA clearance table was included via a path outside
  the crate root, so `cargo publish` verification failed and the PyPI source distribution could
  not build. The table is now packaged inside the crate (`crates/actinv-core/data/`,
  byte-identical to `data/clearance_iaea_2004.json`; a drift guard in
  `controls/g2_p54_exactness.py` keeps the copies equal). Supersedes v1.3.0.

## v1.3.0 — 2026-09-28

**Added**

- `actinv assimilate` folds an `actinv-assay-1` measurement into response bands — scalar assays,
  multi-nuclide `entries` (one HPGe count updates several bands, worst-of verdict), and `mixture`
  assays measuring `Σcᵢ·xᵢ` via a Kalman H-row update with an emitted correlation matrix. Kalman
  gain and a consistent/marginal/conflict verdict are reported per response; `--emit-result` writes
  posterior bands into a chainable run result, and results persist the joint ln-space Gaussian under
  `assimilated.state` so later assays condition correlated siblings.
- `actinv twin` — facility-scale clearance over mesh output: per-cell certified band margins,
  components rollup, dose-point point kernels, per-cell materials, per-cell assays with declared-ρ
  propagation and dose-share inversion, and `assay_recommendations` naming the assay precision that
  would clear each restricted (cell, time, limit).
- `actinv decide`, `actinv clearance`, `actinv optimize`, `actinv surrogate fit/eval` — certified
  decision surfaces: probabilistic clearance against the IAEA limits table, banded-constraint
  optimization with prescreen and certified-surrogate tiers, and one-command decision records.
- `actinv export-r2s`, `actinv export-r2s-joint`, `actinv export-source {openmc|mcnp|serpent}`,
  `actinv export-mcnp` — banded R2S photon-source interchange, joint-covariance export, and foreign
  transport adapters.
- `actinv worker` — persistent prepared-input cache over NDJSON (0.37× warm wall, bit-identical),
  and `outputs audit` chain-completeness reporting.
- Uncertainty surface: sampled decay/yield channels, isomer-resolved introspection,
  `uncertainty.unmodeled_relative`, `uncertainty.unmodeled_table` resolving a calibrated
  `actinv-unmodeled-table-1` artifact, `options.screen` certified screening tier, certified
  `flux_scale`, and measurement-design reports with variance-share VoI ranking.
- Workbench: live certified sweep on a shared-cache worker, live Pareto frontier view, and a
  results-page assay panel sharing the CLI's fusion core bit-identically.
- Python SDK: `actinv.decide`, `actinv.optimize`, and screen options.

**Changed**

- Resolved-resonance Bondarenko factors are SIGMA1-broadened per temperature column: each column is
  quadratured on its own Doppler-broadened grid and normalized by its own dilute mean. Shielded
  factors relax toward 1 as temperature rises — previous columns reused the lowest-temperature
  curve and were over-shielded.
- `uncertainty` + `self_shielding` specs are accepted: the covariance collapse folds the shield
  plan's per-row scales. Composition σ₀ estimates now include resolved-range elastic means.
- Default build corpus sits at the evaluated-data boundary; every build prints `product_coverage`.

## v1.2.1 — 2026-09-23

**Fixed**

- Self-shielding factors were interpolated in ln σ₀ with the weight mirrored: `sigma0_b` is descending, and
  the weight toward the smaller-σ₀ neighbour was applied toward the larger one. A query exactly on an interior
  grid point returned the neighbouring row (σ₀ = 1e3 b returned the 1e4 b factors) and off-midpoint queries
  were reflected within their interval. Every shielded run whose effective σ₀ lay strictly inside the table
  grid was affected — all `dilution: "composition"` runs and any fixed σ₀ other than the grid ends — including
  the shielded rows folded into MF=33 uncertainty. Runs at σ₀ = 0.1 b or ≥ 1e10 b (the clamped grid ends, which
  every P19 control uses) were unaffected. Regression test added at exact and off-midpoint interior points.
- A misspelt natural-element composition key (`"Fee"`, `"Coo"`) or an element without natural abundance data
  (`"Tc"`, `"Pm"`) passed validation and silently contributed zero atoms; with `atom_fraction` the remaining
  members were renormalised over the survivors. The only trace was `ledger.composition_elements_unknown`. Such keys
  are now validation errors; give abundance-free elements as explicit nuclides.
- Study refinement compared array responses by position and through the `atoms_per_g` field only.
  `photon_source_per_group` groups carry no such field, so every photon criterion compared as 0 and was reported
  `satisfied` regardless of the discrepancy; inventories are ordered by the kept-state set, which differs between
  the declared (default `prune: rate`) and reference (`prune: none`) variants, so positions named different
  nuclides. Inventories now join by nuclide name and photon groups compare `photons_s_g` by group.
- Study robustness summarised the two array responses as a fabricated `0 ± 0` (an empty sum), and comparison
  rules reduced them by summing every numeric leaf (Z + A + LISO + atoms; eV + photons + W). Both consumers now
  require one of the three scalar responses; the schema says the same.
- Study names may no longer contain `__`, the case-id separator: `a__b__c__d` could name two different cases,
  resolve to the wrong triple and overwrite one spec file with the other.
- `robustness.samples` is capped at 4096 per case (`robustness_too_large`), per-sample outputs are reduced to
  their declared responses instead of being held whole in memory, a channel with fewer than two successful
  isolated draws reports a `null` variance (and remainder) instead of `0`, and a study step carrying a per-step
  `spectrum` (absent from the study schema) is refused instead of silently forwarded.
- Library building: a resolved-range NAPS other than 0 or 1 silently used the NAPS=0 computed channel radius.
  NAPS=2 (defined only with an energy-dependent radius) now follows the unresolved shielding path's rule and any
  other value fails closed; an MT carrying MF=6, MF=8 or MF=9 products without an MF=3/MF=10 reaction is now an
  error instead of being skipped with no ledger line. A scan of the local TENDL-2025, TENDL-2017, FENDL-3.2c and
  EAF-2010 corpora found neither case, so no shipped library changes.
- `build-damage`/`build-shielding` checkpoint keys now include the validated projectile and the builder code
  identity (the shielding key also covers the PURR port), so a persistent `--cache` can no longer serve factors
  from older code or skip the projectile check; the embedded-source fingerprint is hashed once per process.
- `build-covariance` refuses an MF=33 LB=0–4 block whose dense form would exceed the 1 GB per-array cap before
  allocating it; a few hundred kB of declared (E, F) pairs could previously demand tens of GB.
- Flux import refuses structured meshes above 100 million cells with overflow-checked arithmetic: an OpenMC
  `dimension` dataset sized the geometry allocation unchecked, and the meshtal cell product could wrap.
- Mesh resume streams the existing output instead of reading it whole into memory, re-reads prefix records
  with buffered I/O instead of one syscall per byte, refuses `memory_limit_bytes` where peak RSS cannot be
  measured (it was silently inert off Linux), and says when a tripped guard discards work because `resume` is off.
- `actinv data fetch` bounds every network phase (30 s resolve/connect, 120 s to first response, 2 h per body);
  ureq's defaults are unbounded, so a stalled mirror could hang the command indefinitely.
- The Python binding releases the GIL for `run`, `reverse`, `cram_step` and `broaden`, so other Python threads
  keep running during a solve; `broaden` validates its inputs and raises `ValueError` instead of panicking
  (`PanicException`) on short, mismatched, non-finite or non-positive arrays.
- `actinv doctor` reports an empty `ACTINV_CACHE_DIR` as invalid (every cache user rejects it) instead of printing
  a blank; `export-openmc-mesh` rejects STEP 0 up front like the other exporters; the README and data guide quote
  the current default-bundle sizes (about 79 MiB download, 170 MiB installed, not 139/229 MiB from v1.0.0).
- Every hash-pinned input (decay and fallback sublibraries, library and covariance indexes, photon response,
  radiological, damage and self-shielding tables, fission-yield files) is now read once and parsed from exactly
  the bytes that were hashed; they were hashed and then reopened, so a file replaced mid-run could be parsed under
  the recorded digest. The decay files are no longer read twice.
- Trace-mode bulk heat and photon activity are summed in chain order (HashMap order made their bits vary between
  runs when two or more bulk nuclides decay); a positive `spectrum.total` with an all-zero shape, a duration longer
  than 64 characters (quadratic parse) and `self_shielding` on a charged-projectile spec are validation errors;
  duplicate (ZA, LISO) decay records are an error instead of last-wins; a repeated TAB1 abscissa in a continuous
  photon spectrum no longer aborts the step's photon source; `represented_gamma_power_fraction` no longer counts
  under/overflow power twice; the certificate no longer claims self-shielding cannot combine with uncertainty.
- `actinv reverse`: an NNLS step at a boundary variable can no longer become infinite (0/0 was dropped by `min`),
  and the singular-system test is relative to the matrix scale instead of an absolute epsilon.
- Data layer: fission-yield files parse numbers with the canonical ENDF parser (one correctly rounded conversion,
  blank integers read as zero) instead of a private mantissa×10^exp copy; a prepared-cache lock left by a killed
  process is reclaimed (its recorded pid is gone, or it is over an hour old where pids cannot be checked) instead
  of blocking that artifact until deleted by hand; library `.npz` publication syncs the directory after the rename;
  `--grid-density` is capped at 64; group collapse starts each group at its first overlapping segment
  (bit-identical, O(log N + k) instead of O(N) per group); the panicking/zero-filling legacy ENDF readers are
  deprecated; the P20 corpus probe finds the MF=1/MT=451 records by tag.
- Decay chains now make every decay branch set account for the whole decay rate. A radioactive state whose
  positive branching ratios summed to less than 1 lost the unassigned fraction of its decays with no ledger
  line (JEFF-3.3 Ir-169 lists only its 45% alpha branch); one summing to more than 1 created atoms. Beyond a
  1e-5 rounding allowance a shortfall is now routed to leakage and an excess scaled away, both listed in the new
  `ledger.decay_branching_sums_off_unity` (present only when needed). A branch resolving to its own parent
  (an isomeric transition from the ground state to an absent isomer, via the ground-state fallback) is booked
  to leakage as a missing daughter instead of lengthening the half-life. The default ENDF/B-VIII.0 data sums
  within 9e-7 and has no self-loops, so runs on it are byte-identical; JEFF-3.3 (31 states) and UKDD-2020 used
  as the primary decay library are affected. A radioactive record with no decay modes at all (NDK = 0; none in
  the evaluated libraries, but present in the P11 test fixture) now decays into leakage instead of vanishing.
- A run whose result holds a NaN or infinite number now fails, naming the field (`steps[3].heat_W_per_g.total
  is NaN`), instead of succeeding: serde_json writes non-finite numbers as `null`, indistinguishable from an
  absent value, and the CLI, Python binding, desktop and study/mesh paths all serialised results unchecked. No
  stored run output (132 in `results/`) and no shipped example trips the check.
- Desktop and web workbench: numeric fields refuse "nan"/"inf" (egui accepted them and clamped to 1.8e308, or
  serde_json stored `null`); opening a result reads, parses and validates it off the UI thread, so large results
  no longer freeze the window (opening works during a calculation too); the inventory table no longer allocates per
  row and per comparison every frame; the raw-JSON panels re-render only when the document changes; the web
  workbench says when several files are dropped instead of silently keeping the first.

**Security**

- `rustls` 0.23.43 → 0.23.45 in both lockfiles (RUSTSEC-2026-0285: TLS 1.3 handshake messages accepted across
  encryption-level boundaries; used by `actinv data fetch`). Published v1.2.0 wheels and `cargo install --locked`
  builds carry 0.23.43; 1.2.1 ships 0.23.45. `cargo audit` is clean apart from two unmaintained crates pulled in
  by the desktop's syntax highlighter.
- `actinv-core`, `actinv-data`, `actinv-cli` and the `actinv` binary declare `#![forbid(unsafe_code)]`, so the
  no-`unsafe` policy is compiler-enforced rather than checked against frozen P12 source hashes.

**Release engineering**

- The PyPI and crates.io publishing workflows now wait for, and require, a successful `controls` run on the
  release commit (new reusable `require-green-ci.yml`); v1.2.0 had published while that run was red.
- `ci.yml`, `fns-iron.yml` and `fusion-isotope.yml` declare a read-only token and stop persisting checkout
  credentials; the AI-attribution gate also matches the lowercase `Co-authored-by` trailer; CI's numpy, scipy and
  maturin are pinned; the desktop provenance record reads `solver_version` from the workspace instead of a stale
  `1.0.1` literal; `scripts/build_library.sh` exits with the build's status; `deliverables/` is ignored.
- Third-party actions are pinned by commit like the publishing workflows already were:
  `dtolnay/rust-toolchain` (stable branch, which still installs the current stable toolchain),
  `Swatinem/rust-cache` v2.9.2 and `taiki-e/install-action` v2.87.18 (which also fixes the `trunk` version).
- One `zip` implementation instead of two: `actinv-data` moves from zip 2.4.2 to the CLI's 8.6.0 (with the
  `deflate-flate2` backend, so compression still goes through the workspace's miniz_oxide flate2). Library and
  covariance `.npz` files are byte-identical: the shipped TENDL-2025 library re-written under zip 8 reproduces its
  pinned SHA-256, and a unit test now pins the writer's bytes so a later zip or flate2 change cannot move them
  silently.
- `scripts/git-hooks/pre-commit` (opt-in; see CONTRIBUTING.md) refreshes and stages `MANIFEST.sha256` from the
  index on every commit; a stale manifest caused 24 of the 40 red `controls` runs before this release.

## v1.2.0 — 2026-09-21

**Added**

- Per-step spectra on the activation schedule: each step may declare its own spectrum (same structure
  and group count as the base spectrum); the step's flux multiplier scales that spectrum's total.
  Distinct override spectra collapse once each on the groupwise rows and deduplicate against the base
  spectrum; physical fluence accumulates each step's own spectrum total and the schedule ledger reports
  the override count as `step_spectra`. Per-step spectra force the groupwise library path and are
  rejected at validation on a group-count mismatch.
- MF=33 uncertainty propagation across per-step spectra: covariance blocks collapse jointly over
  (spectrum, row) parameters, reaction and fission-yield tangent directions assemble per spectrum, and
  decay-constant directions remain shared. Identical overrides deduplicate to the bitwise-identical
  single-spectrum path; sensitivity parameters report their spectrum index.
- `activity.total` as a first-class uncertainty response, propagated sᵀΣs through the full covariance;
  the per-nuclide RSS combination is removed.
- `actinv export-openmc-mesh`: decay-photon source handoff for downstream transport — one
  IndependentSource per mesh cell, box-sampled inside recorded bounds, discrete spectrum from the
  cell's group structure, absolute per-cell strengths, with TOTAL_PHOTONS ledgered.
- `actinv build-library --decay-fallback`: a second decay sublibrary for nuclides absent from the
  primary file, plus a sole-candidate loose-ELIS tier resolving cross-library level-scheme drift
  (recovers Sb-120m, Cu-68m, Cs-135m, Dy-147m, Hf-178n, Au-189m to real decay homes); both table
  SHA-256 values are recorded in the artifact index.
- Emitted-state products resolve to decay-library isomer levels through the MF=1 state table, with
  rank-compressed LFS mapping for products lacking an explicit state catalog; the LIS label fallback
  recovers 1,347 isomer production channels on TENDL-2017.
- Finite self-shielding factors fold through the MF=33 covariance collapse, so shielded runs carry
  consistent propagated uncertainties.

**Changed**

- CRAM solves apply a selective iterative-refinement gate with a convergence floor; rows at subnormal
  scale are exempt from residual/convergence gates rather than forcing refinement that cannot
  converge.
- Robustness sampling draws every perturbation channel as a mean-preserving lognormal factor (never
  nonpositive, never uncorrelated); the relative covariance is eigendecomposed and eigen-clipped to
  the nearest positive-semidefinite matrix, replacing the ridge-ladder Cholesky path.
- Governed ENDF-6 legality relaxation in the library builder accepts LRX=0 competitive-width and
  sentinel-excitation rows from real evaluations; 31 of 36 FENDL-3.2c parents now build.

**Fixed**

- A spectrum with no positive total flux (an unreached mesh cell, a layer no tallied neutron reached)
  failed in the default collapsed mode with "collapsed activation cache does not match the run
  spectrum", a message naming the cache rather than the cause, after writing an unusable collapsed
  artifact. The run now uses the groupwise data for such a spectrum, which is exact (pure decay), and
  the collapsed-cache validator names a zero run spectrum, a zero cached spectrum and a group-count
  mismatch separately. Found through an external per-layer activation harness; regression tests added.

## v1.1.2 — 2026-09-16

Release-tooling patch. No functional changes to the solver, schemas, data catalog, or public interfaces;
the embedded catalog remains v1.1.0.

**Fixed**

- `scripts/smoke_python_wheel.py` expected embedded data catalog v1.0.0 and rejected the correct v1.1.0
  catalog, which blocked the v1.1.1 PyPI publish on the frozen tag. The constant now matches the shipped
  catalog, restoring the PyPI channel.
- Post-release controls updated for published-tag reality: the P18/P18b release boundary accepts the
  published v1.1.* tags while still rejecting tags ahead of the workspace version, and the P22 post-bump
  digest check scopes to the 1.1.0 release window.
- The P10 neutron-output identity pin was re-seated to the post-refinement deterministic value, and the
  committed CI result records were refreshed for the 1.1.x line.

## v1.1.1 — 2026-09-15

**Data**

- Embedded data catalog v1.1.0: adds the `tendl-2025-patched` neutron activation library and its matching
  rebuilt MF=33 covariance sidecar — an Avila Labs remediation derivative of TENDL-2025 that zeroes the 44
  upstream-confirmed leaked leading ordinates across the 28 confirmed-signature files. Not an official TENDL
  release; scope and remaining defect classes are disclosed in `docs/DATA_LIMITATIONS.md`.
- `tendl-2025-patched-neutron` is the new default data bundle; `tendl-2025-patched-neutron-covariance` adds the
  sidecar. The legacy `tendl-2025-neutron` bundles are superseded but preserved for byte-compatible reproduction;
  all v1.0.0 artifact IDs resolve to exactly the same bytes.
- `actinv new` now emits `catalog:tendl-2025-patched-neutron-709g` references; data installs under
  `actinv-data/v1.1.0/`.

**Fixed**

- CRAM linear solves now use iterative refinement (`Lu::solve_refined`) with compensated residual
  evaluation: row pivoting can mix a tiny state with a large background, so a small normwise residual
  alone is insufficient. Refinement is bounded at five iterations (the LAPACK GERFS cap) with stagnation
  stop, and any non-finite solution, residual or correction is a hard error rather than silent data.
- The certificate's `numerical_floor` note now states plainly that `alpha0 * max(N)` is the legacy CRAM
  asymptotic scale, not a bound on total numerical or solve error; below-scale populations remain reported,
  never removed.

## v1.1.0 — 2026-09-14

**Added**

- Finite-dilution self-shielding: `self_shielding` on `actinv-spec-1`/`actinv-mesh-spec-1` applies
  unresolved-range Bondarenko shielding from hash-pinned `actinv-shield-table-1` tables built by
  `actinv build-shielding`. Infinite dilution remains the explicit default; resolved-region pointwise
  shielding, escape corrections and probability-table transport remain out of scope.
- Schedule-driven feed and removal on `actinv-spec-1` steps (constant feed rates, first-order removal
  constants), a `removed` sink state, and named-ledger reporting rather than silent omission.
- `actinv reverse` / `actinv.reverse`: linear-regime flux estimation — recovers the flux normalization
  or segment multipliers from measured activities by weighted least squares, with residuals,
  chi-square and explicit method limits.
- Damage observables: a `damage` spec section folds hash-pinned `actinv-damage-table-1` tables (built
  by `actinv build-damage` from TENDL MF=3/MT=444) into damage-energy and NRT-dpa outputs.
- Practical uncertainty channels: propagated response bands now carry a per-channel breakdown across
  cross-section (MF=33), decay-constant (MF=8/MT=457) and independent fission-yield (MF=8/MT=454)
  uncertainty plus a named uncovered remainder; malformed covariance blocks are excluded with named
  reasons rather than silently clipped or symmetrized.
- Mesh scaling surface: signature-keyed workload grouping (reuse across cells sharing an identical
  rebinned flux), `cell_result_fields` selection, the post-hoc `memory_limit_bytes` guard, and
  output-as-checkpoint resume — a resumed run is byte-identical to an uninterrupted run modulo footer
  timing.

**Validation**

- Opened the evidence-directed P18 state-identity phase under a pre-evidence hash. It freezes physical ENDF product
  mapping, state-partial conservation, fail-loud missing-isomer handling and a family-level held-out public
  isomeric-ratio score before any production behavior changes.
- Recorded P18's sole procedural amendment after an incorrect fixed-column redaction exposed five early source
  families. Those families are permanently diagnostic; the remaining held-out partition, product behavior and all
  acceptance thresholds are unchanged.
- Sealed 962 public isomeric-ratio reaction families at family granularity before calculation, leaving 180 families
  and 1,945 rows genuinely held out. The committed metadata contains no dependent measurement, and an independent
  checker rederives the split and rejects identity, partition, quarantine and value-leak plants.
- Completed P18 G1 physical product-state identity: TENDL builds now retain ENDF target and product excitation
  metadata, map raw levels only through evaluated `LISO`, serialize the complete decision provenance in a v2 index,
  and account unsupported states explicitly. Real Ag-110 and two-isomer Ag-116 cases plus generated fixtures pass an
  independent mutation-tested checker; held-out measurements remain sealed.
- Completed the bounded P18 G2 audit of all 11,400 frozen TENDL evaluations and 1,810,499 MF=8/9/10 declarations.
  Catalog order, inventory, duplicate and total-availability checks pass, but the unchanged state-partial rule finds
  2,647,615 comparison violations and 143 MF8-versus-Q identity conflicts. G2 therefore fails, no held-out value is
  unsealed, and the unreleased P18 candidate cannot authorize v1.1.0.
- Closed P18 with the checker-derived `P18-FAIL` verdict after its exact source/evidence checkpoint passed all 42
  substantive CI steps. G3--G7 were not authorized, v1.0.1 remains the public release, and the unfinished evaluated
  precision/domain work moves to a separately frozen P18b successor rather than weakening the observed gate.
- Opened P18b after the green P18 closure to separate strict ENDF source conformance, the pinned IAEA FIZCON 0.1%
  compatibility convention and exact groupwise runtime conservation. Its pre-evidence protocol permits only a
  ratio-preserving bounded reconciliation and fails closed beyond that independent ceiling; held-out values remain
  sealed and v1.0.1 is unchanged.
- Sealed P18b G0 provenance for all 11,400 source files and a deterministic 245-file official-checker sample before
  reading checker output or new corpus classifications. The independent checker rederives the sample, binds both
  green opening workflows and rejects seven authority, inventory and quarantine mutations.
- Completed P18b G1 without reading corpus classifications or measurements. An exact 80/120-digit Decimal oracle,
  the checked Rust parser/interpolator and six unmodified pinned IAEA CHECKR/FIZCON runs agree across all ENDF real
  forms, interpolation laws, repeated-energy sides, printed-field classes, exact 0.1%/zero-total boundaries,
  threshold rules and excitation cancellation. Seven independent mutations fail; production behavior is unchanged.
- Closed the post-release P17 open-validation phase with its frozen `P17-FAIL` verdict intact. Same-operator,
  identical-data, processing, provenance, independent-arithmetic and quality controls pass; all 94 held-out rows and
  every unsupported case remain visible. The failure records three falsified benchmark assumptions and changes no
  production behavior, public interface, default, package or nuclear-data artifact.
- Completed P18b G2--G4. The complete four-corpus classification reproduced P18's defect counts under the separated
  conformance model; runtime conservation enforcement with fail-closed quarantine replaced the retired stress gate;
  and the diagnostic scoring leg, compatibility/performance leg and independent checker all passed, authorizing the
  one-time held-out unseal.
- Closed P18b with a `P18b-FAIL` verdict at G5. On the 180 held-out families the candidate's overall metrics pass
  with 6,912 provable rank-artifact identity corrections, but the frozen per-stratum gate fails: proton regresses on
  median and within-30% coverage, alpha regresses on p90, and deuteron has zero candidate-scored rows because
  genuine TENDL-2025 state-partial defects fail closed at construction. The coverage-limited first execution is
  preserved in the record; G6 release artifacts are not authorized and v1.0.1 remains the public release.
- Closed P25b with a `P25b-FAIL` verdict after upstream confirmed the TENDL-2025 defect root cause (an unflushed
  TALYS `channelsout.f90` array leaking thermal (n,p) cross sections into (n,2n) ground-state records; fix lands in
  the next TENDL release). Three hash-pinned alternates — TENDL-2023, FENDL-3.2c and EAF-2010 — were qualified
  against the frozen machinery: all met their frozen coverage floors under the v1.0.1 builder but miss them under
  the release-candidate builder's stricter state validation, and none survives comparable-case nonregression.
  TENDL-2023 carries the same emitted-sum>total defect class; EAF-2010 cannot express isomeric identity under the
  current builder. All scoring was retrospective. Added `docs/DATA_LIMITATIONS.md` as the release-facing disclosure
  for the shipped data artifacts.

**Fixed**

- Scoped P16's historical borrow-workaround assertion to its frozen, already-passed source-evidence commit. Later
  phases may add legitimate owned values without being misclassified as changes to P16's typed-unit implementation;
  current typed boundaries and the repository-wide `unsafe` prohibition remain live checks.
- Removed heuristic per-reaction excited-level rank compression from new TENDL library builds. In particular, the
  sparse Ag-110 raw level 2 now maps by its 117.59 keV physical identity to decay isomer `m1`.
- The crates.io trusted-publisher environment now matches the registry's configured `crates.io` OIDC identity. A
  protected manual recovery path can resume publication from an existing version-matching release tag without moving
  or reusing that tag.

## v1.0.1 — 2026-08-28

**Added**

- Automatic, deterministic prepared activation-data caches bound to the exact source library, index, schema and flux
  bits, with atomic publication, fail-closed integrity checks and safe deletion/recreation.
- Indexed sparse groupwise reads for prepared and mesh workflows, plus an exact spectrum-collapsed path for ordinary
  runs. The Python interface shares the same Rust cache and solver path.
- Independent exhaustive representation, cache-mutation, interface and frozen opening-binary performance controls.

**Changed**

- On the public FNS iron example and recorded x86-64 host, the warm path's median wall time fell from 3.075 s to
  1.185 s and peak RSS from 1.077 GB to 129 MB, while the normalized result and certificate provenance remained exact.
  These measurements describe that workload, host and warm-cache state rather than a general competitor claim.
- Release validation now derives the current software version from package metadata and keeps the independently
  versioned `data-v1.0.0` catalog distinct during wheel smoke tests.

**Fixed**

- Patch-version provenance no longer changes the frozen P15 scientific-result hash. Raw result certificates still
  retain the exact solver version, and the normalized control accepts only the documented solver-semver field.
- Standalone crate validation now resolves temporary package lockfiles offline, proves their external dependency
  records are a subset of the workspace lock, and keeps compiler temporary files inside the selected gate work root.

## v1.0.0 — 2026-08-28

**Added**

- Strict ENDF-6 MF=33 LB=0--6/8/9 parsing and deterministic, checkpointed `actinv-covariance-1` sidecars linked to
  their activation library, group structure and source manifest.
- Selectable CRAM-16/48 plus exact differentiation of the selected incomplete-partial-fraction recurrence for local
  heat/activity sensitivities through irradiation, pulses and cooling.
- Per-response MF=33 standard uncertainties, normal intervals, separate alternate-CRAM bounds, conservative expanded
  intervals, complete parameter metadata and explicit covered/uncovered/absent-cross accounting through CLI, PyO3,
  prepared and mesh entry points.
- Independent Python/dense/NJOY/OpenMC controls and a complete 2,850-source covariance scan with fresh/cached byte
  identity, bounded memory and zero parsing omissions.
- Hash-pinned clearance, waste, ingestion and inhalation response tables with explicit scenario metadata, coefficient
  coverage and identical CLI/Python/prepared/mesh results.
- Independent primary-source regeneration of all 289 embedded natural-abundance and atomic-mass rows.
- A deterministic one-million-case, eleven-family production-reader reliability gate with a repeated CI partition
  and a strict 1 GiB process ceiling.
- FNG/ITER cell-620 activation-history reproduction at 170 endpoints from a fully hash-pinned published archive.
- Stable-ABI Python wheels for Python 3.9+, standalone release binaries, a public artifact workflow and user-facing
  installation, release and qualification documentation.
- The PyPI wheel installs both `import actinv` and the full `actinv` terminal command through one compiled Rust-backed
  package, with native wheel smoke tests on Linux, macOS and Windows.
- A strict embedded `actinv-data-catalog-1` manifest and `actinv data list/fetch/verify/manifest` commands.
- Versioned, atomic, SHA-256-verified setup for the exact P10 TENDL-2025 activation libraries, the matching P11
  neutron covariance sidecar, and official ENDF/B-VIII.0/JEFF-3.3 decay archives.
- Data attribution, offline/manual setup guidance, release staging, and independent distribution controls without
  committing nuclear-data payloads to Git.

**Fixed**

- Covariance checkpoint identity is source-local, and full sidecar aggregation retains one grid map and validates the
  combined output once instead of rebuilding growing prefixes quadratically.
- The local CI end-to-end control can load an explicitly built PyO3 extension when no wheel is installed, while still
  preferring and testing the installed package in release CI.
- ENDF, decay, fission-yield and activation-library readers now prove declared payload sizes before reserving memory;
  path and in-memory entry points share the same production implementations.
- CLI and Python package versions now agree at `1.0.0`; `actinv --version` and `actinv --help` are supported and
  regression-tested.

## v0.5.0 — 2026-08-27

**Added**

- Explicit ground-state/isomer material keys across weight-percent, atom-fraction and literal atoms-per-gram bases,
  with evaluated AWR provenance and ambiguity checks.
- Strict, hash-pinned ENDF-6 MF=8/MT=454/459 fission-yield parsing; independent-yield interpolation/selection; and
  yield-expanded MT=18 matrix feeds with complete mapped/leakage balance.
- Per-boundary elapsed time, multiplier-weighted exposure and physical fluence for arbitrary piecewise-constant pulse
  histories, through ordinary and mesh runs.
- Independent P9 controls against dense exponentials, OpenMC CRAM48, ALARA 2.9.2 and the CoNDERC U-235 Dickens pulse
  and Yarnell 20,000 s decay-heat sets.
- A strict, deterministic Rust ENDF-6 activation-library builder with content-addressed per-target checkpoints and
  neutron, proton, deuteron and alpha runtime contracts.
- R-matrix-limited resolved reconstruction, infinite-dilution `LSSF=0` unresolved averages, arbitrary-temperature
  SIGMA1 broadening, analytic ultra-narrow lines and charged-particle MF=6 residual production.
- Complete hash-pinned TENDL-2025 neutron/proton/deuteron/alpha and EAF-2010 builds: 12,216 targets and 1,849,479 rows,
  all fresh/cached byte-identical with zero target errors, silent fallbacks or convergence flags.
- Independent P10 controls against NJOY2016.79, FENDL ACE, official TENDL residual tables and official processed
  FISPACT TENDL-2017 rows; no licensed FISPACT executable run is claimed.

**Fixed**

- Automatic trace/coupled selection now uses each initial isotope's reaction-loss optical depth over the complete
  multiplier-weighted schedule; non-unit pulse multipliers and cooling gaps can no longer be miscounted.
- Scientific-notation durations such as `1e-8 s` no longer treat the exponent marker as a unit suffix.
- Deep but bounded resonance linearization now admits the corpus-observed pass-19 Co-58 kink while retaining the
  unchanged error tolerance and ten-million-point safety cap.
- Rust and independent controls use NJOY component-effective Breit-Wigner widths consistently when evaluator `GT`
  rounding differs from the component sum.

## v0.2.0 — 2026-08-26

**Added**

- Hashed `actinv-flux-1` NDJSON interchange and strict importers for OpenMC statepoint-format-18 mesh flux, traditional
  MCNP neutron MESHTAL, energy-binned F4:N MCTAL, and standard FISPACT-II `fluxes` files.
- Conservative equal-flux-per-lethargy rebinning with exact-grid identity and explicit underflow/overflow closure.
- `actinv-mesh-spec-1` and a bounded, ordered Rayon mesh runner that prepares immutable nuclear data once and invokes
  the ordinary independently pruned solver for every streamed cell.
- Independent P8 controls for format values and rejection paths, provenance, mesh identity/thread determinism,
  bounded HDF5 reads and measured/extrapolated sizing through one million cells.
- ENDF-6 MF=8/MT=457 discrete and continuous decay-photon parsing, including ENDF interpolation metadata.
- Per-step evaluated line and FISPACT-24/custom multigroup photon sources with explicit `E_EM` energy normalization,
  missing-spectrum bounds and per-gram/total strengths.
- NIST-response specific gamma constants and a clearly labelled FISPACT semi-infinite-slab contact air-dose proxy.
- OpenMC `IndependentSource` and MCNP `SDEF` photon-source exports.
- Reproducible external NIST photon-response builder and independent P7 G1–G6 controls.

**Fixed**

- Canonical flux streams now reject duplicate cell IDs as well as malformed ordering/counts, standard FISPACT input
  rejects blank identifying titles, and mesh-output path aliases cannot replace their canonical input. Import and mesh
  outputs publish atomically only after a validated footer.
- Truncated fixed-width activation-library records now fail instead of silently dropping the incomplete tail.
- Prepared execution removes repeated activation-library/decay-chain parsing from mesh cells without changing any
  pre-v0.2 ordinary result field.
- Certificates now compute and verify hashes for the activation library, its index, primary/fallback decay files and
  photon response; declarations are no longer repeated without verification.
- `atom_fraction` and `atoms_per_g` material bases now follow their documented meanings, including response mass
  fractions; non-finite specification values and mismatched custom/library boundaries fail validation.
- Rate-pruning bounds and relevant activation-library convergence/unsupported-feature guards now propagate to each
  run ledger as promised by the v0.1 documentation.
- Radioactive constant-bulk components now contribute to split alpha/beta/gamma heat and photon activity in trace mode.
- PyO3 updated from 0.22 to 0.29 so the binding builds normally with Python 3.14.

## v0.1.0 — 2026-08-27

First release. ACTINV computes nuclide inventories, activity and decay heat from any neutron flux spectrum.

**Added**
- Own ENDF-6 data pipeline: parsing, resolved-resonance reconstruction (SLBW, MLBW, Reich–Moore), SIGMA1 Doppler
  broadening, 709-group collapse — verified against IAEA's NJOY-processed cross sections to 2.3e-3.
- Activation libraries built by that pipeline from EAF-2010 (816 targets) and TENDL-2023 (2,847 targets).
- Decay data from ENDF/B-VIII.0 with a JEFF-3.3 fallback; the source of each nuclide's data is recorded.
- Rust solver: CRAM-16 with an in-house sparse complex LU; trace and coupled formulations selected from the recorded
  burn-up fraction; reachable-set and rate-significance pruning with bounds on what was removed.
- `actinv-spec-1` problem specification; `actinv run`, a Python module, and the validation harness as three entry
  points to one binary.
- Pathway analysis: ranked production chains per nuclide, exact by linearity.
- A missing-data ledger and an input-hashing certificate on every run, including the method's numerical floor.
- Validation against the 132-experiment FNS decay-heat benchmark, re-derivable by the shipped checkers.

**Known limitations** — see `docs/RELEASE_NOTES_v0.1.md`; each is reported by the code rather than hidden.

**Not included** — neutron transport, criticality, fission yields, decay-photon transport, covariance uncertainty.

**Fixed**

- Scoped the P18 and P18b release-boundary checks to their actual frozen guarantee — no tagged or
  published 1.1.0 release may exist — rather than the workspace version string. The workspace may carry
  the 1.1.0 release-candidate version only while the green P22 release-candidate record stands and no
  `v1.1*` tag does; P18-FAIL and P18b-FAIL remain unchanged.
