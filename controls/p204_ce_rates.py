#!/usr/bin/env python3
"""P204 harness: ACTINV's 709-group collapsed reaction rates against OpenMC 0.15.3 continuous-energy tallies on four
HELD-OUT models, on TENDL-2025 data, run on a GitHub Actions runner (or in the bounded cgroup P173/P178 use). It is
P178's harness (controls/p178_ce_rates.py) with the models, the data and the execution environment replaced; every
algorithm (tallies, convergence iteration, collapse, rows, G1 check, assembly) is P173's, and the mixture arm's fold is
P178's, imported and run unchanged, so P204's rates and P178's are the same quantity computed the same way.

Models (concentric shells; void inside the first listed shell, solid out to the body radius, vacuum outside; the
tallied regions are the listed shells, the material between and beyond them is untallied). Same isotropic 14.1 MeV point
source at the centre as P173/P178. Held out from P173 {S, W, C, K} and P178 {E, I, H, B}:
  V  V-4Cr-4Ti (wt% Cr 4, Ti 4, V balance), 6.1 g/cm3       regions 3-5, 12-15, 25-30 cm, body 35 cm
  L  Pb-16Li eutectic (atom% Li 15.7, Pb 84.3; natural Li), 9.4 g/cm3   regions 3-5, 12-15, 25-30 cm, body 35 cm
  Z  Zircaloy-4 (wt% Sn 1.45, Fe 0.21, Cr 0.10, O 0.12, Zr balance), 6.56 g/cm3   regions 3-5, 10-13, 20-25 cm, body 30 cm
  T  pure tantalum, 16.65 g/cm3                              regions 1-2, 4-6, 8-10 cm, body 12 cm

Data. TENDL-2025, not ENDF/B-VIII.1.
  OpenMC side: an HDF5 library built by mode `xs` with `openmc.data.IncidentNeutron.from_njoy(tape, temperatures=[294.0])`
  from the official TENDL-2025 neutron archive (ARCHIVE_URL, SHA-256 pinned below) for every natural nuclide of the four
  materials' elements that the archive has a tape for (`n-<El><AAA>.tendl`, ground states). OpenMC's own natural-element
  expansion then drops, as it does for any library, a natural isotope with no file and renormalises; the ACTINV arms
  take the model's atom densities from OpenMC's expansion, so both sides see the same material. `xs` writes
  `xs_manifest.json` (archive, tape and HDF5 SHA-256s, the NJOY and OpenMC versions) beside `cross_sections.xml`.
  ACTINV side: the catalog's default activation library `tendl-2025-neutron-709g` (library, index and the decay files
  are pinned by SHA-256 below).

Three arms per row (rates per target atom per source particle, barn cm, as P173/P178):
  R_openmc   OpenMC 0.15.3 continuous-energy tally.
  R_actinv   infinite dilution, the CURRENT default of `actinv run`: sum_g sigma_g L_g (P173's collapse);
             r = ln(R_actinv/R_openmc).
  R_mixture  the rate ACTINV applies with `self_shielding.mixture.pointwise_files`: sum_g sigma_g s_g L_g with the
             per-group factors s_g of the `actinv run` ledger's `applied_factors` (P178's fold, unchanged);
             r_mix = ln(R_mixture/R_openmc). The run's material is the OpenMC model's own atom densities
             (`atom_fraction` basis) at 293.6 K, its spectrum the region's OpenMC flux, and `pointwise_files` the
             catalog's `actinv-pointwise-1` NPZ tables (one per nuclide, `<nuclide>.npz`, isomers `m1`) that
             .github/workflows/pointwise.yml writes to a DRAFT release, fetched by the workflow into P204_TABLES. A
             material nuclide with no table is recorded and enters the solver's mixture total through its analytic
             potential-scattering estimate only.

Execution. P173/P178 refuse to start without an enforced systemd cgroup. P204 accepts either that cgroup or the
GitHub Actions runner (GITHUB_ACTIONS == "true" and RUNNER_OS == "Linux"); `install()` rebinds `cgroup_ok`,
`cgroup_record` and `scoped` in the p173 module, so P173's own checks and records carry the runner's identity (run id,
sha, job, cpus) where a cgroup would have been. OpenMC runs with 4 threads on a runner (a standard runner has 4 cores)
and 2 in the cgroup; OpenMC's fixed-source results do not depend on the thread count. The schedule is P173's:
100,000 particles per batch, 4, 8, ..., 256 batches, stopping when every rate is above zero with relative standard
error <= 0.5%.

Modes (each its own process, none runs unless asked):
  xs [--archive F] [--out DIR] [--jobs N] [--only NAMES]
                                    build the HDF5 library from the TENDL archive (runs with the OpenMC interpreter)
  check-pins                        refuse (exit 1) while a pin is a placeholder or a pinned file does not match
  table-names --model M             the pointwise table file names the model's material needs, one per line
  [--rehearsal] openmc --model {V,L,Z,T}          openmc_<model>.json
  [--rehearsal] actinv --model {V,L,Z,T}          actinv_<model>.json
  [--rehearsal] actinv-mixture --model {V,L,Z,T}  actinv_mixture_<model>.json (one `actinv run` per region)
  [--rehearsal] g1-check                          g1_check.json
  [--rehearsal] assemble                          record (rows carry r and r_mix)
  openmc-run, omc-xs (internal)     started by `openmc` with the OpenMC interpreter
Outputs go to results/p204 and results/p204_ce_rates.json. --rehearsal (or P204_REHEARSAL=1) writes everything under
target/p204-rehearsal with 1000 particles per batch and at most 8 batches, accepts placeholder pins, and produces
plumbing output only; nothing it writes is scored or kept.

Environment: P204_DATA (the installed catalog bundle directory: activation/, decay/), P204_XS_XML (the HDF5 library's
cross_sections.xml), P204_TABLES (the pointwise tables), P204_ARCHIVE (the TENDL archive for `xs`), ACTINV_BIN.

The actinv binary (`ACTINV_BIN_SHA256_P204`, checked against the file at `ACTINV_BIN`) is the workflow run's own build,
pinned by the SHA-256 its build job reports (P204_BIN_SHA256); off a runner it holds the placeholder
"TO-BE-FILLED-AT-REGISTRATION", and every non-rehearsal mode refuses to run while
a placeholder remains or a pinned file does not match.
"""
import argparse
import concurrent.futures
import hashlib
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tarfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import p178_ce_rates as p178  # noqa: E402  (P173's machinery and P178's mixture fold; installs P178's tables, replaced below)

