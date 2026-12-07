# Choose and install nuclear data

ACTINV software and evaluated nuclear data have separate versions. The embedded catalog identifies fixed release artifacts; installing software does not silently replace your calculation's data.

## Standard neutron setup

```bash
actinv data fetch
actinv data verify
actinv data list
```

The default bundle is `tendl-2025-neutron`, the full 2,850-target neutron library. Catalog 1.4.0 installs it under `actinv-data/v1.4.0/` with its index, ENDF/B-VIII.0 primary decay data, JEFF-3.3 fallback decay data, and the neutron damage table (see below).

Downloads are checked by size and SHA-256 before installation. Correct existing files are reused, and a file already present under an older version directory (`actinv-data/v1.1.0/`) with the same SHA-256 is copied and re-verified instead of downloaded again. An incorrect existing file is left in place unless you explicitly request replacement with `--force`.

## Damage table

Every neutron bundle also installs `tendl-2025-neutron-damage`, a table of damage energy and displacement cross sections on the 709-group structure. Naming it in a problem gives dpa, exact NRT dpa, arc-dpa and He/dpa with no table to build and no displacement energies to list: `actinv new` writes the `damage` section for you, and `actinv import-fispact` uses it for decks that give `ALLDISPEN` or `ATDISPEN`. The table covers every TENDL-2025 neutron target that the catalog's decay data lists as stable or with a half-life of at least one year; shorter-lived products are counted in the run's `covered_atom_fraction` and `uncovered_targets`, not given damage. It is built from the unmodified TENDL-2025 evaluations, with the standard displacement energies of NJOY2016 HEATR. Build your own with [`build-damage`](cli.md#build-data) for other energies or targets.

## Choose a bundle

| Calculation | Activation bundle | Matching covariance bundle |
| --- | --- | --- |
| Full neutron corpus | `tendl-2025-neutron` | `tendl-2025-neutron-covariance` (or `tendl-2025-neutron-irdff-ii-covariance`, `tendl-2025-neutron-tendl-covariance`) |
| Derived patched neutron subset | `tendl-2025-patched-neutron` | `tendl-2025-patched-neutron-covariance` |
| Proton | `tendl-2025-proton` | None in the shipped catalog |
| Deuteron | `tendl-2025-deuteron` | None in the shipped catalog |
| Alpha | `tendl-2025-alpha` | None in the shipped catalog |

For example:

```bash
actinv data fetch tendl-2025-neutron-covariance
actinv data verify tendl-2025-neutron-covariance
```

A covariance sidecar must match the exact activation library and index. Both full and patched neutron corpora have matching sidecars; mixing them is rejected. Add the corresponding `uncertainty` section to your problem to request propagation. Downloading a sidecar alone does not enable uncertainty.

Since catalog 1.4.0, `tendl-2025-neutron-covariance` installs `tendl-2025-irdff-ii-mf32-neutron-709g-covariance` (about
680 MB, against 244 MB for the sidecar of catalog 1.3.0). It is TENDL-2025's covariances, except that the 62 dosimetry
reactions IRDFF-II evaluates (on 42 nuclides, among them Fe-56(n,p), Co-59(n,γ), Ni-58(n,p) and Al-27(n,α)) take
IRDFF-II's covariance, expressed about TENDL-2025's cross section and including the difference between the two
evaluations. TENDL-2025's own covariances for these reactions come from model parameter variation and are often
several times IRDFF-II's (Fe-56(n,p) at 14 MeV: 50 % against 1.1 %). TENDL-2025's MF=33 capture covariance is zero
through the resonance range, where it gives the uncertainty as resonance-parameter covariance (MF=32); the sidecar
now carries those capture covariances, processed with NJOY's ERRORR, for 2,780 of the library's 2,850 evaluations.
IRDFF-II's capture covariance is kept for the 11 nuclides where it replaced TENDL's, and groups whose MF=32 relative
standard deviation exceeds 100 % are left uncovered. This sidecar is what `actinv new`, the desktop and browser apps,
and `actinv import-fispact` use. The sidecars of earlier catalogs stay installable under their own bundles and are
unchanged: `tendl-2025-irdff-ii-neutron-709g-covariance` (catalog 1.3.0, without the MF=32 capture covariances) by
`tendl-2025-neutron-irdff-ii-covariance`, and the TENDL-2025-only `tendl-2025-neutron-709g-covariance` (catalogs 1.0.0
to 1.2.0) by `tendl-2025-neutron-tendl-covariance`; use them to reproduce earlier bands. A problem that names one needs
`actinv data fetch` of that bundle once, which copies the file from an older version folder instead of downloading it.
MF=32 effects on other reactions (elastic, fission) are not included, and capture uncertainty that is still uncovered is
reported as `partial` coverage (`uncovered_rate_fraction`, see the [specification](specification.md)).

The patched subset corrects a bounded upstream defect and excludes many targets. It is not a drop-in accuracy upgrade for every material or spectrum. Read [Known data limitations](data-limits.md) before choosing between the neutron bundles.

## Use another location

```bash
actinv data fetch --output /data/actinv
actinv data verify --output /data/actinv
actinv new problem.json --data-dir /data/actinv
```

`--data-dir` writes absolute paths to the generated problem. To keep symbolic catalog references, set `ACTINV_DATA_DIR` to your installation root when using the default `actinv new` output. It names the root above `v1.4.0`, not the version folder itself.

`actinv data fetch` and `verify` use `--output` for their destination; pass it explicitly when installing or checking a custom location.

## Offline installation

Run `actinv data manifest` to print the embedded catalog. Obtain the listed archives and extracted artifacts through your usual transfer process, retain their names and versioned paths, then run `actinv data verify` on the destination machine. See the [source and extraction record](https://github.com/AvilaLabs/ACTINV/blob/master/docs/DATA.md) for provider details.

## Prepared calculation cache

The CLI creates a verified prepared cache when it first uses a library and spectrum. Later runs reuse those compact files. The public iron example creates about 282 MiB of prepared files; other libraries and spectra differ.

By default, ACTINV uses the platform's cache location. Set `ACTINV_CACHE_DIR` to an absolute path to choose another disk. This cache is disposable; removing it causes data preparation to run again. Keep the original nuclear-data inputs, problem, and result for the calculation record.

A corrupt or incompatible final cache artifact produces an error instead of being silently trusted. [Troubleshooting](troubleshooting.md) explains how to regenerate it. Desktop workers use a private cache per calculation.

## Terms and custom data

The installed `ACTINV-DATA-NOTICE.md` records data attribution and transformations. ACTINV's MIT/Apache-2.0 software licence does not replace a dataset's licence or source terms.

Advanced users can build activation, covariance, shielding, and damage tables from evaluated files. See [Advanced workflows](workflows.md#build-libraries-and-response-tables) and the [specification reference](specification.md).
