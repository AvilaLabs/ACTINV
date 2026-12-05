#!/usr/bin/env python3
"""Prove that a refactor leaves every example's output byte-identical.

Runs a fixed corpus of `actinv` commands over the shipped examples, removes the
fields that legitimately change from run to run (wall-clock timings, the
scratch directory), and keeps the normalized outputs.

    golden_outputs.py record [--name NAME]   save the outputs as a baseline
    golden_outputs.py check  [--name NAME]   compare the outputs to the baseline
    golden_outputs.py stable                 run twice; report anything that varies

Run `record` on the commit before a refactor and `check` after it. A refactor
is accepted only if `check` reports every case identical. A change that
is meant to move results is not a refactor: re-record and say why in the commit.

Baselines live under target/golden/ and are never tracked: they depend on the
local nuclear data and the platform's floating-point behaviour.

On Linux this refuses to start outside a bounded cgroup (AGENTS.md):

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 \\
      -p TasksMax=128 -p CPUQuota=200% -- env RAYON_NUM_THREADS=2 \\
      python3 scripts/golden_outputs.py record
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GOLDEN = ROOT / "target" / "golden"
CASE_TIMEOUT_S = 600

# Fields that legitimately change between identical runs: wall-clock timings,
# the byte count of a file that holds them, and hashes taken of such a file.
# Everything else must be reproducible.
VOLATILE_KEYS = frozenset({
    "ms", "elapsed_ms", "wall_time_s", "cells_per_s", "output_bytes",
    "mesh_result_sha256", "input_sha256",
})
# The same, where the key name alone is too broad: JSON pointers, as regexes.
VOLATILE_POINTERS = (
    re.compile(r"/dose_rates/runs/\d+/sha256"),  # maintenance: hashes of timed run results
)
TIMING_TEXT = re.compile(r"\b\d+(?:\.\d+)?\s?(?:ms|s)\b")
# export-source writes the hash of its mesh input, which carries timings.
VOLATILE_TEXT = re.compile(r"input_sha256=[0-9a-f]{64}")
# The photon-response file the handbook's course ships (all 92 elements);
# the examples ask users to build the same file with build_photon_response.py.
PHOTON_RESPONSE = "web/learn/maintenance/files/photon-response.json"
WORK_TOKEN = "<WORK>"


@dataclass(frozen=True)
class Case:
    """One command of the corpus.

    `argv` may use `{out}` (this case's empty output directory) and `{work}`
    (the directory holding every case's output, for commands that consume an
    earlier case's result). An argv of one string starting `sh:` is several
    actinv commands joined by ` && `.

    `setup` lists (source, destination) pairs copied into `{out}` before the
    run, for inputs that resolve paths relative to the working directory or to
    themselves; a source is relative to the repository or uses `{work}`.
    A case with setup runs in `{out}`, with `actinv-data` linked there. Only
    files the command creates count as its output.
    """

    name: str
    argv: tuple[str, ...]
    setup: tuple[tuple[str, str], ...] = ()
    needs: tuple[str, ...] = ()


def case(name: str, *argv: str, setup: tuple[tuple[str, str], ...] = (),
         needs: tuple[str, ...] = ()) -> Case:
    return Case(name, argv, setup, needs)


CORPUS: tuple[Case, ...] = (
    # Single-point problems.
    case("run-fns-fe-5min", "run", "examples/fns_fe_5min.json", "{out}/result.json"),
    case("run-pulsed", "run", "examples/pulsed_demo.json", "{out}/result.json"),
    case("run-feed-removal", "run", "examples/feed_removal_demo.json", "{out}/result.json"),
    case("run-damage", "run", "examples/damage_demo.json", "{out}/result.json"),
    case("run-shielding", "run", "examples/shielding_demo.json", "{out}/result.json"),
    case("validate-fns", "validate", "examples/fns_fe_5min.json"),
    case("report-fns", "report", "{work}/run-fns-fe-5min/result.json", "--format", "text",
         "--step", "all", needs=("run-fns-fe-5min",)),
    case("report-fns-html", "report", "{work}/run-fns-fe-5min/result.json", "--format", "html",
         "--out", "{out}/report", needs=("run-fns-fe-5min",)),
    # Inverse problems.
    case("reverse", "reverse", "examples/reverse_demo_problem.json",
         "examples/reverse_demo_measurements.json"),
    case("reverse-qualified", "reverse-qualified", "examples/reverse_qualified/problem.json",
         "examples/reverse_demo_measurements.json", "{out}/qualified.ndjson"),
    case("unfold", "unfold", "examples/unfold_foils/problem.json",
         "examples/unfold_foils/measurements.json", "{out}/unfold.json"),
    # Design questions.
    case("eval-spread", "eval-spread", "examples/eval_spread/problem.json", "{out}/spread.json"),
    case("decide", "decide", "examples/decide/decision.json", "{out}/verdict.json"),
    case("impurities", "impurities", "{root}/examples/impurities_ra_steel/impurities.json",
         "{out}/impurities.json",
         setup=((PHOTON_RESPONSE, "photon-response/nist-xcom-all.json"),)),
    # Meshes and what is built from them.
    case("mesh-demo", "mesh", "examples/mesh_demo.json", "{out}/mesh.ndjson"),
    case("mesh-banded", "mesh", "examples/export_r2s/mesh_banded.json", "{out}/mesh.ndjson"),
    case("export-r2s", "export-r2s", "{work}/mesh-banded/mesh.ndjson", "3", "{out}/r2s.ndjson",
         needs=("mesh-banded",)),
    case("export-source-openmc", "export-source", "openmc", "{work}/export-r2s/r2s.ndjson",
         "{out}/source.xml", needs=("export-r2s",)),
    case("export-source-mcnp", "export-source", "mcnp", "{work}/export-r2s/r2s.ndjson",
         "{out}/source.sdef", needs=("export-r2s",)),
    case("clearance-mesh", "clearance", "{work}/mesh-banded/mesh.ndjson", "3",
         "--jurisdiction", "de", "{out}/clearance.ndjson", needs=("mesh-banded",)),
    case("export-openmc-mesh", "export-openmc-mesh", "{work}/mesh-banded/mesh.ndjson", "2",
         "{out}/mesh_source.py", needs=("mesh-banded",)),
    case("twin", "twin", "examples/twin/twin.json", "{out}/twin.json",
         setup=(("examples/twin", "examples/twin"),
                ("{work}/mesh-banded/mesh.ndjson", "examples/export_r2s/mesh_banded.ndjson")),
         needs=("mesh-banded",)),
    # Waste.
    case("waste-bounds", "waste", "bounds", "examples/waste_bounds/bounds.json", "{out}/bounds.json"),
    case("waste-package", "waste", "package", "examples/waste_package/package.json",
         "{out}/package.json"),
    case("waste-uncertainty", "waste", "uncertainty",
         "examples/waste_uncertainty/uncertainty.json", "{out}/uncertainty.json"),
    case("waste-intrusion", "waste", "intrusion-screen", "examples/intrusion_screen/intrusion.json",
         "{out}/intrusion.json"),
    # The plan names its run results relative to itself, so it runs in a copy.
    case("maintenance",
         "sh:run examples/maintenance/pipe.json examples/maintenance/pipe-result.json"
         " && run examples/maintenance/bracket.json examples/maintenance/bracket-result.json"
         " && maintenance examples/maintenance/plan.json plan-result.json",
         setup=(("examples/maintenance", "examples/maintenance"),
                (PHOTON_RESPONSE, "examples/maintenance/photon-response.json"))),
    # Starting points a new user sees first.
    case("new-template", "new", "{out}/problem.json"),
)


# ---------------------------------------------------------------- running

def binary() -> Path:
    supplied = os.environ.get("ACTINV_BIN")
    path = Path(supplied) if supplied else ROOT / "target" / "release" / "actinv"
    if not path.is_file():
        raise SystemExit(f"no actinv binary at {path}: build it with "
                         "`cargo build --release -p actinv-cli` or set ACTINV_BIN")
    return path


def newest_source_mtime() -> float:
    newest = (ROOT / "Cargo.lock").stat().st_mtime
    for source in (ROOT / "crates").rglob("*"):
        if source.is_file() and "target" not in source.parts:
            newest = max(newest, source.stat().st_mtime)
    return newest


def require_fresh(path: Path, allow_stale: bool) -> None:
    """A stale binary silently reproduces the old baseline (AGENTS.md)."""
    if allow_stale or "ACTINV_BIN" in os.environ:
        return
    if path.stat().st_mtime < newest_source_mtime():
        raise SystemExit(f"{path} is older than the sources under crates/: rebuild it "
                         "(`cargo build --release -p actinv-cli`) or pass --allow-stale")


def require_bounded_cgroup() -> None:
    """The workstation rule of AGENTS.md; a GitHub runner is disposable and needs no cgroup."""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return
    sys.path.insert(0, str(ROOT / "scripts"))
    from preflight import PreflightError, linux_safety_precheck

    try:
        linux_safety_precheck()
    except PreflightError as error:
        reason = error.__cause__ or error
        raise SystemExit(f"golden_outputs.py must run in a bounded cgroup ({reason}); "
                         "see the usage at the top of this script") from None


def files_under(directory: Path) -> set[Path]:
    return {path for path in directory.rglob("*") if path.is_file()
            and not any(part == "actinv-data" for part in path.relative_to(directory).parts)}


def run_case(actinv: Path, item: Case, work: Path) -> tuple[Path, set[Path], str | None]:
    """Run one case; return its output directory, the files placed there before
    the run, and an error, if any."""
    out = work / item.name
    out.mkdir(parents=True)

    def fill(arg: str) -> str:
        return (arg.replace("{out}", str(out)).replace("{work}", str(work))
                .replace("{root}", str(ROOT)))

    for source, destination in item.setup:
        origin = Path(fill(source)) if "{work}" in source else ROOT / source
        target = out / destination
        target.parent.mkdir(parents=True, exist_ok=True)
        if origin.is_dir():
            shutil.copytree(origin, target)
        else:
            shutil.copyfile(origin, target)
    if item.setup:
        (out / "actinv-data").symlink_to(ROOT / "actinv-data")
    inputs = files_under(out)
    cwd = out if item.setup else ROOT
    env = {**os.environ, "RAYON_NUM_THREADS": os.environ.get("RAYON_NUM_THREADS", "2")}

    if item.argv[0].startswith("sh:"):
        steps = item.argv[0][3:].split(" && ")
        commands = [[str(actinv), *map(fill, step.split())] for step in steps]
    else:
        commands = [[str(actinv), *map(fill, item.argv)]]

    stdout_parts: list[str] = []
    for command in commands:
        try:
            done = subprocess.run(command, cwd=cwd, env=env, text=True, capture_output=True,
                                  timeout=CASE_TIMEOUT_S)
        except subprocess.TimeoutExpired:
            return out, inputs, f"timed out after {CASE_TIMEOUT_S} s: {' '.join(command[1:])}"
        stdout_parts.append(done.stdout)
        if done.returncode:
            tail = (done.stderr.strip().splitlines() or ["(no stderr)"])[-1]
            return out, inputs, f"exit {done.returncode}: {tail}"
    (out / "stdout.txt").write_text("".join(stdout_parts), encoding="utf-8")
    return out, inputs, None


# ---------------------------------------------------------------- normalizing

def volatile(key: str, pointer: str) -> bool:
    return key in VOLATILE_KEYS or any(rule.fullmatch(pointer) for rule in VOLATILE_POINTERS)


def scrub(value: object, work: str, pointer: str = "") -> object:
    if isinstance(value, dict):
        return {key: scrub(item, work, f"{pointer}/{key}") for key, item in value.items()
                if not volatile(key, f"{pointer}/{key}")}
    if isinstance(value, list):
        return [scrub(item, work, f"{pointer}/{index}") for index, item in enumerate(value)]
    if isinstance(value, str):
        return value.replace(work, WORK_TOKEN).replace(str(ROOT), "<ROOT>")
    return value


def normalize_text(text: str, work: str) -> str:
    text = text.replace(work, WORK_TOKEN).replace(str(ROOT), "<ROOT>")
    text = VOLATILE_TEXT.sub("<volatile>", text)
    return TIMING_TEXT.sub("<time>", text)


def normalize_file(path: Path, work: str) -> bytes:
    raw = path.read_bytes()
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        return raw
    # JSON is recognized by content: commands also print it to stdout.
    if path.suffix in (".json", ".txt"):
        try:
            return (json.dumps(scrub(json.loads(text), work), indent=1, sort_keys=True)
                    + "\n").encode()
        except json.JSONDecodeError:
            pass
    if path.suffix == ".ndjson":
        try:
            lines = [json.dumps(scrub(json.loads(line), work), sort_keys=True)
                     for line in text.splitlines() if line.strip()]
            return ("\n".join(lines) + "\n").encode()
        except json.JSONDecodeError:
            pass
    return normalize_text(text, work).encode()


def collect(out: Path, work: Path, store: Path, inputs: set[Path]) -> dict[str, str]:
    """Normalize every file a case created into `store`; return {file: sha256}."""
    hashes: dict[str, str] = {}
    for path in sorted(files_under(out) - inputs):
        relative = path.relative_to(out)
        data = normalize_file(path, str(work))
        target = store / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        hashes[relative.as_posix()] = hashlib.sha256(data).hexdigest()
    return hashes


def run_corpus(actinv: Path, store: Path, only: set[str] | None) -> dict[str, object]:
    if store.exists():
        shutil.rmtree(store)
    store.mkdir(parents=True)
    results: dict[str, object] = {}
    failed: set[str] = set()
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="golden-work-") as scratch:
        work = Path(scratch)
        for item in CORPUS:
            if only and item.name not in only:
                continue
            missing = [need for need in item.needs if need in failed or need not in results]
            if missing:
                results[item.name] = {"error": f"needs {', '.join(missing)}"}
                failed.add(item.name)
                print(f"  skip  {item.name}: needs {', '.join(missing)}", flush=True)
                continue
            out, inputs, error = run_case(actinv, item, work)
            if error:
                results[item.name] = {"error": error}
                failed.add(item.name)
                print(f"  FAIL  {item.name}: {error}", flush=True)
                continue
            results[item.name] = {"files": collect(out, work, store / item.name, inputs)}
            print(f"  ok    {item.name}", flush=True)
    return results


# ---------------------------------------------------------------- comparing

def numeric_drift(old: object, new: object, pointer: str = "") -> tuple[list[str], float]:
    """Return the JSON pointers that differ and the largest relative change of a number."""
    if isinstance(old, dict) and isinstance(new, dict):
        paths: list[str] = []
        worst = 0.0
        for key in sorted(set(old) | set(new)):
            if key not in old or key not in new:
                paths.append(f"{pointer}/{key} (only in {'new' if key in new else 'baseline'})")
                worst = math.inf
                continue
            sub, drift = numeric_drift(old[key], new[key], f"{pointer}/{key}")
            paths += sub
            worst = max(worst, drift)
        return paths, worst
    if isinstance(old, list) and isinstance(new, list):
        if len(old) != len(new):
            return [f"{pointer} (length {len(old)} -> {len(new)})"], math.inf
        paths, worst = [], 0.0
        for index, (a, b) in enumerate(zip(old, new)):
            sub, drift = numeric_drift(a, b, f"{pointer}/{index}")
            paths += sub
            worst = max(worst, drift)
        return paths, worst
    if old == new:
        return [], 0.0
    numbers = (int, float)
    if isinstance(old, numbers) and isinstance(new, numbers) and not isinstance(old, bool):
        scale = max(abs(old), abs(new))
        drift = abs(old - new) / scale if scale and math.isfinite(scale) else math.inf
        return [f"{pointer}: {old!r} -> {new!r}"], drift
    return [f"{pointer}: {str(old)[:60]!r} -> {str(new)[:60]!r}"], math.inf


def explain(old_path: Path, new_path: Path) -> str:
    try:
        if old_path.suffix == ".ndjson":
            old = [json.loads(line) for line in old_path.read_text().splitlines()]
            new = [json.loads(line) for line in new_path.read_text().splitlines()]
        else:
            old, new = json.loads(old_path.read_text()), json.loads(new_path.read_text())
    except (json.JSONDecodeError, UnicodeDecodeError):
        return "content differs (not JSON)"
    paths, worst = numeric_drift(old, new)
    first = "; ".join(paths[:3])
    size = "structural" if math.isinf(worst) else f"max relative change {worst:.3g}"
    return f"{len(paths)} values differ, {size}: {first}"


def compare(baseline: dict, current: dict, base_store: Path, new_store: Path) -> int:
    differences = 0
    for name in sorted(set(baseline) | set(current)):
        old, new = baseline.get(name), current.get(name)
        if old is None or new is None:
            print(f"  DIFF  {name}: only in {'current run' if old is None else 'baseline'}")
            differences += 1
            continue
        if "error" in old or "error" in new:
            if old.get("error") != new.get("error"):
                print(f"  DIFF  {name}: {old.get('error', 'ok')!r} -> {new.get('error', 'ok')!r}")
                differences += 1
            else:
                print(f"  same  {name} (fails in both: {old['error']})")
            continue
        old_files, new_files = old["files"], new["files"]
        changed = [file for file in sorted(set(old_files) | set(new_files))
                   if old_files.get(file) != new_files.get(file)]
        if not changed:
            print(f"  same  {name}")
            continue
        differences += 1
        print(f"  DIFF  {name}")
        for file in changed:
            if file not in old_files or file not in new_files:
                print(f"          {file}: only in {'current run' if file in new_files else 'baseline'}")
            else:
                print(f"          {file}: "
                      f"{explain(base_store / name / file, new_store / name / file)}")
    return differences


# ---------------------------------------------------------------- commands

def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("action", choices=("record", "check", "stable"))
    parser.add_argument("--name", default="baseline",
                        help="baseline name under target/golden/ (default: baseline)")
    parser.add_argument("--only", action="append", metavar="CASE",
                        help="run only this case (repeatable)")
    parser.add_argument("--allow-stale", action="store_true",
                        help="run even if the binary is older than the sources")
    parser.add_argument("--list", action="store_true", help="list the corpus and exit")
    args = parser.parse_args(argv)

    if args.list:
        for item in CORPUS:
            print(f"{item.name:24} actinv {' '.join(item.argv)}")
        return 0

    require_bounded_cgroup()
    actinv = binary()
    require_fresh(actinv, args.allow_stale)
    only = set(args.only) if args.only else None
    unknown = (only or set()) - {item.name for item in CORPUS}
    if unknown:
        parser.error(f"unknown case: {', '.join(sorted(unknown))}")

    base_store = GOLDEN / args.name
    manifest = GOLDEN / f"{args.name}.json"

    if args.action == "record":
        print(f"recording {args.name} with {actinv}")
        results = run_corpus(actinv, base_store, only)
        manifest.write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
        failures = sum("error" in result for result in results.values())
        print(f"recorded {len(results)} cases ({failures} failing) in {manifest}")
        return 0

    if args.action == "check":
        if not manifest.is_file():
            raise SystemExit(f"no baseline {manifest}: run `record` on the commit before the change")
        baseline = json.loads(manifest.read_text())
        if only:
            baseline = {name: value for name, value in baseline.items() if name in only}
        print(f"checking against {args.name} with {actinv}")
        current = run_corpus(actinv, GOLDEN / f"{args.name}-check", only)
        differences = compare(baseline, current, base_store, GOLDEN / f"{args.name}-check")
        print("all cases identical" if not differences else f"{differences} case(s) differ")
        return 1 if differences else 0

    print("first run")
    first = run_corpus(actinv, GOLDEN / "stable-a", only)
    print("second run")
    second = run_corpus(actinv, GOLDEN / "stable-b", only)
    differences = compare(first, second, GOLDEN / "stable-a", GOLDEN / "stable-b")
    print("every output is reproducible" if not differences
          else f"{differences} case(s) vary between identical runs: extend VOLATILE_KEYS")
    return 1 if differences else 0


if __name__ == "__main__":
    sys.exit(main())