p173 = p178.p173
P173_HARNESS = p178.P173_HARNESS
P178_HARNESS = Path(p178.__file__).resolve()

# What the P173 module did before any install: P204 wraps these.
_ORIGINAL_CGROUP_OK = p173.cgroup_ok
_ORIGINAL_CGROUP_RECORD = p173.cgroup_record
_ORIGINAL_SCOPED = p173.scoped
_ORIGINAL_LAYOUT = p178._original_layout
_P173_OPENMC_PY = p173.OPENMC_PY
_P173_OPENMC_EXEC = p173.OPENMC_EXEC

# --rehearsal sets this in the environment so the OpenMC child processes see it too.
REHEARSAL_ENV = "P204_REHEARSAL"


def rehearsal():
    return os.environ.get(REHEARSAL_ENV) == "1"


OUT_DIR = ROOT / "target" / "p204-rehearsal" if rehearsal() else ROOT / "results" / "p204"
RECORD = OUT_DIR / "record.json" if rehearsal() else ROOT / "results" / "p204_ce_rates.json"
WORK_TAG = "p204-rehearsal" if rehearsal() else "p204"
SCHEMA = "actinv-p204-ce-rates-1"

# ------------------------------------------------------------------------------------------------------ execution
RUNNER_KIND = "github-actions-runner"
THREADS_RUNNER = 4  # a standard GitHub-hosted Linux runner has 4 cores
THREADS_CGROUP = 2  # the P173/P178 scope's two CPUs


def on_runner():
    return os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_OS") == "Linux"


def meminfo_kib():
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1])
    except (OSError, ValueError, IndexError):
        pass
    return None


def runner_record():
    """What stands in for P173's cgroup record on a runner: who ran it, and on how much machine."""
    env = os.environ.get
    return {"kind": RUNNER_KIND, "github_actions": env("GITHUB_ACTIONS"), "runner_os": env("RUNNER_OS"),
            "runner_arch": env("RUNNER_ARCH"), "runner_environment": env("RUNNER_ENVIRONMENT"),
            "runner_name": env("RUNNER_NAME"), "run_id": env("GITHUB_RUN_ID"), "run_attempt": env("GITHUB_RUN_ATTEMPT"),
            "job": env("GITHUB_JOB"), "sha": env("GITHUB_SHA"), "repository": env("GITHUB_REPOSITORY"),
            "cpus": os.cpu_count(), "mem_total_kib": meminfo_kib()}


def runner_ok(record):
    """A runner record names the Actions run it came from (GITHUB_ACTIONS, RUNNER_OS, run id and sha)."""
    return (isinstance(record, dict) and record.get("kind") == RUNNER_KIND and record.get("github_actions") == "true"
            and record.get("runner_os") == "Linux" and bool(record.get("run_id")) and bool(record.get("sha")))


def execution_ok(cg, memory_gib=p173.MEMORY_GIB):
    """P173's enforced-cgroup test, or a runner record."""
    return runner_ok(cg) or _ORIGINAL_CGROUP_OK(cg, memory_gib)


def execution_record():
    return runner_record() if on_runner() else _ORIGINAL_CGROUP_RECORD()


def scoped(cmd):
    """On a runner the command runs as it is (the job is the limit); elsewhere inside P173's own scope."""
    return [str(c) for c in cmd] if on_runner() else _ORIGINAL_SCOPED(cmd)


def threads():
    return THREADS_RUNNER if on_runner() else THREADS_CGROUP


def openmc_python():
    if os.environ.get("P204_OPENMC_PY"):
        return Path(os.environ["P204_OPENMC_PY"])
    return Path(sys.executable) if on_runner() else _P173_OPENMC_PY


def openmc_exec():
    if os.environ.get("P204_OPENMC_EXEC"):
        return Path(os.environ["P204_OPENMC_EXEC"])
    if on_runner():
        return Path(shutil.which("openmc") or Path(sys.executable).parent / "openmc")
    return _P173_OPENMC_EXEC


# ------------------------------------------------------------------------------------------------------ run schedule
# P173's settings unchanged (100,000 particles per batch, 4..256 batches, relative SE target 0.5%); only the seed base
# and the thread count (above) differ. Deep regions with threshold rows may stay above the target at 256 batches, as
# in P173; the record's `converged` flag reports that.
PARTICLES_PER_BATCH = 1000 if rehearsal() else 100_000
BATCH_MAX = 8 if rehearsal() else 256
SEED_BASE = 204000  # P173 used 173000, P178 178000

