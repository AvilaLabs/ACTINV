#!/usr/bin/env python3
"""P201 harness (protocols/ACTINV-P201_PROTOCOL.md): adjoint sensitivities for uncertainty bands.

  python3 controls/p201_harness.py build     the release binary of this checkout (target/release/actinv)
  python3 controls/p201_harness.py observe   problems A-H, each run with sensitivity_method forward, adjoint and auto
                                             (H: forward and auto only), and problem A's timing runs
  python3 controls/p201_harness.py assemble  write results/p201_record.json
  python3 controls/p201_harness.py --selftest

Outputs go under target/p201-work. Build and observe refuse to start on a dirty tracked tree or outside a bounded
cgroup (6 GiB, no swap, 128 tasks, at most 4 CPUs); the tree, cgroup and build helpers are P185's, imported unchanged.
Every run is one `actinv run` child with ACTINV_TRACE=1 and RAYON_NUM_THREADS=2, stderr kept in a file; its wall time
and peak resident memory come from os.wait4 on the child's pid (as scripts/perf_gate.py measures). The problems are
scripts/perf/bracket_bands.json (problem A) and variations of it; their `catalog:` references resolve through the
repository's actinv-data directory (ACTINV_DATA_DIR, since the problem files live under target/).
"""
import argparse
import copy
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
sys.path.insert(0, str(ROOT / "scripts"))
import p185_harness as p185  # noqa: E402

SCHEMA = "actinv-p201-record-1"
WORK = ROOT / "target" / "p201-work"
PROBLEMS_DIR = WORK / "problems"
RESULTS_DIR = WORK / "results"
STDERR_DIR = WORK / "stderr"
DATA_DIR = WORK / "data"
RECORD = ROOT / "results" / "p201_record.json"
BASE_SPEC = ROOT / "scripts" / "perf" / "bracket_bands.json"
CATALOG_DIR = ROOT / "actinv-data"
NFPY_ARCHIVE = Path.home() / "nuclear-data" / "endfb-viii.0-nfpy.zip"
NFPY_MEMBER = "ENDF-B-VIII.0_nfy/nfy-092_U_235.endf"
PINS = {
    "nfpy_archive": "92c5371fdb21eecf4989f48828671b904186abc6386b3d7510c8fcee2ee5ffcf",
    "u235_yields": "9e1320293a544fc03f33f804a15a9e3ccc3be026552ee6dbc03b8d3e24615e41",
}
BINARY = ROOT / "target" / "release" / "actinv"
STEPS = ("build", "observe")
PROBLEM_NAMES = ("A", "B", "C", "D", "E", "F", "G")
METHODS = ("forward", "adjoint", "auto")
TIMING_REPEATS = 3
RUN_TIMEOUT_S = 6 * 3600
MAX_PARSE_BYTES = 1500 * (1 << 20)       # larger results are not parsed here; the ledger method is then "unread"
TRACE_TANGENTS = re.compile(r"ACTINV_TRACE net_done tangents=(\d+)")
SUMMARY = re.compile(r"(\d+) steps, (\d+) of (\d+) states")
IRRADIATION_S = "15778800 s"
COOLING_S = ("3600 s", "86400 s", "2592000 s", "31557600 s")


# ---------------------------------------------------------------------------------------------------- helpers
def sha256(path):
    return p185.sha256(path)


def bounded():
    """The cgroup record, after the workstation precheck (scripts/preflight.py) and P185's limits."""
    from preflight import PreflightError, linux_safety_precheck
    try:
        linux_safety_precheck()
    except PreflightError as error:
        sys.exit(f"p201_harness: refusing to run: {error.__cause__ or error}")
    return p185.require_bounded()


def start(step):
    """Common start of a step: clean tree, bounded cgroup, work directory. Returns the cgroup record."""
    print(f"p201_harness {step}: checking the tree and the cgroup")
    p185.require_clean()
    cg = bounded()
    WORK.mkdir(parents=True, exist_ok=True)
    return cg


def finish(step, document):
    p185.write_json(WORK / f"step_{step}.json", document)
    print(f"p201_harness {step}: wrote {(WORK / f'step_{step}.json').relative_to(ROOT)}")


def step_record(step):
    path = WORK / f"step_{step}.json"
    if not path.is_file():
        sys.exit(f"p201_harness: no {path.relative_to(ROOT)}: run `{step}` first")
    return json.loads(path.read_text())


# --------------------------------------------------------------------------------------------------- problems
def schedule_of(*steps):
    return [{"dt": dt, "flux": flux} for dt, flux in steps]


