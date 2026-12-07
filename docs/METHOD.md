# Method

**Problem.** Nuclide inventory under a particle flux spectrum and during cooling: dN/dt = A N, A = decay matrix + Σ_reactions
rate matrix, rates = σ̄ φ with σ̄ the spectrum-collapsed cross section per (target, reaction, product, isomer).

**Data.** The production Rust path in `actinv-data` strictly reads ENDF-6 and deterministically builds EAF-2010 and
TENDL activation libraries. Neutrons use CCFE-709 and a requested temperature; proton, deuteron and alpha use
CCFE-162 at 0 K. Supported neutron reconstruction includes SLBW, MLBW, Reich–Moore, R-matrix-limited, unresolved
infinite-dilution averages and SIGMA1 broadening. Independent Python/NJOY/OpenMC readers remain controls, not runtime
dependencies. Decay data are ENDF/B-VIII.0 primary with a JEFF-3.3 fallback, with source recorded per nuclide.

**Solver.** CRAM-16 (Pusa 2016 coefficients, incomplete-partial-fraction recurrence) with our own sparse complex LU
(Gilbert–Peierls, partial pivoting, Smith division). Two prunings: reachable-set (exact) and rate-significance (P148:
a proven upper bound on each nuclide's population over the schedule; dropped nuclides, their bounds and the resulting
bounds on total activity and heat are written to the result).