# ------------------------------------------------------------------------------------------------------ materials
STANDARD_ATOMIC_WEIGHT = {"Li": 6.94, "Pb": 207.2}  # IUPAC conventional values, natural abundances


def wo_from_atom_percent(atom_percent, weights=STANDARD_ATOMIC_WEIGHT):
    """Mass fractions from atom percent and atomic weights, rounded to 7 places."""
    mass = {el: a * weights[el] for el, a in atom_percent.items()}
    total = math.fsum(mass.values())
    return {el: round(m / total, 7) for el, m in mass.items()}


# Mass fractions by element, nominal specification values; OpenMC expands each element to its natural isotopes (with
# `cross_sections` given it drops isotopes absent from the library and renormalises). `final_wo` normalises the sum.
MATERIALS = {
    "v4cr4ti": {"label": "V-4Cr-4Ti", "density_g_cm3": 6.1, "wo": {"V": 0.92, "Cr": 0.04, "Ti": 0.04}},
    # eutectic Pb-16Li: 15.7 at% Li, 84.3 at% Pb, natural lithium
    "pb16li": {"label": "Pb-16Li", "density_g_cm3": 9.4, "wo": wo_from_atom_percent({"Li": 15.7, "Pb": 84.3})},
    "zircaloy4": {"label": "Zircaloy-4", "density_g_cm3": 6.56,
                  "wo": {"Zr": 0.9812, "Sn": 0.0145, "Fe": 0.0021, "Cr": 0.0010, "O": 0.0012}},
    "tantalum": {"label": "Tantalum (natural)", "density_g_cm3": 16.65, "wo": {"Ta": 1.0}},
}

# ------------------------------------------------------------------------------------------------------ models
SHELLS = {"V": [(3, 5), (12, 15), (25, 30)], "L": [(3, 5), (12, 15), (25, 30)],
          "Z": [(3, 5), (10, 13), (20, 25)], "T": [(1, 2), (4, 6), (8, 10)]}
# Outer radius of the solid body: the tallied regions end inside it, a final untallied shell fills the rest.
BODY_RADIUS = {"V": 35, "L": 35, "Z": 30, "T": 12}
BASE_MODELS = ("V", "L", "Z", "T")
MODEL_ORDER = BASE_MODELS
MODEL_MATERIAL = {"V": "v4cr4ti", "L": "pb16li", "Z": "zircaloy4", "T": "tantalum"}

# (target, MT, product), fixed before any run: capture rows for every nuclide with significant resonance capture and an
# activation product in the material, plus threshold rows as controls (P173/P178's convention).
REACTIONS = {
    "V": [("V51", 102, "V52"),      # capture, 92 wt% V
          ("V51", 103, "Ti51"),     # threshold (n,p) control
          ("V51", 107, "Sc48"),     # threshold (n,alpha) control
          ("V51", 16, "V50"),       # threshold (n,2n) control
          ("Cr50", 102, "Cr51"),    # capture, Cr-50 resonances, 4 wt% Cr
          ("Cr52", 16, "Cr51"),     # threshold (n,2n) control
          ("Ti50", 102, "Ti51"),    # capture, 4 wt% Ti
          ("Ti46", 103, "Sc46"),    # threshold (n,p) control
          ("Ti47", 103, "Sc47"),    # threshold (n,p) control
          ("Ti48", 103, "Sc48")],   # threshold (n,p) control
    "L": [("Pb208", 102, "Pb209"),  # capture, the dominant lead isotope
          ("Pb204", 102, "Pb205"),  # capture, Pb-205 production
          ("Pb206", 16, "Pb205"),   # threshold (n,2n) control
          ("Pb208", 103, "Tl208"),  # threshold (n,p) control
          ("Pb207", 103, "Tl207"),  # threshold (n,p) control
          ("Pb208", 107, "Hg205")], # threshold (n,alpha) control
    "Z": [("Zr94", 102, "Zr95"),    # capture, Zr-95 production
          ("Zr96", 102, "Zr97"),    # capture, Zr-96 resonances
          ("Zr92", 102, "Zr93"),    # capture, Zr-93 production
          ("Zr90", 16, "Zr89"),     # threshold (n,2n) control
          ("Zr90", 103, "Y90"),     # threshold (n,p) control
          ("Zr91", 103, "Y91"),     # threshold (n,p) control
          ("Sn124", 102, "Sn125"),  # capture, 1.45 wt% Sn
          ("Fe58", 102, "Fe59"),    # capture, 0.21 wt% Fe
          ("Fe54", 103, "Mn54"),    # threshold control
          ("Cr50", 102, "Cr51"),    # capture, 0.10 wt% Cr
          ("O16", 103, "N16")],     # threshold (n,p) control
    "T": [("Ta181", 102, "Ta182"),  # capture, very large resonance integral
          ("Ta181", 16, "Ta180"),   # threshold (n,2n) control
          ("Ta181", 103, "Hf181"),  # threshold (n,p) control
          ("Ta181", 107, "Lu178")], # threshold (n,alpha) control
}
# Chemical symbols the new targets need, added to P173's table.
ELEMENT_Z = {**p173.ELEMENT_Z, "V": 23, "Ti": 22, "Sc": 21, "Pb": 82, "Li": 3, "Sn": 50, "O": 8, "Y": 39,
             "Hf": 72, "Lu": 71, "Tl": 81, "Hg": 80}

