#!/usr/bin/env python3
"""P202 harness (protocols/ACTINV-P202_PROTOCOL.md): roundoff-level sensitivities leave the band's parameter counts,
and the adjoint, requalified under that rule, is what `auto` takes when it needs fewer solves.

  python3 controls/p202_harness.py build     the candidate (this checkout) and the baseline (BASE, in a git worktree
                                             under target/p202-work/base-src), both release builds
  python3 controls/p202_harness.py observe   P201's problems A-G: the baseline forward, and the candidate forward,
                                             adjoint and auto; then problem A's alternating timing runs
  python3 controls/p202_harness.py assemble  write results/p202_record.json
  python3 controls/p202_harness.py --selftest

The problems, the run measurement (os.wait4 on each `actinv run` child), the trace parsing and the bounded-cgroup and
clean-tree checks are P201's and P185's, imported unchanged. Outputs go under target/p202-work.
"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
sys.path.insert(0, str(ROOT / "scripts"))
import p185_harness as p185  # noqa: E402
import p201_harness as p201  # noqa: E402

SCHEMA = "actinv-p202-record-1"
WORK = ROOT / "target" / "p202-work"
PROBLEMS_DIR = WORK / "problems"
RESULTS_DIR = WORK / "results"
STDERR_DIR = WORK / "stderr"
RECORD = ROOT / "results" / "p202_record.json"
BASE = "0fa4a80aad2bbc2f68cfae1b0427517102052afd"     # master after P201A-FAIL: auto forward, the exact-zero count
BASE_SRC = WORK / "base-src"
BASE_TARGET = WORK / "base-target"
STEPS = ("build", "observe")
PROBLEM_NAMES = p201.PROBLEM_NAMES
KINDS = ("base", "forward", "adjoint", "auto")       # base: the baseline binary on the forward spec
TIMING_REPEATS = 3


def plan():
    """[(run id, problem, kind, timing repeat or None)] in execution order."""
    runs = [(f"{name}_{kind}", name, kind, None) for name in PROBLEM_NAMES for kind in KINDS]
    for repeat in range(1, TIMING_REPEATS + 1):
        runs += [(f"A_timing{repeat}_{method}", "A", method, repeat) for method in ("forward", "adjoint")]
    return runs


def spec_method(kind):
    """The sensitivity_method a run's spec carries: the baseline runs the forward spec."""
    return "forward" if kind == "base" else kind


def start(step):
    print(f"p202_harness {step}: checking the tree and the cgroup")
    p185.require_clean()
    cg = p201.bounded()
    WORK.mkdir(parents=True, exist_ok=True)
    return cg


def finish(step, document):
    p185.write_json(WORK / f"step_{step}.json", document)
    print(f"p202_harness {step}: wrote {(WORK / f'step_{step}.json').relative_to(ROOT)}")


def step_record(step):
    path = WORK / f"step_{step}.json"
    if not path.is_file():
        sys.exit(f"p202_harness: no {path.relative_to(ROOT)}: run `{step}` first")
    return json.loads(path.read_text())


