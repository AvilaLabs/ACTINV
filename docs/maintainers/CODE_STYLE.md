# Code standard

What good ACTINV code looks like, and how a change shows it changed nothing it did not mean to. The aim is code a
new reader can find their way through, and behaviour a user can trust: the same input gives the same output, a failure
says what to do next, and a number carries its unit.

Rules a lint can check live in the `[workspace.lints]` table of `Cargo.toml`, so CI enforces them. The rest are for
review. Each rule says why it exists.

## 1. A refactor changes no output

`scripts/golden_outputs.py` runs every shipped example through the CLI (run, report, reverse, unfold, mesh,
export, twin, waste, maintenance, impurities and more), drops wall-clock timings, and keeps the outputs.

```sh
bounded() { systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=0 -p TasksMax=128 \
  -p CPUQuota=200% -- env RAYON_NUM_THREADS=2 "$@"; }
git stash -u   # or check out the commit before the change
cargo build --release -p actinv-cli && bounded python3 scripts/golden_outputs.py record
git stash pop
cargo build --release -p actinv-cli && bounded python3 scripts/golden_outputs.py check
```

A refactor is accepted when `check` reports every case identical, byte for byte. When a case differs, `check`
names the first fields that moved and the largest relative change. A change that is meant to move results is not
a refactor: commit it on its own, say in the message what moved and why, and record a new baseline after it.

Why: these are scientific results. "Looks equivalent" lets a reordered sum or a dropped branch through; the
comparison does not.

### No slower, no larger

`scripts/perf_gate.py` runs a few fixed problems (a small run, a full-library run, an uncertainty-band run and a
mesh) with two builds on one machine, alternating between them, and fails when the head takes more than 15% and
more than 1 s longer than the base, or peaks more than 5% and more than 32 MiB higher. The golden-output workflow
runs it on every `quality/` branch against the merge base, next to the byte comparison.

```sh
bounded python3 scripts/perf_gate.py compare --base OLD/actinv --head target/release/actinv
```

Why: the golden comparison passes a change that undoes a speedup or doubles a peak. Speed and memory gains stay
only if something checks them.

## 2. The same input gives the same output

- Never let the iteration order of a `HashMap` or `HashSet` reach a result: a floating-point sum, the order of
  rows written out, a hash input, a "first found" choice, or an error message. Use `BTreeMap`/`BTreeSet`, or
  sort the keys first. `HashMap` is fine for lookups.
- Parallel code collects in order (`par_iter().map(..).collect()`) and reduces sequentially. No
  `par_iter().sum()` over floats: rayon combines the parts in a different order from run to run.
- Wall-clock values go only in fields named for them (`ms`, `wall_time_s`, `cells_per_s`). When you add one,
  add it to `VOLATILE_KEYS` in `scripts/golden_outputs.py`.

Why: `SparseJointCollapse.entries` was a `HashMap` whose iteration order changes every run. `reverse-qualified`
summed floats in that order, so its covariance differed in the last digit between runs. The R2S bands summed the
same map, and it is now a `BTreeMap`. `golden_outputs.py stable` runs
the corpus twice and finds the next one.

## 3. Numbers carry their units

- Use the typed quantities in `actinv-core/src/quantity.rs` (`Seconds`, `ElectronVolts`, `Grams`, …) at
  boundaries between modules. The barn-to-cm² factor lives only there (control P16).
- A bare `f64` that is a physical quantity has its unit in its name, in the style the result schema already uses:
  `half_life_s`, `flux_weighted_time_s`, `activity_Bq_per_g`, `maximum_asymmetry_barn2`.
- Nuclide keys are canonical: `Co58m1`, never `Co58m` (the isomer naming broke P185 and P195). Parse and print them
  with one function, not by string building.

## 4. Errors tell the user what to do

- A message a user can see names what failed, which input (file, field or nuclide) and, where there is one, the
  fix. Today `cannot stat examples/maintenance/photon-response.json: No such file or directory` stops there; it
  should go on to say `build it with scripts/build_photon_response.py`.
- Library code returns errors; it does not print or exit. Only `actinv-cli` decides exit codes, and they are the
  ones `actinv help exit-codes` documents.
- No panic on anything a user supplies. `unwrap()` and `expect()` are for invariants the code itself
  guarantees, and an `expect` message states the invariant (`"rows were sorted above"`), not the hope.
- Direction: typed error enums per crate in place of `Result<_, String>` (983 functions today), so a caller can
  tell failures apart and the wording stays consistent. Convert a module when you work in it.

## 5. Code reads top-down

- A file holds one idea and its name says which. Do not grow the largest files (`run.rs`, `builder.rs`,
  `fispact_import.rs`, `spec.rs`, `study.rs`): new code goes into a module of its own.