**Rate-pruning bound (P148).** For each edge `j → i` let `a_ji` be its largest rate over the schedule (reaction rates at
the largest flux multiplier, the largest over spectra) and `g_ji` the largest share of `j`'s losses it can take (the
branch fraction for decay; `σφmax/(λ + Σφmax)` for a reaction, which rises with flux; 1 for removal; unbounded out of
a state with no loss). Over the total duration `T`, atoms moving along the edge number at most `a_ji T S_j` and at most
`g_ji Θ_j`, where `S_j` bounds the population and `Θ_j` the throughput (initial atoms plus all inflow; nothing leaves
that did not enter, since populations stay non-negative). Hence `Θ_i ≤ N0_i + Σ_j min(a_ji T S_j, g_ji Θ_j)`, and with
the inflow-rate bound `F_i = Σ_j a_ji S_j` and `dN_i/dt ≤ F_i − λ_i N_i`, `S_i ≤ min(Θ_i, N0_i + F_i/λ_i)`. Parents are
summed, so converging paths are counted in full (v1.0.0 took the largest single parent, which could undercount).
Components without cycles are evaluated once in topological order. A cyclic component needs a starting bound: with
`C = min(aT, g)` inside it, the Neumann iterate `v_{k+1} = 1 + C v_k` gives `C v_k ≤ q v_k`, and the first `q < 1`
yields `Θ ≤ v max(b/v)/(1 − q)`; repeated application of the monotone map then tightens it, and every iterate remains a
bound. A component with no contraction is kept whole, with everything it reaches, and is listed in the ledger. A
state is dropped when `S_i` is below `bmin`. Pruning removes only non-negative inflow from kept states and keeps their
loss terms, so their pruned populations are not larger; the shortfall obeys the same inequalities driven by the cut
inflow and gets its own bound `E_k`. The ledger's activity and heat bounds are `Σ λ S` over dropped states plus
`Σ λ E` over kept ones (heat with each state's evaluated energy per decay). The bound covers the assembled linear
problem; it does not cover data, flux or solver error.

**Trace activation.** When burn-up is negligible (recorded per run), the composition is a constant source through a unit
state and only products are solved — CRAM's absolute round-off is then relative to the product inventory, not the bulk.

## Activation-library construction (P10)

`actinv build-library` accepts one evaluation or a directory ordered by filename bytes. It validates fixed-width
records, numeric fields, section counts/tails, interpolation laws, projectile metadata and duplicate targets before
publishing. Each target checkpoint is addressed by the source hash, normalized options, group-boundary hash and Rust
builder fingerprint; final rows are sorted and the NPZ/index pair is canonical, so worker count and cache reuse do not
change bytes.

Neutron pointwise data start from the raw 0 K evaluation. Resolved SLBW/MLBW/Reich–Moore and limited R-matrix ranges
are reconstructed; `LSSF=0` unresolved ranges add infinite-dilution elastic/capture/fission/competitive averages to
MF=3, while `LSSF=1` retains the already averaged MF=3 values. Requested-temperature SIGMA1 broadening is exact at
0 K and windowed at positive temperature. Finite-dilution self-shielding is supplied by the optional
`self_shielding` spec section: `actinv build-shielding` emits `actinv-shield-table-1` artifacts whose
unresolved-range (MF=2 LRU=2) resonance ladders feed a deterministic stratified-quantile PURR-equivalent
pipeline (no RNG; bytes reproduce) producing Bondarenko factors on a frozen sigma0 x temperature grid. At
runtime each library group applies a full-group Bondarenko fold — the unresolved-range segment carries its
probability-table weight and the uncovered part is suppressed by `sigma0/(sigma0+background)` — rather than a
flat lethargy blend. The method claims unresolved-range shielding only: resolved-region pointwise suppression,
heterogeneous/escape effects, and probability-table transport are explicitly out of scope and named in the
run's method limits.

Positive isolated lines whose natural width is at most `1e-4` of their Doppler width use a separately area-preserving
analytic kernel. Other lines use adaptive linearization, with a ten-million-point cap and explicit convergence
certificate. Cross sections are collapsed as

`sigma_g = integral(sigma(E) dE/E) / ln(E_hi/E_lo)`.

For charged-particle s30 evaluations, ordinary MF=3/9/10 production is combined with aggregate MF=6/MT=5 residual
yields above 30 MeV. The incident projectile participates in residual arithmetic, multiple products/isomers are
retained, and free emitted neutrons are ledgered rather than inserted as inventory nuclides. Any unsupported law fails
that target with file/MF/MT context; production never substitutes a Python path or silent MF=3 fallback.

## Decay photons (P7)

The photon reader consumes ENDF-6 MF=8/MT=457 radiation spectra. The source is the sum of `STYP=0` gamma radiation and
`STYP=9` X rays plus annihilation radiation. For a discrete emission, photons/decay are `FD RI`. For a continuous
distribution they are `FC RP(E) dE`; ENDF interpolation laws 1–5 are integrated analytically for both photon count and
the first energy moment. Electrons (`STYP=8`) and matter-dependent bremsstrahlung are not photon emissions here.

Evaluations do not always close their listed emissions to the record's mean electromagnetic energy. ACTINV therefore
retains the evaluated yields and creates a distinct transport yield:

`source yield = evaluated yield × E_EM / integral(E × evaluated spectrum dE)`.

The raw moment, relative discrepancy and scale are written to the ledger. If `E_EM` is positive but there is no
evaluated photon spectrum, ACTINV invents no spectrum: it emits zero photons and reports the exact omitted-power bound
`activity × E_EM`. Group underflow and overflow are likewise separate rather than folded into edge groups.

The default decay-photon structure is the FISPACT 24-group structure from 0 to 20 MeV. Each group carries an exact
count integral and energy integral; its transport energy is their ratio. Discrete lines remain available alongside the
grouped representation.

## Gamma response quantities

For photon group `g`, with source energy rate `S_g` and centroid `E_g`, the unshielded point-source air-kerma-rate
constant is

`Gamma = 1/(4 pi) sum_g [(mu_en/rho)_air(E_g) S_g]`,

with the requested low-energy cutoff and explicit unit conversions. The contact result implements the FISPACT-II
semi-infinite-slab screening expression

`D_contact = B/2 sum_g [(mu_en/rho)_air(E_g) / (mu/rho)_material(E_g) × S_g]`.

Elemental mass attenuation coefficients are mixed by initial material mass fraction. The reported
`contact_gamma_air_dose_proxy_Gy_h` is an air-dose screening proxy: it is not effective dose, a finite-object solution,
or photon transport. The OpenMC/MCNP point-source export remains a placeholder; P8 mesh output supplies cell-wise
activation and geometry metadata but does not infer a distributed photon-transport source.

Response coefficients use log-log interpolation while retaining duplicate absorption-edge energies. If the response
does not cover a contributing energy or material element, the dose is unavailable and the excluded power/elements are
ledgered.

Photon groups whose centroid lies below the response's lowest tabulated energy (the largest first energy among the air
curve and the material's element curves; 1 keV for the shipped NIST response) are sub-threshold, for example the
sub-keV K X-rays of F-18 or N-16. They add nothing to the contact proxy and are reported as
`dose_response_subthreshold_power_W_g`, not as excluded power. The proxy is still reported while the sub-threshold power
is at most `1e-4` of the response's total photon power for the step (per nuclide, of that nuclide's power). Below 1 keV
the air-to-material ratio is not tabulated and in low-Z materials can move by up to about an order of magnitude, so a
share of `1e-4` leaves the proxy low by at most about `1e-3`. Centroids above the response's highest energy, missing
elements and power outside the group structure still make the proxy unavailable (P121).