_SHELLS_TO_MODEL = {tuple(map(tuple, s)): m for m, s in SHELLS.items()}


def layout(shells):
    """P173's layout, plus the body: for a P204 model a final untallied shell runs from the last region's outer radius to
    the body radius (V and L share their shells and their body). Any other shell list is laid out as P173 does."""
    base = _ORIGINAL_LAYOUT(shells)
    model = _SHELLS_TO_MODEL.get(tuple(map(tuple, shells)))
    if model is None:
        return base
    last = base[-1][1]
    body = BODY_RADIUS[model]
    return base + [(last, body, False)] if body > last else base


# ------------------------------------------------------------------------------------------------------ data, pins
PLACEHOLDER = "TO-BE-FILLED-AT-REGISTRATION"
DATA = Path(os.environ.get("P204_DATA", ROOT / "target" / "p204-data"))
TABLES_DIR = Path(os.environ.get("P204_TABLES", ROOT / "target" / "p204-tables"))
XS_XML = Path(os.environ.get("P204_XS_XML", ROOT / "target" / "p204-xs" / "cross_sections.xml"))
XS_MANIFEST = XS_XML.parent / "xs_manifest.json"
ARCHIVE = Path(os.environ.get("P204_ARCHIVE", ROOT / "TENDL-n.tgz"))
ARCHIVE_URL = "https://tendl.imperial.ac.uk/tendl_2025/tar_files/TENDL-n.tgz"
ARCHIVE_SHA256 = "e547527688506cbe09813364dcefa2aed11f474139bfa129d7cd4ca24fae21fa"
LIBRARY_URL = "https://github.com/AvilaLabs/ACTINV/releases/download/data-v1.0.0/tendl-2025-neutron-709g.npz"
TENDL_NPZ = DATA / "activation" / "tendl-2025-neutron-709g.npz"
TENDL_INDEX = DATA / "activation" / "tendl-2025-neutron-709g_index.json"
DECAY_PRIMARY = DATA / "decay" / "endf-b-viii-0_decay.dat"
DECAY_FALLBACK = DATA / "decay" / "jeff-3-3_decay.dat"
OMC_TEMPERATURE_K = 294.0
PINNED = {
    "tendl_library": (TENDL_NPZ, "ec4c72bf598dc8ad3d533d9cfafdcf493e2d1f949a3e4db6251495659b68cc44"),
    "tendl_index": (TENDL_INDEX, "8bd19b4001c246758e739cd0067a0087e1ce5c2157438dae97bd52e1d3beb3fb"),
    "decay_primary": (DECAY_PRIMARY, "6f04cf009086c179021f243a58dadc2d5bb078de5ba39c4fe46ccad77d228ddb"),
    "decay_fallback": (DECAY_FALLBACK, "850b8b7f85f8d88b6ad826c4cd341aaaffabd525c8ecf3c588a0ad437bf5d123"),
    "fispact_709_groups": p178.PINNED["fispact_709_groups"],
}
# The release `actinv` binary every P204 mode runs. It is built once per workflow run by the build job, from the
# run's commit, and handed to every job with its SHA-256 (P204_BIN_SHA256): a runner build need not reproduce bytes
# from one run to the next, so the pin is the run's own build, and the checker requires every mode of the record to
# come from one run, one commit and that one binary. Off a runner there is no such build: scored modes refuse to run.
# Kept apart from PINNED, whose entries are files at fixed paths; `install()` rebinds p173's binary pin.
_RUN_BIN_SHA256 = os.environ.get("P204_BIN_SHA256", "")
ACTINV_BIN_SHA256_P204 = (_RUN_BIN_SHA256 if on_runner() and re.fullmatch(r"[0-9a-f]{64}", _RUN_BIN_SHA256)
                          else PLACEHOLDER)
# Every PINNED file is verified by the modes that run (the others are only recorded by assemble).
VERIFIED_PINS = tuple(PINNED)


def unregistered_pins():
    """Names of the pinned inputs (and "actinv_bin", the binary pin) still holding the registration placeholder."""
    names = [name for name, (_, sha) in PINNED.items() if sha == PLACEHOLDER]
    if ACTINV_BIN_SHA256_P204 == PLACEHOLDER:
        names.append("actinv_bin")
    return sorted(names)


def require_registered():
    """Scored modes only run with every pin filled in, and then only on files that match their pins. A rehearsal
    skips both checks."""
    if rehearsal():
        return
    missing = unregistered_pins()
    if missing:
        sys.exit(f"p204_ce_rates: refusing to run a scored mode: pinned SHA-256 not yet registered for {missing}")
    for name in VERIFIED_PINS:
        path, sha = PINNED[name]
        try:
            actual = p173.sha256_file(path)
        except OSError as error:
            sys.exit(f"p204_ce_rates: cannot read {name} ({path}): {error}")
        if actual != sha:
            sys.exit(f"p204_ce_rates: {name} ({path}) does not match its pinned SHA-256")
    try:
        binary = p173.sha256_file(p173.ACTINV_BIN)
    except OSError as error:
        sys.exit(f"p204_ce_rates: cannot read the actinv binary {p173.ACTINV_BIN}: {error}")
    if binary != ACTINV_BIN_SHA256_P204:
        sys.exit(f"p204_ce_rates: the actinv binary ({p173.ACTINV_BIN}) does not match its pinned SHA-256")