def reversed_spectrum(spectrum):
    """The spectrum with its group values in reverse order: the same length and total, a clearly different shape.
    relative_error is uniform in the base spectrum, so reversing it too leaves it as it was."""
    other = copy.deepcopy(spectrum)
    other["flux_per_group"] = list(reversed(spectrum["flux_per_group"]))
    if spectrum.get("relative_error") is not None:
        other["relative_error"] = list(reversed(spectrum["relative_error"]))
    return other


def problem(name, base=None, yields_path=None, yields_sha=None):
    """Problem NAME's spec (without sensitivity_method), built from the bracket-bands spec."""
    spec = copy.deepcopy(base if base is not None else json.loads(BASE_SPEC.read_text()))
    uncertainty = spec["uncertainty"]
    if name != "A":
        spec["title"] = f"P201 problem {name}: " + spec["title"]
    if name == "A":
        pass                              # the bracket-bands spec, unchanged
    elif name == "B":
        del uncertainty["responses"]
    elif name == "C":
        spec["schedule"] = (schedule_of(*[(IRRADIATION_S, 1.0)] * 4)
                            + schedule_of(*[(dt, 0.0) for dt in COOLING_S]))
        uncertainty["voi"] = {"top": 10}
        uncertainty["isomer"] = {"top": 10}
        uncertainty["design"] = {"top": 10}
    elif name == "D":
        schedule = spec["schedule"]
        schedule.insert(1, {"dt": "1 s", "flux": 0.0, "partition": {"Mn": 0.5, "Co": 0.25}})
    elif name == "E":
        spec["schedule"][1] = {"dt": spec["schedule"][1]["dt"], "flux": 1.0,
                               "spectrum": reversed_spectrum(spec["spectrum"])}
    elif name == "F":
        spec["material"] = {"mass_g": 1.0, "basis": "wt_percent", "composition": {"U235": 100.0}}
        spec["fission_yields"] = {"files": [{"path": str(yields_path), "sha256": yields_sha}],
                                  "energy": "spectrum_average"}
        uncertainty["channels"] = ["cross_section_mf33", "decay_constants", "fission_yields"]
        uncertainty["responses"] = ["activity:Cs137", "activity:I131", "activity:Sr90", "heat.total"]
    elif name == "G":
        uncertainty["channels"] = ["flux"]
        del uncertainty["covariance"]
    else:
        raise ValueError(f"no problem {name}")
    return spec


def with_method(spec, method):
    """The spec with uncertainty.sensitivity_method set; auto is the absent key."""
    if method not in METHODS:
        raise ValueError(f"no sensitivity method {method}")
    spec = copy.deepcopy(spec)
    spec["uncertainty"].pop("sensitivity_method", None)
    if method != "auto":
        spec["uncertainty"]["sensitivity_method"] = method
    return spec


def methods_of(name):
    return METHODS


def plan():
    """[(run id, problem, method, timing repeat or None)] in execution order: every problem's runs, then problem A's
    timing runs, forward and adjoint alternating."""
    runs = [(f"{name}_{method}", name, method, None) for name in PROBLEM_NAMES for method in methods_of(name)]
    for repeat in range(1, TIMING_REPEATS + 1):
        runs += [(f"A_timing{repeat}_{method}", "A", method, repeat) for method in ("forward", "adjoint")]
    return runs


# ------------------------------------------------------------------------------------------------------ parsing
def parse_trace(stderr_text):
    """(tangents from the net_done trace line, tracked states from the summary line); None for a line not found."""
    tangents = TRACE_TANGENTS.search(stderr_text)
    summary = SUMMARY.search(stderr_text)
    return (int(tangents.group(1)) if tangents else None, int(summary.group(2)) if summary else None)


def ledger_method(path):
    """ledger.uncertainty.sensitivity_method of a result file: the string, None when the key is absent, "unread"
    when the file is too large to parse here, "unreadable" when it is not a result."""
    if path.stat().st_size > MAX_PARSE_BYTES:
        return "unread"
    try:
        ledger = json.loads(path.read_text())["ledger"]
    except (ValueError, KeyError):
        return "unreadable"
    uncertainty = ledger.get("uncertainty")
    return uncertainty.get("sensitivity_method") if isinstance(uncertainty, dict) else None


def measured_run(command, env, stderr_path, timeout=RUN_TIMEOUT_S):
    """Run one child; (exit code, wall seconds, peak resident KiB). Its pid is waited on with os.wait4, which
    reports the resources of that child alone; stderr goes to a file so a full pipe never stalls it."""
    command = [str(c) for c in command]
    print("  $ " + " ".join(command))
    with open(stderr_path, "wb") as log:
        started = time.perf_counter()
        child = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.DEVNULL, stderr=log)
        while True:
            pid, status, usage = os.wait4(child.pid, os.WNOHANG)
            if pid:
                break
            if time.perf_counter() - started > timeout:
                child.kill()
                os.wait4(child.pid, 0)
                child.returncode = -9
                return -9, time.perf_counter() - started, 0
            time.sleep(0.05)
        wall = time.perf_counter() - started
    child.returncode = os.waitstatus_to_exitcode(status)
    return child.returncode, wall, int(usage.ru_maxrss)   # Linux reports ru_maxrss in KiB