## Transport-flux interchange and independent cells (P8)

Canonical neutron values are group integrals `Phi_g` in `n cm^-2 s^-1`. OpenMC tracklength flux tallies are integrated
over cell volume and normalized per source particle, so an imported group is

`Phi_cell,g = (sum_g / n_realizations) source_rate / V_cell`.

MCNP F4/FMesh values are already divided by volume; their import applies `source_rate` without another volume factor.
FISPACT standard `fluxes` values are physical inputs and receive no hidden scaling. Source-native total rows/bins are
checked against compensated group sums to `1e-12` relative and then retained only as provenance diagnostics.

When grids differ, ACTINV assumes the source group has constant flux per unit lethargy, FISPACT-II's default
`CNVTYPE=0` rule. For source interval `[a,b]`, destination overlap `[c,d]` receives

`Phi_overlap = Phi_source log(d/c) / log(b/a)`.

The overlap is clipped to the source and destination intervals. Contributions below and above the activation-library
grid are separately accumulated as underflow and overflow. Compensated sums require
`destination + underflow + overflow = source` to `1e-12` relative; exact boundary arrays bypass arithmetic and copy the
original values bit for bit.

Mesh mode is an embarrassingly parallel collection of ordinary activation problems, not coupled transport or material
inference. The activation library, index, decay chain and optional photon response are prepared once as immutable data.
Each canonical cell is rebinned, pruned and solved through the ordinary core path with one shared material and schedule.
Rayon parallelizes only a bounded chunk; indexed collection restores input order before streaming results. Therefore
thread count changes scheduling, not deterministic result records. Cells whose rebinned activation-group flux vectors
are identical share one solve: a per-run memo keyed by the SHA-256 of the f64 little-endian flux bytes (bounded to 256
distinct workloads and 512 MiB of memoized result bytes, so its footprint is independent of cell count) emits the
memoized result bytes under each cell's own ordinal and rebin ledger, so grouped output
is bit-identical to ungrouped output apart from the footer's `cells_served_from_reuse` count and timing. Per-cell
result fields are selectable (`cell_result_fields`), an optional peak-RSS guard (`memory_limit_bytes`) aborts the run
after a completed chunk if the observed high-water mark exceeds the limit, and `resume` mode treats the NDJSON output
as its own checkpoint: a validated header (binding the canonical flux hash and a spec fingerprint) plus complete
in-order cell records stand, a torn tail is truncated, and only unfinished cells are re-solved, producing output
identical to an uninterrupted run modulo footer timing. Peak memory is bounded by chunk size and requested output,
not by total cell count; the P21 qualification case is an executed 20,000-cell run with the full hardware record in
`results/g3_p21_executed.json`. Self-shielding, spatial interpolation, transport feedback and heterogeneous material
maps remain outside this method.