def install():
    """Rebind the model tables, paths, seed, schedule, library, pinned inputs and execution checks in the p173 module
    (idempotent). Everything P178's install set is set again here."""
    for name, value in {
            "ENDF8_NPZ": TENDL_NPZ, "ENDF8_INDEX": TENDL_INDEX, "PINNED": PINNED,
            "ACTINV_BIN_SHA256": ACTINV_BIN_SHA256_P204, "XS_XML": XS_XML,
            "OPENMC_PY": openmc_python(), "OPENMC_EXEC": openmc_exec(), "THREADS": threads(),
            "OUT_DIR": OUT_DIR, "RECORD": RECORD, "WORK_TAG": WORK_TAG, "SCHEMA": SCHEMA,
            "PARTICLES_PER_BATCH": PARTICLES_PER_BATCH, "BATCH_MAX": BATCH_MAX, "SEED_BASE": SEED_BASE,
            "MATERIALS": MATERIALS, "SHELLS": SHELLS, "BASE_MODELS": BASE_MODELS, "MODEL_ORDER": MODEL_ORDER,
            "MODEL_MATERIAL": MODEL_MATERIAL, "REACTIONS": REACTIONS, "ELEMENT_Z": ELEMENT_Z,
            "layout": layout, "cgroup_ok": execution_ok, "cgroup_record": execution_record, "scoped": scoped,
            "__file__": str(Path(__file__).resolve())}.items():
        setattr(p173, name, value)


install()


def constants_digest():
    """SHA-256 of every constant that defines the P204 models, materials, reactions, data pins and schedule, and of the
    P173 and P178 harness files whose algorithms P204 runs (hashed by G0). Independent of --rehearsal and of where it
    runs (the thread count is not part of it)."""
    blob = {"materials": MATERIALS, "wo_normalised": {m: p173.final_wo(m) for m in MATERIALS},
            "shells": SHELLS, "body_radius": BODY_RADIUS, "reactions": REACTIONS, "element_z": ELEMENT_Z,
            "model_order": MODEL_ORDER, "model_material": MODEL_MATERIAL, "seed_base": SEED_BASE,
            "schema": "actinv-p204-ce-rates-1", "particles_per_batch": 100_000, "batch_start": p173.BATCH_START,
            "batch_max": 256, "rel_se_target": p173.REL_SE_TARGET, "source_energy_eV": p173.SOURCE_ENERGY_EV,
            "mt_score": p173.MT_SCORE, "g1_tolerance": p173.G1_TOLERANCE,
            "pins": {k: v[1] for k, v in PINNED.items()}, "archive_sha256": ARCHIVE_SHA256,
            "archive_url": ARCHIVE_URL, "omc_temperature_K": OMC_TEMPERATURE_K,
            "p173_harness_sha256": p173.sha256_file(P173_HARNESS),
            "p178_harness_sha256": p173.sha256_file(P178_HARNESS)}
    return hashlib.sha256(json.dumps(blob, sort_keys=True).encode()).hexdigest()


# ------------------------------------------------------------------------------------------------------ HDF5 library
def tape_name(nuclide):
    """OpenMC's ground-state name 'Fe56' -> the TENDL tape 'n-Fe056.tendl'."""
    m = re.match(r"^([A-Z][a-z]?)(\d+)$", nuclide)
    if m is None:
        raise ValueError(f"not a ground-state nuclide name: {nuclide!r}")
    return f"n-{m.group(1)}{int(m.group(2)):03d}.tendl"


def elements_of(models=MODEL_ORDER):
    return sorted({el for m in models for el in MATERIALS[MODEL_MATERIAL[m]]["wo"]})


def natural_nuclides(elements, abundance):
    """The naturally occurring nuclides of `elements`, from OpenMC's table `abundance` ({'Fe56': 0.9175, ...})."""
    out = []
    for name in abundance:
        m = re.match(r"^([A-Z][a-z]?)(\d+)$", name)
        if m and m.group(1) in elements and abundance[name] > 0:
            out.append((m.group(1), int(m.group(2)), name))
    return [name for _, _, name in sorted(out)]


def njoy_version():
    """First line NJOY prints that names its version (None when it cannot be run)."""
    try:
        run = subprocess.run(["njoy"], input="stop\n", capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.SubprocessError):
        return None
    for line in (run.stdout + run.stderr).splitlines():
        if "njoy" in line.lower() and re.search(r"\d{4}\.\d+", line):
            return line.strip()
    return None


def extract_tapes(archive, wanted, dest):
    """Stream `archive` (a .tgz) once and write the members whose file name is in `wanted` into `dest`."""
    dest.mkdir(parents=True, exist_ok=True)
    found = {}
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            base = Path(member.name).name
            if member.isfile() and base in wanted and base not in found:
                stream = tar.extractfile(member)
                (dest / base).write_bytes(stream.read())
                found[base] = dest / base
    return found


def build_one(job):
    """Worker: one tape to one HDF5 file at 294 K. Returns a record; never raises."""
    name, tape, out_dir = job
    started = time.monotonic()
    try:
        import openmc.data
        data = openmc.data.IncidentNeutron.from_njoy(str(tape), temperatures=[OMC_TEMPERATURE_K])
        if data.name != name:
            return {"nuclide": name, "status": "error", "error": f"the tape's nuclide is {data.name!r}, not {name!r}"}
        path = Path(out_dir) / "neutron" / f"{name}.h5"
        path.parent.mkdir(parents=True, exist_ok=True)
        data.export_to_hdf5(str(path), "w")
        return {"nuclide": name, "status": "ok", "h5_sha256": p173.sha256_file(path),
                "temperatures": list(data.temperatures), "seconds": round(time.monotonic() - started, 1)}
    except Exception as error:  # noqa: BLE001  (the record carries the reason; the caller fails the mode)
        return {"nuclide": name, "status": "error", "error": f"{type(error).__name__}: {error}"[:400]}