# ------------------------------------------------------------------------------------------------------ build
def build():
    cg = start("build")
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    print("  building the release binary")
    candidate = p185.cargo_build(ROOT, target_dir)
    record = {"cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]), "candidate": candidate}
    if candidate["exit"] == 0:
        record["candidate"]["version"] = p185.text([candidate["binary"], "--version"])
    finish("build", record)
    if candidate["exit"]:
        sys.exit("p201_harness: the build failed")


# ---------------------------------------------------------------------------------------------------- observe
def extract_yields():
    """The U-235 yield file, extracted from the ENDF/B-VIII.0 archive into WORK/data; both hashes are checked."""
    if not NFPY_ARCHIVE.is_file() or sha256(NFPY_ARCHIVE) != PINS["nfpy_archive"]:
        sys.exit(f"p201_harness: {NFPY_ARCHIVE} is not the pinned archive")
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    target = DATA_DIR / Path(NFPY_MEMBER).name
    with zipfile.ZipFile(NFPY_ARCHIVE) as z:
        target.write_bytes(z.read(NFPY_MEMBER))
    if sha256(target) != PINS["u235_yields"]:
        sys.exit(f"p201_harness: {target} is not the pinned U-235 yield file")
    return target


def write_problems(yields_path):
    """Write every problem's auto spec and, for each method that is run, its variant; {run key: spec record}."""
    base = json.loads(BASE_SPEC.read_text())
    specs = {}
    for name in PROBLEM_NAMES:
        spec = problem(name, base, yields_path, PINS["u235_yields"])
        for method in methods_of(name):
            path = PROBLEMS_DIR / (f"{name}.json" if method == "auto" else f"{name}_{method}.json")
            p185.write_json(path, with_method(spec, method))
            specs[(name, method)] = {"path": str(path), "sha256": sha256(path)}
    return specs


def observe():
    cg = start("observe")
    built = step_record("build")
    exe = Path(built["candidate"]["binary"])
    if sha256(exe) != built["candidate"]["binary_sha256"]:
        sys.exit("p201_harness: the binary changed since the build")
    if not CATALOG_DIR.is_dir():
        sys.exit(f"p201_harness: no {CATALOG_DIR}: the catalog references need it")
    for directory in (PROBLEMS_DIR, RESULTS_DIR, STDERR_DIR):
        directory.mkdir(parents=True, exist_ok=True)
    yields_path = extract_yields()
    specs = write_problems(yields_path)
    env = dict(os.environ, ACTINV_TRACE="1", RAYON_NUM_THREADS="2", ACTINV_DATA_DIR=str(CATALOG_DIR))
    runs = {}
    for run_id, name, method, repeat in plan():
        spec = specs[(name, method)]
        out, err = RESULTS_DIR / f"{run_id}.json", STDERR_DIR / f"{run_id}.txt"
        out.unlink(missing_ok=True)
        code, wall, rss = measured_run([exe, "run", spec["path"], out], env, err)
        stderr_text = err.read_text(errors="replace")
        tangents, tracked = parse_trace(stderr_text)
        runs[run_id] = {"problem": name, "method": method, "timing_repeat": repeat, "spec": spec["path"],
                        "spec_sha256": spec["sha256"], "exit": code, "wall_s": wall, "peak_rss_kb": rss,
                        "tangents": tangents, "tracked_states": tracked, "stderr": str(err),
                        "stderr_tail": stderr_text[-1000:], "result": str(out) if out.is_file() else None,
                        "result_sha256": sha256(out) if out.is_file() else None,
                        "ledger_sensitivity_method": ledger_method(out) if out.is_file() else None}
        print(f"observe {run_id}: exit {code}, {wall:.1f} s, {rss / 1024:.0f} MiB, T={tangents}, m={tracked}, "
              f"ledger {runs[run_id]['ledger_sensitivity_method']}")
    finish("observe", {"runs": runs, "cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]),
                       "binary": str(exe), "binary_sha256": sha256(exe), "catalog_dir": str(CATALOG_DIR),
                       "inputs": {"base_spec": str(BASE_SPEC), "base_spec_sha256": sha256(BASE_SPEC),
                                  "u235_yields": str(yields_path), "u235_yields_sha256": sha256(yields_path),
                                  "nfpy_archive_sha256": sha256(NFPY_ARCHIVE)}})


# --------------------------------------------------------------------------------------------------- assemble
def missing_runs(runs):
    """Run ids the plan names that the observation lacks or that left no result file."""
    return [run_id for run_id, *_ in plan() if run_id not in runs or not runs[run_id].get("result_sha256")]


def assemble():
    built, observed = step_record("build"), step_record("observe")
    missing = missing_runs(observed["runs"])
    if missing:
        sys.exit(f"p201_harness: refusing to assemble: no result for {', '.join(missing)}")
    record = {"schema": SCHEMA, "pins": PINS, "problems": list(PROBLEM_NAMES), "methods": list(METHODS),
              "timing_repeats": TIMING_REPEATS, "build": built, "observe": observed}
    p185.write_json(RECORD, record)
    print(f"record -> {RECORD.relative_to(ROOT)}")


# ---------------------------------------------------------------------------------------------------- selftest
def selftest():
    base = json.loads(BASE_SPEC.read_text())
    a = problem("A", base)
    assert a == base
    assert "responses" not in problem("B", base)["uncertainty"]
    c = problem("C", base)
    assert len(c["schedule"]) == 8 and [s["flux"] for s in c["schedule"]] == [1.0] * 4 + [0.0] * 4
    assert all(c["uncertainty"][k] == {"top": 10} for k in ("voi", "isomer", "design"))
    d = problem("D", base)
    assert len(d["schedule"]) == 4 and d["schedule"][1]["partition"] == {"Mn": 0.5, "Co": 0.25}
    assert d["schedule"][1]["flux"] == 0.0 and d["schedule"][0] == base["schedule"][0]
    e = problem("E", base)
    spectrum = e["schedule"][1]["spectrum"]
    assert e["schedule"][1]["flux"] == 1.0 and len(spectrum["flux_per_group"]) == len(base["spectrum"]["flux_per_group"])
    assert spectrum["flux_per_group"] != base["spectrum"]["flux_per_group"]
    assert sorted(spectrum["flux_per_group"]) == sorted(base["spectrum"]["flux_per_group"])
    assert spectrum["relative_error"] == base["spectrum"]["relative_error"]
    f = problem("F", base, Path("/x/nfy.endf"), "ab")
    assert f["material"]["composition"] == {"U235": 100.0} and f["material"]["mass_g"] == 1.0
    assert f["fission_yields"]["files"] == [{"path": "/x/nfy.endf", "sha256": "ab"}]
    assert "fission_yields" in f["uncertainty"]["channels"] and len(f["uncertainty"]["responses"]) == 4
    g = problem("G", base)
    assert g["uncertainty"]["channels"] == ["flux"] and "covariance" not in g["uncertainty"]
    try:
        problem("Z", base)
    except ValueError:
        pass
    else:
        raise AssertionError("an unknown problem must be refused")
    assert "sensitivity_method" not in with_method(a, "auto")["uncertainty"]
    assert with_method(a, "adjoint")["uncertainty"]["sensitivity_method"] == "adjoint"
    assert "sensitivity_method" not in a["uncertainty"], "with_method must not edit its argument"
    ids = [run_id for run_id, *_ in plan()]
    assert len(ids) == len(set(ids)) == 7 * 3 + 2 * TIMING_REPEATS
    assert [i for i in ids if i.startswith("A_timing")] == [f"A_timing{r}_{m}" for r in (1, 2, 3)
                                                             for m in ("forward", "adjoint")]
    text = "ACTINV_TRACE cov covered_rows=3\nACTINV_TRACE net_done tangents=13265 params=1 cov_entries=2 covered_params=3\n" \
           "3 steps, 812 of 4096 states, 1234.5 ms -> out.json\n"
    assert parse_trace(text) == (13265, 812) and parse_trace("nothing") == (None, None)
    assert missing_runs({}) == ids
    full = {run_id: {"result_sha256": "x"} for run_id in ids}
    assert missing_runs(full) == []
    full["B_auto"]["result_sha256"] = None
    assert missing_runs(full) == ["B_auto"]
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        result = tmp / "r.json"
        result.write_text(json.dumps({"ledger": {"uncertainty": {"sensitivity_method": "adjoint"}}}))
        assert ledger_method(result) == "adjoint"
        result.write_text(json.dumps({"ledger": {"uncertainty": {}}}))
        assert ledger_method(result) is None
        result.write_text(json.dumps({"ledger": {}}))
        assert ledger_method(result) is None
        result.write_text("{}")
        assert ledger_method(result) == "unreadable"
        log = tmp / "e.txt"
        code, wall, rss = measured_run([sys.executable, "-c", "x = b'x' * (30 << 20); import sys; sys.exit(3)"],
                                       dict(os.environ), log, timeout=60)
        assert code == 3 and wall > 0 and rss > 20 * 1024, (code, wall, rss)
    print("p201_harness selftest: PASS")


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