## Fission yields, coupled burn-up and pulses (P9)

Neutron-induced fission uses ENDF-6 MF=8/MT=454 independent yields. For parent `i`, the existing MT=18 loss removes
one parent atom at rate `r_f,i`; every product `j` receives

`A[j,i] += Y_j(E_eff) r_f,i`.

The raw yield sum must be two fission fragments within `1e-6` and is never normalized. Products outside the decay
chain receive the same yield-weighted feed in the leakage state, so `mapped yield + leakage yield = raw yield`.
An active fission parent without a supplied evaluation sends one fission event per parent to the established
no-yields leakage path. MT=459 cumulative yields are structurally parsed but cannot feed the matrix; spontaneous
fission yields remain out of scope.

At a fixed incident energy, yields are selected exactly, clamped outside the evaluation, or linearly interpolated over
the union of adjacent product tables, treating an absent endpoint product as zero. Spectrum-average mode first computes
each parent's fission-rate-weighted representative energy,

`E_eff = sum_g(Erep_g sigma_f,g Phi_g) / sum_g(sigma_f,g Phi_g)`,

where `Erep_g = (E_hi - E_lo) / ln(E_hi/E_lo)` is the logarithmic-mean energy consistent with constant flux per unit
lethargy. This is an energy-selection model, not direct energy integration of the yield surface; the selected bracket
and any clamping are certified.

The trace/coupled decision is based on physical exposure. For each initial nuclide `i`, ACTINV computes

`tau_i = L_i sum_k(dt_k m_k)`, `f_i = -expm1(-tau_i)`,

where `L_i` is its total base-spectrum neutron loss rate and `m_k` is the schedule multiplier. Automatic mode holds
the initial bulk constant only when `max(f_i) < 1e-6`; otherwise the full initial material and all products evolve in
one coupled matrix. Explicit modes bypass this choice. Positive multipliers scale all neutron reactions, while a zero
segment is decay-only. Decay remains active in every segment, so replacing separated pulses with a same-fluence
average is generally not equivalent. Elapsed time, multiplier-weighted time and physical fluence are accumulated after
every boundary.

## MF=33 covariance and local uncertainty (P11)

`actinv-data` strictly parses ENDF-6 MF=33 NI covariance forms LB=0--6, 8 and 9 into a separate
`actinv-covariance-1` sidecar. NC records, lumped reactions, foreign/cross-sublibrary references, malformed LIST
dimensions and unknown representations fail with MAT/MF/MT context. Component descriptors, deduplicated energy grids
and binary64 values are offset-indexed arrays; the adjacent index binds the activation library and index, group
boundaries, source manifest, per-target identity/inventory, builder fingerprint and sidecar hash. The ordinary path
does not open or allocate this data when `uncertainty` is omitted.

For covariance collapse, each activation-group integral `Phi_g` is represented as constant flux per unit energy
inside its group while that group's activation cross section remains constant. Integration uses the union of
activation and covariance boundaries. Relative components multiply the applicable activation-row cross sections;
absolute LB=0 is used directly, with product-row/base-row ratios where a File-3 covariance feeds a derived product
row. LB=8 and LB=9 retain ENDF-102's short-range subgroup-width laws. The resulting one-group matrix is the double
flux-weighted integral divided by total flux squared. Zero total flux produces zero nominal cross sections and zero
covariance.