def run_xs(archive, out_dir, jobs, only=None):
    """Mode `xs`: the HDF5 library of every natural nuclide of the four materials' elements (or of `only`)."""
    import openmc
    import openmc.data
    archive, out_dir = Path(archive), Path(out_dir)
    if not archive.is_file():
        sys.exit(f"p204_ce_rates: no TENDL archive at {archive}")
    archive_sha = p173.sha256_file(archive)
    if archive_sha != ARCHIVE_SHA256:
        sys.exit(f"p204_ce_rates: {archive} is not the pinned TENDL-n.tgz ({archive_sha})")
    names = natural_nuclides(elements_of(), openmc.data.NATURAL_ABUNDANCE)
    if only:
        unknown = sorted(set(only) - set(names))
        if unknown:
            sys.exit(f"p204_ce_rates: --only names no natural nuclide of the models: {unknown}")
        names = [n for n in names if n in only]
    wanted = {tape_name(n): n for n in names}
    tapes_dir = out_dir / "tapes"
    found = extract_tapes(archive, set(wanted), tapes_dir)
    missing = sorted(wanted[t] for t in wanted if t not in found)
    work = [(wanted[t], path, str(out_dir)) for t, path in sorted(found.items())]
    records = []
    with concurrent.futures.ProcessPoolExecutor(max_workers=max(1, jobs)) as pool:
        for record in pool.map(build_one, work):
            records.append(record)
            print(f"xs: {record['nuclide']} {record['status']}", file=sys.stderr, flush=True)
    failed = [r for r in records if r["status"] != "ok"]
    if failed:
        sys.exit("p204_ce_rates: NJOY/OpenMC failed for " + ", ".join(f"{r['nuclide']} ({r['error']})" for r in failed))
    library = openmc.data.DataLibrary()
    for record in records:
        library.register_file(out_dir / "neutron" / f"{record['nuclide']}.h5")
    library.export_to_xml(out_dir / "cross_sections.xml")
    manifest = {
        "schema": "actinv-p204-xs-1", "archive_url": ARCHIVE_URL, "archive_sha256": archive_sha,
        "temperature_K": OMC_TEMPERATURE_K, "elements": elements_of(), "tapes_missing": missing,
        "nuclides": {r["nuclide"]: {"tape": tape_name(r["nuclide"]),
                                    "tape_sha256": p173.sha256_file(tapes_dir / tape_name(r["nuclide"])),
                                    "h5_sha256": r["h5_sha256"], "seconds": r["seconds"]} for r in records},
        "cross_sections_xml_sha256": p173.sha256_file(out_dir / "cross_sections.xml"),
        "njoy_version": njoy_version(), "openmc_version": openmc.__version__,
        "python": sys.version.split()[0], "environment": execution_record()}
    p173.write_atomic(out_dir / "xs_manifest.json", manifest)
    shutil.rmtree(tapes_dir)  # the tapes stay where they came from; only the derived HDF5 files move on


def table_names(model, manifest):
    """Pointwise table file names for the natural nuclides of the model's elements that the HDF5 library holds."""
    elements = set(MATERIALS[MODEL_MATERIAL[model]]["wo"])
    out = []
    for name in sorted(manifest["nuclides"]):
        m = re.match(r"^([A-Z][a-z]?)(\d+)$", name)
        if m and m.group(1) in elements:
            out.append(f"{p178.actinv_nuclide(name)}.npz")
    return out


# ------------------------------------------------------------------------------------------------------ mixture arm
MIXTURE_TEMPERATURE_K = p178.MIXTURE_TEMPERATURE_K
RUN_TIMEOUT_S = p178.RUN_TIMEOUT_S
CHANNELS = p178.CHANNELS


def mixture_constants_digest():
    """SHA-256 of the constants that define the mixture arm (recorded beside the rates)."""
    blob = {"temperature_K": MIXTURE_TEMPERATURE_K, "channels": list(CHANNELS), "source": "pointwise_files",
            "channel_of_mt": {str(mt): p178.channel_of_mt(mt) for mt in (2, 16, 18, 19, 102, 103, 107)},
            "schedule": [{"dt": "1 s", "flux": 1.0}], "basis": "atom_fraction",
            "schema": "actinv-p204-ce-rates-1-mixture", "table_format": "actinv-pointwise-1"}
    return hashlib.sha256(json.dumps(blob, sort_keys=True).encode()).hexdigest()


def mixture_block(shielding):
    keys = ("profile", "temperature_K", "covered", "background_estimated", "evaluations_unused", "zero_k_clips",
            "pointwise_temperatures_K")
    return {k: shielding["mixture"].get(k) for k in keys}


def select_tables(composition, tables_dir=None):
    """For the run's material (ACTINV-named nuclides): ([{nuclide, name, path, sha256}] for those with a table in
    `tables_dir`, {nuclide: reason} for the others)."""
    tables_dir = Path(TABLES_DIR if tables_dir is None else tables_dir)
    tables, without = [], {}
    for nuclide in sorted(composition):
        path = tables_dir / f"{nuclide}.npz"
        if path.is_file():
            tables.append({"nuclide": nuclide, "name": path.name, "path": str(path), "sha256": p173.sha256_file(path)})
        else:
            without[nuclide] = "no pointwise table in the catalog's set"
    return tables, without