- A function does one job. When it needs more than seven arguments, they are a struct waiting to be named; do not
  add `#[allow(clippy::too_many_arguments)]`.
- Several parallel arrays indexed together are a struct; do not add `#[allow(clippy::needless_range_loop)]` to
  keep them apart.
- Every lint exception says why: `#[expect(clippy::lint, reason = "...")]`, not a bare `#[allow]`.
  `expect` also warns when the exception is no longer needed.

## 6. Comments say why

- A physics formula cites its source and equation number in its doc comment (`Pusa, NSE 182:297, 2016, eq. 7`).
  When variables follow the paper's symbols, the comment maps each symbol to its name and unit.
- A guard that exists because of a past bug names the protocol or ledger entry that found it, as
  `check_public_examples.py` does for P129.
- No commented-out code, and no comment that repeats the line below it.

## 7. Public means used

- Mark an item `pub` only when another crate uses it; otherwise use `pub(crate)` or keep it private.
- Every public item has a doc comment: one summary line, the units of its numbers, and the errors it returns.

## 8. Tests pin behaviour

- A bug fix comes with the test that would have caught it, as CONTRIBUTING.md requires.
- A test's name says the behaviour it checks (`overrides_reject_unsafe_values`), not the function it calls.
- Physics that must always hold (conservation of atoms through decay, non-negative inventories, a chain that sums
  to its parent) suits a property test over many generated inputs, not one example.

## Lint ratchet

The `[workspace.lints]` table turns on only lints the code already passes, because CI runs clippy with
`-D warnings`. Every crate opts in with `[lints] workspace = true`. To turn on a lint, clean one crate, enable the
lint in the crate's library root (`#![warn(...)]` in `lib.rs`), and move it to the workspace table once every
crate passes. The library root, not the crate's `[lints]` table, because package lints reach every target,
including the protocol probes under `src/bin/`, whose sources are sealed by hash: never edit those to satisfy a lint.

`actinv-data`'s library also passes: `cast_lossless`, `derive_partial_eq_without_eq`, `elidable_lifetime_names`,
`explicit_iter_loop`, `if_not_else`, `iter_on_single_items`, `manual_let_else`, `match_wildcard_for_single_variants`,
`redundant_clone`, `redundant_closure_for_method_calls`, `semicolon_if_nothing_returned`, `single_match_else`,
`stable_sort_primitive`, `str_to_string`, `uninlined_format_args`, `use_self` and `unused_qualifications`.

`actinv-core`, `actinv-cli` and `actinv-gui` (both its desktop `main.rs` and browser `lib.rs` roots) pass the same
set less four:

- `single_match_else` and `match_wildcard_for_single_variants` flag commented match arms and guarded fallthroughs
  that read better as written.
- `redundant_closure_for_method_calls` and `unused_qualifications` wait on a clippy fix: their machine fixes
  rewrite paths through private modules (`spec::schedule::Step::is_power_driven`), which no longer compile.

The browser root compiles only for `wasm32`, so check it with
`cargo clippy -p actinv-gui --lib --no-default-features --target wasm32-unknown-unknown -- -D warnings` too.

On today (zero hits): `todo`, `dbg_macro`, `lossy_float_literal`, `unused_lifetimes`, `trivial_numeric_casts`.
`unsafe_code` is forbidden in `actinv-data`, `actinv-core` and `actinv-cli` by their crate attributes. It is not in the
workspace table because the wasm-bindgen macros in `actinv-gui` and `actinv-web-engine` expand to unsafe code.

Next, with hits counted on 2026-12-05 (clippy 1.98, `--all-targets`, so test code included):

| lint | hits | note |
|---|---:|---|
| `clippy::allow_attributes_without_reason` | 105 | first: makes every remaining exception explain itself |
| `clippy::redundant_clone` | 38 | mechanical |
| `clippy::needless_pass_by_value` | 49 | API cleanup |
| `clippy::float_cmp` | 71 | each one needs a decision: exact on purpose, or a tolerance |
| `missing_debug_implementations` | 44 | |
| `unreachable_pub` | 422 | almost all `actinv-gui` |
| `clippy::too_many_lines` | 226 | follows from splitting the large files |
| `clippy::cast_possible_truncation` | 205 | each cast checked or made `try_from` |
| `clippy::expect_used` | 504 | non-test code only, with §4's rule for what stays |
| `clippy::unwrap_used` | 3196 | non-test code only; mostly in tests today |
| `missing_docs` | 2408 | public items of `actinv-data` and `actinv-core` first |

Not planned: `clippy::indexing_slicing` (6183, natural in numeric code) and `clippy::suboptimal_flops` (590).
`suboptimal_flops` rewrites `a * b + c` as `mul_add`, which rounds differently, so each change moves outputs:
make it only as a deliberate accuracy change, never as a cleanup.