Each activation row is a distinct parameter `(target, MT, ZAP, LFS, LMF)`. Rows with a valid target/MT
self-covariance are covered; MF=10 rows require MF=40 and are therefore uncovered in P11. A missing cross component
between covered rows contributes zero as absent evaluated covariance and is counted. No covariance value is projected
to positive semidefinite form, clipped, decorrelated or otherwise repaired. Both orientations are assembled and
symmetry is diagnosed before propagation. A collapsed block whose assembled asymmetry exceeds `1e-9` times its
largest-magnitude entry, or whose symmetric part's minimum eigenvalue falls below `-1e-10` times its maximum, is
defective: the block is excluded, contributes zero, and is named with its reason and measured defect in
`excluded_blocks`.

CRAM order is selectable as 16 or 48. For a parameter direction `dA`, every incomplete-partial-fraction pole reuses
the primal factorization and differentiates the selected recurrence exactly:

`M z = y`, `M = dt A - theta I`, `M dz = dy - dt dA z`.

Tangents cross irradiation, pulse and cooling boundaries with the nominal state; a zero-flux segment has exact
`dA = 0`. Trace sources and coupled depletion use the same row-to-matrix mapping as the nominal solve. Reported
sensitivities are local derivatives at the fixed mode, prune set, schedule and nominal nuclear data, in response units
per barn.

For response sensitivity vector `S` and the covered collapsed matrix `C`, the MF=33 variance is `S C S^T`. A
materially negative result fails. Only a negative residue no larger than
`128 epsilon sum(abs(S_i C_ij S_j))` is reported and set to zero. The two-sided normal interval uses the requested
confidence; the selected-versus-alternate CRAM response difference remains a separate numerical-method bound and
expands a separately named conservative interval. Neither interval is a tolerance limit or safety margin.

Two further uncertainty channels are available on request (P20). `decay_constants` differentiates the network in
each radioactive chain member's decay constant `lambda = ln2/T_half`; the relative standard uncertainty is the
MF=8/MT=457 half-life ratio `dT_half/T_half`, and differentiating an activity or heat response adds the direct term
(`n_X` for `activity:X`, `n_X * E_X` per heat component) because the response itself depends on `lambda`.
`fission_yields` differentiates each populated fission edge in its independent yield, with standard uncertainty `DY`
read from the pinned MF=8/MT=454 file at the requested yield energy; the direction is the parent's fission rate at
that product edge and shares the reaction-channel trace/coupled remap. Both channels are diagonal — neither
evaluation carries correlation data — and each parameter without declared uncertainty is named in
`uncovered_decay_constants` / `uncovered_yield_products`. Channel variances sum as independent terms into
`combined_standard_uncertainty`; `require_complete` extends to every requested channel. MF=32 resonance-parameter
covariance the covariance file does not carry (since data catalog 1.4.0 the default file carries TENDL-2025's capture
part, P200A) and MF=40 production covariance, decay-yield and cross-channel correlation, incident-flux, material-composition,
response-coefficient and model uncertainties remain excluded; every response names that remainder under the
`uncovered_remainder` channel, which is never propagated.

## Radiological response evaluation (P12)

ACTINV evaluates only responses selected from an explicit, hash-pinned `actinv-radiological-table-1` file. For step
activity `a_i` in Bq/g and a clearance or waste limit `L_i` in Bq/kg, the reported dimensionless sum of fractions is

`I = sum_i(1000 a_i / L_i)`.

For an ingestion or inhalation coefficient `h_i` in Sv/Bq, the reported value is

`D = sum_i(a_i h_i)` in `Sv/g_material_intake`.

ACTINV does not turn that value into a scenario dose: it applies no intake amount, occupancy, frequency, chemical or
aerosol selection, retention model, or safety factor. Those choices belong to the table and the user's analysis.
Positive activity without a coefficient is excluded from the numerical sum but is never silent: every result reports
covered and missing activity, coverage fraction, and the exact missing-nuclide list. Complete-coverage mode converts
any such omission into an error. Zero total activity has coverage one.