def hdf5_hashes(atom_densities, manifest):
    """SHA-256 of the HDF5 file of every material nuclide on disk, checked against the xs manifest's."""
    out = {}
    for name in sorted(atom_densities):
        path = XS_XML.parent / "neutron" / f"{name}.h5"
        sha = p173.sha256_file(path)
        entry = manifest["nuclides"].get(name)
        if entry is None or entry["h5_sha256"] != sha:
            sys.exit(f"p204_ce_rates: {path} does not match the xs manifest")
        out[name] = sha
    return out


def run_actinv_mixture_model(model, out):
    """Mode `actinv-mixture`: one `actinv run` per tallied region of `model`, `self_shielding.mixture.pointwise_files`
    over the catalog's tables, its ledger's applied factors folded into R_mixture for every listed reaction."""
    import numpy as np
    cg = p173.require_bounded()
    om = json.loads((OUT_DIR / f"openmc_{model}.json").read_text())
    final = om["final"]
    if final is None:
        sys.exit(f"p204_ce_rates: no OpenMC result for model {model}")
    manifest = json.loads(XS_MANIFEST.read_text())
    if manifest["archive_sha256"] != ARCHIVE_SHA256:
        sys.exit("p204_ce_rates: the xs manifest is not for the pinned TENDL archive")
    lib = np.load(p173.ENDF8_NPZ)
    rows, sig, bounds = lib["rows"].tolist(), lib["sig"], [float(v) for v in lib["bounds"]]
    if bounds != p173.groups_ascending():
        sys.exit("p204_ce_rates: the library's group boundaries are not the fispact-709 boundaries")
    targets = json.loads(p173.ENDF8_INDEX.read_text())["targets"]
    selection = p173.library_selection(rows)
    atom_densities = final["atom_densities_atom_b_cm"]
    composition = p178.composition_from_openmc(atom_densities)
    tables, without = select_tables(composition)
    if not tables:
        sys.exit(f"p204_ce_rates: no pointwise table for any nuclide of model {model}")
    hdf5 = hdf5_hashes({n: d for n, d in atom_densities.items() if float(d) > 0}, manifest)
    library = {"path": str(p173.ENDF8_NPZ), "sha256": p173.sha256_file(p173.ENDF8_NPZ)}
    decay = {"primary": str(DECAY_PRIMARY), "fallback": str(DECAY_FALLBACK)}
    work = ROOT / "target" / f"{WORK_TAG}-mixture-{model}"
    work.mkdir(parents=True, exist_ok=True)
    version = subprocess.run([str(p173.ACTINV_BIN), "--version"], capture_output=True, text=True,
                             timeout=60).stdout.strip()
    reaction_targets = sorted({t for t, _, _ in p173.model_spec(model)["reactions"]})
    regions = {}
    for region, flux in final["flux"].items():
        tag = region.replace(":", "_")
        spec_path, out_path = work / f"{tag}_spec.json", work / f"{tag}_result.json"
        spec = p178.build_mixture_spec(model, region, flux["mean"], atom_densities, [], bounds, library, decay)
        spec["title"] = f"P204 pointwise mixture self-shielding, model {model} region {region}"
        spec["self_shielding"] = {"mixture": {"pointwise_files": [{"path": t["path"], "sha256": t["sha256"]}
                                                                  for t in tables]}}
        p173.write_atomic(spec_path, spec)
        t0 = time.monotonic()
        run = subprocess.run([str(p173.ACTINV_BIN), "run", str(spec_path), str(out_path)], capture_output=True,
                             text=True, timeout=RUN_TIMEOUT_S)
        wall = time.monotonic() - t0
        (work / f"{tag}.stderr").write_text(run.stderr)
        if run.returncode != 0:
            sys.exit(f"p204_ce_rates: `actinv run` failed for {region}: {run.stderr[-600:]}")
        shielding = json.loads(out_path.read_text())["ledger"]["shielding"]
        if tuple(shielding.get("channels", ())) != CHANNELS or "mixture" not in shielding:
            sys.exit(f"p204_ce_rates: the ledger of {region} has no mixture self-shielding block")
        applied = shielding["applied_factors"]
        reactions = {p173.rate_key(t, mt): p178.mixture_reaction(rows, sig, targets, selection, t, mt, flux["mean"],
                                                                 flux["std_dev"], applied.get(t))
                     for t, mt, _ in p173.model_spec(model)["reactions"]}
        regions[region] = {
            "wall_s": wall, "spec_sha256": p173.sha256_file(spec_path), "result_sha256": p173.sha256_file(out_path),
            "mixture": mixture_block(shielding),
            "applied_factors": {t: applied[t] for t in reaction_targets if t in applied},
            "reactions": reactions}
    document = {"schema": SCHEMA + "-mixture", "model": model, "regions": regions,
                "tables": [{k: t[k] for k in ("nuclide", "name", "sha256")} for t in tables],
                "nuclides_without_table": without,
                "table_source": {"release_id": os.environ.get("P204_TABLES_RELEASE"),
                                 "assets": "pointwise-shard-*.tar of a draft release, never public"},
                "composition_atom_densities_atom_b_cm": composition,
                "hdf5_sha256": hdf5, "cross_sections_xml_sha256": p173.sha256_file(XS_XML),
                "temperature_K": MIXTURE_TEMPERATURE_K, "mixture_constants_sha256": mixture_constants_digest(),
                "library_sha256": library["sha256"], "index_sha256": p173.sha256_file(p173.ENDF8_INDEX),
                "actinv_bin": str(p173.ACTINV_BIN), "actinv_bin_sha256": p173.sha256_file(p173.ACTINV_BIN),
                "actinv_version": version, "environment": p173.environment_record(cg)}
    p173.write_atomic(out, document)