def build():
    cg = start("build")
    if not BASE_SRC.exists():
        p = subprocess.run(["git", "worktree", "add", "--detach", str(BASE_SRC), BASE], capture_output=True,
                           text=True, cwd=ROOT, timeout=600)
        if p.returncode:
            sys.exit(f"p202_harness: git worktree add failed: {p.stderr}")
    if p185.text(["git", "rev-parse", "HEAD"], cwd=BASE_SRC) != BASE:
        sys.exit(f"p202_harness: {BASE_SRC} is not at {BASE}")
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    record = {"cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]), "base_commit": BASE}
    for name, cwd, target in (("candidate", ROOT, target_dir), ("baseline", BASE_SRC, BASE_TARGET)):
        print(f"  building the {name}")
        record[name] = p185.cargo_build(cwd, target)
        if record[name]["exit"] == 0:
            record[name]["version"] = p185.text([record[name]["binary"], "--version"])
    finish("build", record)
    if record["candidate"]["exit"] or record["baseline"]["exit"]:
        sys.exit("p202_harness: a build failed")
    if record["baseline"]["git_head"] != BASE or record["baseline"]["git_dirty"]:
        sys.exit("p202_harness: the baseline was not built from a clean BASE checkout")


def write_problems(yields_path):
    base = json.loads(p201.BASE_SPEC.read_text())
    specs = {}
    for name in PROBLEM_NAMES:
        spec = p201.problem(name, base, yields_path, p201.PINS["u235_yields"])
        for method in ("forward", "adjoint", "auto"):
            path = PROBLEMS_DIR / (f"{name}.json" if method == "auto" else f"{name}_{method}.json")
            p185.write_json(path, p201.with_method(spec, method))
            specs[(name, method)] = {"path": str(path), "sha256": p185.sha256(path)}
    return specs


def observe():
    cg = start("observe")
    built = step_record("build")
    binaries = {}
    for name in ("candidate", "baseline"):
        exe = Path(built[name]["binary"])
        if p185.sha256(exe) != built[name]["binary_sha256"]:
            sys.exit(f"p202_harness: the {name} binary changed since the build")
        binaries[name] = exe
    if not p201.CATALOG_DIR.is_dir():
        sys.exit(f"p202_harness: no {p201.CATALOG_DIR}: the catalog references need it")
    for directory in (PROBLEMS_DIR, RESULTS_DIR, STDERR_DIR):
        directory.mkdir(parents=True, exist_ok=True)
    p201.DATA_DIR = WORK / "data"
    yields_path = p201.extract_yields()
    specs = write_problems(yields_path)
    env = dict(os.environ, ACTINV_TRACE="1", RAYON_NUM_THREADS="2", ACTINV_DATA_DIR=str(p201.CATALOG_DIR))
    runs = {}
    for run_id, name, kind, repeat in plan():
        spec = specs[(name, spec_method(kind))]
        exe = binaries["baseline" if kind == "base" else "candidate"]
        out, err = RESULTS_DIR / f"{run_id}.json", STDERR_DIR / f"{run_id}.txt"
        out.unlink(missing_ok=True)
        code, wall, rss = p201.measured_run([exe, "run", spec["path"], out], env, err)
        stderr_text = err.read_text(errors="replace")
        tangents, tracked = p201.parse_trace(stderr_text)
        runs[run_id] = {"problem": name, "kind": kind, "method": spec_method(kind), "timing_repeat": repeat,
                        "binary": "baseline" if kind == "base" else "candidate",
                        "spec": spec["path"], "spec_sha256": spec["sha256"], "exit": code, "wall_s": wall,
                        "peak_rss_kb": rss, "tangents": tangents, "tracked_states": tracked, "stderr": str(err),
                        "stderr_tail": stderr_text[-1000:], "result": str(out) if out.is_file() else None,
                        "result_sha256": p185.sha256(out) if out.is_file() else None,
                        "ledger_sensitivity_method": p201.ledger_method(out) if out.is_file() else None}
        print(f"observe {run_id}: exit {code}, {wall:.1f} s, {rss / 1024:.0f} MiB, T={tangents}, m={tracked}, "
              f"ledger {runs[run_id]['ledger_sensitivity_method']}")
    finish("observe", {"runs": runs, "cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]),
                       "binaries": {n: {"path": str(p), "sha256": p185.sha256(p)} for n, p in binaries.items()},
                       "catalog_dir": str(p201.CATALOG_DIR),
                       "inputs": {"base_spec": str(p201.BASE_SPEC), "base_spec_sha256": p185.sha256(p201.BASE_SPEC),
                                  "u235_yields": str(yields_path), "u235_yields_sha256": p185.sha256(yields_path)}})


def missing_runs(runs):
    return [run_id for run_id, *_ in plan() if run_id not in runs or not runs[run_id].get("result_sha256")]


def assemble():
    built, observed = step_record("build"), step_record("observe")
    missing = missing_runs(observed["runs"])
    if missing:
        sys.exit(f"p202_harness: refusing to assemble: no result for {', '.join(missing)}")
    record = {"schema": SCHEMA, "base_commit": BASE, "problems": list(PROBLEM_NAMES), "kinds": list(KINDS),
              "timing_repeats": TIMING_REPEATS, "build": built, "observe": observed}
    p185.write_json(RECORD, record)
    print(f"record -> {RECORD.relative_to(ROOT)}")


def selftest():
    ids = [run_id for run_id, *_ in plan()]
    assert len(ids) == len(set(ids)) == 7 * 4 + 2 * TIMING_REPEATS
    assert ids[:4] == ["A_base", "A_forward", "A_adjoint", "A_auto"]
    assert [spec_method(k) for k in KINDS] == ["forward", "forward", "adjoint", "auto"]
    assert missing_runs({}) == ids
    full = {run_id: {"result_sha256": "x"} for run_id in ids}
    assert missing_runs(full) == []
    full["B_base"]["result_sha256"] = None
    assert missing_runs(full) == ["B_base"]
    assert len(BASE) == 40 and all(c in "0123456789abcdef" for c in BASE)
    print("p202_harness selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", nargs="?", choices=[*STEPS, "assemble"])
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    if not args.step:
        ap.error("a step or --selftest")
    return {"build": build, "observe": observe, "assemble": assemble}[args.step]() or 0


if __name__ == "__main__":
    sys.exit(main())