The table is verified and parsed before solving. Prepared and mesh paths share the same immutable parsed table, so
workers do not reread or duplicate it. The certificate binds the table's declared and computed hashes, title, source,
edition, jurisdiction, response kind, basis, and coefficient count; the ledger mirrors per-step coverage.

**Certificate and ledger.** The core computes SHA-256 for the activation library, its index, both decay files and the
optional photon response, every fission-yield evaluation, an optional covariance sidecar/index, an optional
radiological table, and an optional damage table before solving.
Declared hashes and the library/index link
fail closed. Every run reports composition gaps, explicit-isotope masses, products without evaluated decay data,
fission selection/balance/leakage, burn-up selection, numerical-floor/negative round-off, photon normalization and
missing-spectrum bounds, response coverage, and damage coverage.

Known failure modes in activation data, and the controls that guard against each, are collected in
[DATA_TRAPS.md](DATA_TRAPS.md).

## Continuous feed and first-order removal (P23)

Any schedule step may declare `feed` (constant rates `s_i` in atoms s⁻¹ g⁻¹ for explicit nuclides) and `removal`
(first-order constants `k_j` in s⁻¹ for nuclides or all tracked states of an element). Each step inserts the
constant source term `s_i` on the target row — including zero-flux cooling steps — and the diagonal loss `-k_j`
plus the matching edge into a dedicated `removed` sink state, so removed atoms are accounted rather than dropped.
The same CRAM stepping solves the augmented system; a fed nuclide unreachable by reactions is kept in the basis and
still receives its source. In trace mode the undepleted material reservoir cannot be removed — the formulation
holds it constant — and every exempt nuclide is named in the ledger; feeding such a nuclide creates a real,
removable tracked population on top of the reservoir. An absent or empty section leaves the matrix and the emitted
bytes unchanged.

## Reverse calculation (P23)

`actinv reverse` infers flux normalization from measured activities in the linear (trace) regime. The forward
response `a_i(m·Φ)` is exactly linear in the step multiplier `m`, so a unit-multiplier sensitivity run gives the
per-measurement slopes `c_i = a_i(1)`. Scalar mode solves the weighted least-squares fit `m̂ = Σ w_i c_i a_i /
Σ w_i c_i²` with `w_i = 1/σ_i²`, and reports the standard error, per-measurement residuals, and χ² per degree of
freedom. `--segments` treats each irradiation step's multiplier as a separate unknown: the design matrix columns
are single-segment forward responses, solved by Lawson–Hanson non-negative least squares (active-set, stdlib only),
with the matrix's condition number and per-segment standard errors reported. Underdetermined and rank-deficient
systems, zero-sensitivity columns, coupled mode, feed/removal schedules, and absent nuclides are named refusals;
results carry the problem and measurement SHA-256 values and an explicit `method_limits` statement.

## Damage observables (P23)

Damage tables (`actinv-damage-table-1`) carry per-group damage-energy production cross sections `σ̃_d,g` in
barn·eV for canonical nuclides or elements, built by `actinv build-damage` from ENDF-6 MF=3/MT=444 sections through
the same lethargy collapse as the activation library. Per step, the damage-energy rate is

`E_d,g·rate = Σ_targets σ̃_d,g(target) φ_g · 1e-24 · N_target`  in eV per gram per second,

and each covered element's NRT displacement rate is `0.8 · (rate/atoms) / (2·E_d)` for the declared displacement
energy `E_d`; the material `dpa_rate_per_s` is the covered-atom-weighted mean. Targets are the material's
composition-resolved nuclides — reservoir inventories in trace mode (plus fed tracked populations), evolved states
in coupled mode; transmutation products are not damage targets. Composition nuclides without a table row are named
in the ledger's `uncovered_targets` and shrink `covered_atom_fraction` rather than contribute zero;
`require_complete` turns any such gap into an error. The model is NRT only — no Kinchin–Pease, athermal
recombination, or damage-function models are claimed — and damage-energy data provenance is certificate-recorded
with the table hash.