def assemble_p204(record_path):
    """P173's assembly (record rows with R_openmc, R_actinv, r), then the mixture arm added to every row (P178's
    fold), a `mixture_arm` block describing it and an `openmc_library` block describing the HDF5 library."""
    mixtures = {m: json.loads((OUT_DIR / f"actinv_mixture_{m}.json").read_text()) for m in MODEL_ORDER}
    manifest = json.loads((OUT_DIR / "xs_manifest.json").read_text())
    p173.assemble(record_path)
    document = json.loads(Path(record_path).read_text())
    p178.add_mixture_to_rows(document["rows"], mixtures)
    document.setdefault("environment", {}).setdefault("cgroups", []).extend(
        {"where": f"actinv_mixture:{m}", "cgroup": d.get("environment", {}).get("cgroup")}
        for m, d in mixtures.items())
    document["execution"] = {"runner": on_runner(), "threads": threads()}
    document["openmc_library"] = {
        "archive_url": manifest["archive_url"], "archive_sha256": manifest["archive_sha256"],
        "temperature_K": manifest["temperature_K"], "njoy_version": manifest["njoy_version"],
        "openmc_version": manifest["openmc_version"], "tapes_missing": manifest["tapes_missing"],
        "cross_sections_xml_sha256": manifest["cross_sections_xml_sha256"], "nuclides": manifest["nuclides"],
        "xs_manifest_sha256": p173.sha256_file(OUT_DIR / "xs_manifest.json")}
    document["mixture_arm"] = {
        "constants_sha256": mixture_constants_digest(), "p204_constants_sha256": constants_digest(),
        "p173_harness_sha256": p173.sha256_file(P173_HARNESS), "p178_harness_sha256": p173.sha256_file(P178_HARNESS),
        "temperature_K": MIXTURE_TEMPERATURE_K,
        "models": {m: {"tables": d["tables"], "nuclides_without_table": d["nuclides_without_table"],
                       "table_source": d["table_source"], "hdf5_sha256": d["hdf5_sha256"],
                       "cross_sections_xml_sha256": d["cross_sections_xml_sha256"],
                       "actinv_bin_sha256": d["actinv_bin_sha256"], "actinv_version": d["actinv_version"],
                       "git_head": d["environment"]["git_head"], "clean_tree": d["environment"]["clean_tree"],
                       "wall_s": {r: rd["wall_s"] for r, rd in d["regions"].items()},
                       "regions": {r: {k: v for k, v in rd.items() if k not in ("reactions", "applied_factors")}
                                   for r, rd in d["regions"].items()}}
                   for m, d in mixtures.items()}}
    p173.write_atomic(record_path, document)


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--rehearsal", action="store_true",
                    help="plumbing dry run: outputs under target/p204-rehearsal, small particle counts, nothing scored")
    sub = ap.add_subparsers(dest="mode", required=True)
    xs = sub.add_parser("xs")
    xs.add_argument("--archive", type=Path, default=ARCHIVE)
    xs.add_argument("--out", type=Path, default=XS_XML.parent)
    xs.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    xs.add_argument("--only", default="", help="comma-separated OpenMC nuclide names (default: every natural nuclide)")
    for name in ("openmc", "actinv", "actinv-mixture", "table-names"):
        sub.add_parser(name).add_argument("--model", choices=list(MODEL_ORDER), required=True)
    for name in ("g1-check", "assemble", "check-pins"):
        sub.add_parser(name)
    for name in ("openmc-run", "omc-xs"):
        sub.add_parser(name).add_argument("job")
    args = ap.parse_args(argv)
    if args.rehearsal and not rehearsal():
        # the module-level paths were fixed at import; re-exec so they and the child processes agree
        os.environ[REHEARSAL_ENV] = "1"
        os.execv(sys.executable, [sys.executable, str(Path(__file__).resolve()), *argv])
    if args.mode in ("openmc", "actinv", "actinv-mixture", "g1-check", "assemble", "check-pins"):
        require_registered()  # the children of `openmc` and the data modes run under their own checks
    if args.mode == "xs":
        run_xs(args.archive, args.out, args.jobs, [n for n in args.only.split(",") if n])
    elif args.mode == "check-pins":
        print("pins ok" if not rehearsal() else "rehearsal: pins not checked")
    elif args.mode == "table-names":
        print("\n".join(table_names(args.model, json.loads(XS_MANIFEST.read_text()))))
    elif args.mode == "openmc":
        p173.run_openmc_model(args.model, OUT_DIR / f"openmc_{args.model}.json")
    elif args.mode == "actinv":
        p173.run_actinv_model(args.model, OUT_DIR / f"actinv_{args.model}.json")
    elif args.mode == "actinv-mixture":
        run_actinv_mixture_model(args.model, OUT_DIR / f"actinv_mixture_{args.model}.json")
    elif args.mode == "g1-check":
        p173.run_g1_check(OUT_DIR / "g1_check.json")
    elif args.mode == "assemble":
        assemble_p204(RECORD)
    elif args.mode == "omc-xs":
        p173.omc_xs(args.job)
    else:
        p173.openmc_run(args.job)


if __name__ == "__main__":
    main()
