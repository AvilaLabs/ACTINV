#!/usr/bin/env python3
"""P201 checker (protocols/ACTINV-P201_PROTOCOL.md). It reads results/p201_record.json, the problem files and the
result files it names, with its own code (nothing from p201_harness.py or ACTINV).

  G2  Nominal identity: for each problem run forward and adjoint, the two results are equal once the timing keys and
      the bands (steps[*].uncertainty) and the method record are removed (STRIP_* below).
  G3  Sensitivities: every per-parameter sensitivity list in every band names the same parameters in the same order,
      and max |s_adjoint - s_forward| <= SENSITIVITY_TOL * max |s_forward| over the list.
  G4  Bands: every other number of every band agrees to BAND_REL of the forward value or BAND_ABS of the response's
      nominal; integers and strings are equal.
  G5  The auto rule: the run without sensitivity_method took the method R*(S+1) < 2*T names; the forward run's ledger
      has no sensitivity_method and the adjoint run's says "adjoint"; the auto run's result equals the chosen method's.
  G6  Speed (problem A): median forward wall over median adjoint wall of the timing runs is at least RATIO.
  G7  Memory (problem A): the largest adjoint peak RSS is at most MEMORY_RATIO times the smallest forward one.
  G8  Every run of the plan is in the record and exited 0.

  python3 controls/check_p201.py              check results/p201_record.json, write results/p201_verdict.json
  python3 controls/check_p201.py --no-write   recompute and compare with the committed verdict (if there is one)
  python3 controls/check_p201.py --selftest
"""
import argparse
import copy
import hashlib
import json
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECORD = ROOT / "results" / "p201_record.json"
VERDICT = ROOT / "results" / "p201_verdict.json"
RECORD_SCHEMA = "actinv-p201-record-1"
SCHEMA = "actinv-p201-verdict-1"
PROBLEMS = ("A", "B", "C", "D", "E", "F", "G")
METHODS = ("forward", "adjoint", "auto")
TIMING_REPEATS = 3
SENSITIVITY_TOL = 1e-9     # G3: max |s_adj - s_fwd| over max |s_fwd| of a list
BAND_REL = 1e-8            # G4: relative to the forward value ...
BAND_ABS = 1e-12           # ... or to the response's nominal
RATIO = 4.0  # set at registration from one development run (5.6)
MEMORY_RATIO = 1.05        # G7

# G2: what is removed before two results are compared. The top-level "ms" key and every steps[*].uncertainty (G3 and
# G4 read the bands themselves), ledger.uncertainty.sensitivity_method (G5 reads it), and, anywhere in the result,
# every key that ends in "_ms" or is one of STRIP_KEYS (wall times).
STRIP_TOP = ("ms",)
STRIP_STEP_KEYS = ("uncertainty",)
STRIP_LEDGER_UNCERTAINTY = ("sensitivity_method",)
STRIP_KEYS = ("wall_s", "elapsed")
STRIP_SUFFIX = "_ms"

# G3: the per-parameter lists of a response band, as key paths inside the band, and the key holding the derivative.
SENSITIVITY_LISTS = {
    ("sensitivities",): "value",
    ("decay_sensitivities",): "value",
    ("yield_sensitivities",): "value",
    ("flux_sensitivities",): "value",
    ("voi", "top"): "sensitivity",
    ("isomer", "top_isomer_channels"): "sensitivity",
    ("design", "top_parameters"): "sensitivity",
}

# Ranked top-N tables: compared entry by entry after pairing by parameter, not by position.
RANKED = {("voi", "top"), ("isomer", "top_isomer_channels"), ("design", "top_parameters")}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def plan():
    """Every run id the record must hold: each problem's methods, then problem A's alternating timing runs."""
    ids = [f"{name}_{method}" for name in PROBLEMS for method in METHODS]
    for repeat in range(1, TIMING_REPEATS + 1):
        ids += [f"A_timing{repeat}_forward", f"A_timing{repeat}_adjoint"]
    return ids


def is_number(x):
    return isinstance(x, (int, float)) and not isinstance(x, bool)


# ---------------------------------------------------------------------------------------------------------- G2
def strip_timing(result):
    """A copy of the result without the keys STRIP_* name."""
    def clean(value):
        if isinstance(value, dict):
            return {k: clean(v) for k, v in value.items()
                    if k not in STRIP_KEYS and not k.endswith(STRIP_SUFFIX)}
        if isinstance(value, list):
            return [clean(v) for v in value]
        return value
    result = copy.deepcopy(result)
    for key in STRIP_TOP:
        result.pop(key, None)
    for step in result.get("steps", []):
        for key in STRIP_STEP_KEYS:
            step.pop(key, None)
    uncertainty = result.get("ledger", {}).get("uncertainty")
    if isinstance(uncertainty, dict):
        for key in STRIP_LEDGER_UNCERTAINTY:
            uncertainty.pop(key, None)
    return clean(result)


def first_difference(a, b, pointer=""):
    """The JSON pointer of the first difference between two documents, or None when they are equal. Numbers compare
    as values of one type only when both are int or both are float (the serializer's own distinction)."""
    if type(a) is not type(b):
        return pointer or "/"
    if isinstance(a, dict):
        for key in sorted(set(a) | set(b)):
            if key not in a or key not in b:
                return f"{pointer}/{key}"
            found = first_difference(a[key], b[key], f"{pointer}/{key}")
            if found is not None:
                return found
        return None
    if isinstance(a, list):
        if len(a) != len(b):
            return f"{pointer}/length"
        for index, (x, y) in enumerate(zip(a, b)):
            found = first_difference(x, y, f"{pointer}/{index}")
            if found is not None:
                return found
        return None
    return None if a == b else (pointer or "/")


def gate_g2(forward, adjoint):
    """(ok, first differing pointer or None) of the two results after the timing and band keys are removed."""
    pointer = first_difference(strip_timing(forward), strip_timing(adjoint))
    return pointer is None, pointer


# ------------------------------------------------------------------------------------------------- G3 and G4
def at_path(band, path):
    value = band
    for key in path:
        if not isinstance(value, dict) or key not in value:
            return None
        value = value[key]
    return value


def compare_sensitivity_lists(forward, adjoint):
    """(ok, worst ratio, message) over every list of SENSITIVITY_LISTS in a pair of response bands. The ratio of a
    list is max |s_adj - s_fwd| over max |s_fwd| (0 when both are all zero, inf when only the forward ones are)."""
    worst, lists = 0.0, 0
    for path, key in SENSITIVITY_LISTS.items():
        f, a = at_path(forward, path), at_path(adjoint, path)
        name = ".".join(path)
        if (f is None) != (a is None):
            return False, float("inf"), f"{name} is present in only one of the two bands"
        if f is None:
            continue
        if not isinstance(f, list) or not isinstance(a, list) or len(f) != len(a):
            return False, float("inf"), f"{name} differs in length"
        lists += 1
        if path in RANKED:
            # a ranked table may reorder entries whose shares tie to rounding: pair them by parameter instead
            order = {json.dumps(y.get("parameter"), sort_keys=True): y for y in a}
            paired = [order.get(json.dumps(x.get("parameter"), sort_keys=True)) for x in f]
            if any(y is None for y in paired):
                return False, float("inf"), f"{name} ranks a different set of parameters"
            a = paired
        for index, (x, y) in enumerate(zip(f, a)):
            if x.get("parameter") != y.get("parameter"):
                return False, float("inf"), f"{name}[{index}] names a different parameter"
            if not is_number(x.get(key)) or not is_number(y.get(key)):
                return False, float("inf"), f"{name}[{index}].{key} is not a number"
        s_fwd = [x[key] for x in f]
        scale = max((abs(v) for v in s_fwd), default=0.0)
        gap = max((abs(y[key] - x[key]) for x, y in zip(f, a)), default=0.0)
        ratio = 0.0 if gap == 0.0 else (gap / scale if scale > 0.0 else float("inf"))
        worst = max(worst, ratio)
        if ratio > SENSITIVITY_TOL:
            return False, worst, f"{name}: ratio {ratio:.3e} exceeds {SENSITIVITY_TOL:.0e}"
    return True, worst, f"{lists} lists"


def compare_band(forward, adjoint):
    """(ok, worst excess, message) over every number of a pair of response bands outside the sensitivity lists. A
    number's excess is its deviation over the larger of its two allowances (BAND_REL of the forward value, BAND_ABS
    of the nominal), so it passes at 1 or less."""
    nominal = abs(forward.get("nominal", 0.0)) if is_number(forward.get("nominal")) else 0.0
    skipped = set(SENSITIVITY_LISTS)
    state = {"worst": 0.0, "failure": None}

    def walk(f, a, path):
        if state["failure"] is not None or path in skipped:
            return
        pointer = "/" + "/".join(str(p) for p in path)
        if isinstance(f, dict) and isinstance(a, dict):
            if set(f) != set(a):
                state["failure"] = f"{pointer}: different keys"
                return
            for key in sorted(f):
                walk(f[key], a[key], path + (key,))
        elif isinstance(f, list) and isinstance(a, list):
            if len(f) != len(a):
                state["failure"] = f"{pointer}: different lengths"
                return
            for index, (x, y) in enumerate(zip(f, a)):
                walk(x, y, path + (index,))
        elif is_number(f) and is_number(a):
            if isinstance(f, int) and isinstance(a, int):
                if f != a:
                    state["failure"] = f"{pointer}: integers {f} and {a}"
                return
            gap = abs(a - f)
            allowance = max(BAND_REL * max(abs(f), 1e-300), BAND_ABS * nominal)
            excess = 0.0 if gap == 0.0 else (gap / allowance if allowance > 0.0 else float("inf"))
            state["worst"] = max(state["worst"], excess)
            if excess > 1.0:
                state["failure"] = f"{pointer}: {f!r} and {a!r}"
        elif type(f) is not type(a) or f != a:
            state["failure"] = f"{pointer}: {f!r} and {a!r}"

    walk(forward, adjoint, ())
    return state["failure"] is None, state["worst"], state["failure"] or "ok"


def bands(result):
    """{(step index, response): band} of a result; the steps without an uncertainty block have none."""
    found = {}
    for index, step in enumerate(result.get("steps", [])):
        block = step.get("uncertainty")
        if isinstance(block, dict):
            for response, band in block.get("responses", {}).items():
                found[(index, response)] = band
    return found


def below_floor(step, response):
    """Whether an activity response's nuclide sits below the step's CRAM numerical floor
    (`numerical_floor_atoms_per_g`, ACTINV's own mark of populations under the solve's roundoff): its sensitivities
    are then roundoff in either method, and G3 and G4 count it instead of comparing it. Heat responses never are."""
    name = response.removeprefix("activity:") if response.startswith("activity:") else None
    floor = step.get("numerical_floor_atoms_per_g")
    if name is None or not is_number(floor):
        return False
    atoms = sum(entry.get("atoms_per_g", 0.0) for entry in step.get("inventory", [])
                if entry.get("nuclide") == name)
    return atoms < floor


def gate_g3_g4(forward, adjoint):
    """G3 and G4 over every (step, response) band of a pair of results: ({G3 fields}, {G4 fields})."""
    f_bands, a_bands = bands(forward), bands(adjoint)
    g3 = {"pass": True, "worst_ratio": 0.0, "bands": len(f_bands), "below_floor": [], "first_failure": None}
    g4 = {"pass": True, "worst_excess": 0.0, "bands": len(f_bands), "first_failure": None}
    if not f_bands or set(f_bands) != set(a_bands) or len(forward["steps"]) != len(adjoint["steps"]):
        message = "no bands" if not f_bands else "the two results do not carry the same bands"
        g3.update({"pass": False, "first_failure": message})
        g4.update({"pass": False, "first_failure": message})
        return g3, g4
    for key in sorted(f_bands):
        label = f"step {key[0]} {key[1]}"
        if below_floor(forward["steps"][key[0]], key[1]):
            g3["below_floor"].append(label)
            continue
        ok, ratio, message = compare_sensitivity_lists(f_bands[key], a_bands[key])
        g3["worst_ratio"] = max(g3["worst_ratio"], ratio)
        if not ok and g3["pass"]:
            g3.update({"pass": False, "first_failure": f"{label}: {message}"})
        ok, excess, message = compare_band(f_bands[key], a_bands[key])
        g4["worst_excess"] = max(g4["worst_excess"], excess)
        if not ok and g4["pass"]:
            g4.update({"pass": False, "first_failure": f"{label}: {message}"})
    return g3, g4


# ---------------------------------------------------------------------------------------------------------- G5
def auto_rule(tangents, states, steps, responses):
    """The method `auto` takes: adjoint iff R*(S+1) < 2*T, R the listed responses or, when none are listed or
    activity:* is, the tracked states plus five; forward when there are no tangents."""
    if not tangents:
        return "forward"
    listed = bool(responses) and "activity:*" not in responses
    count = len(responses) if listed else states + 5
    return "adjoint" if count * (steps + 1) < 2 * tangents else "forward"


def ledger_method(result):
    """ledger.uncertainty.sensitivity_method of a result (None when absent)."""
    uncertainty = result.get("ledger", {}).get("uncertainty")
    return uncertainty.get("sensitivity_method") if isinstance(uncertainty, dict) else None


def gate_g5(name, spec, runs, results):
    """G5 for one problem. `runs` maps method to its record, `results` maps method to its parsed result."""
    out = {"pass": False, "problem": name}
    auto, forward = runs["auto"], runs["forward"]
    tangents, states = auto.get("tangents"), auto.get("tracked_states")
    if tangents is None or states is None:
        out["first_failure"] = "the auto run's trace or summary line was not read"
        return out
    if forward.get("tangents") != tangents or (
            "adjoint" in runs and runs["adjoint"].get("tangents") != tangents):
        out["first_failure"] = "the runs of the problem report different tangent counts"
        return out
    steps = len(spec["schedule"])
    responses = spec["uncertainty"].get("responses", [])
    expected = auto_rule(tangents, states, steps, responses)
    chosen = "adjoint" if ledger_method(results["auto"]) == "adjoint" else "forward"
    out.update({"tangents": tangents, "tracked_states": states, "steps": steps,
                "responses_listed": len(responses) if responses and "activity:*" not in responses else None,
                "expected": expected, "chosen": chosen})
    if ledger_method(results["auto"]) not in (None, "adjoint"):
        out["first_failure"] = f"the auto run's ledger names {ledger_method(results['auto'])!r}"
    elif chosen != expected:
        out["first_failure"] = f"auto took {chosen}, the rule says {expected}"
    elif ledger_method(results["forward"]) is not None:
        out["first_failure"] = "the forward run's ledger carries sensitivity_method"
    elif "adjoint" in results and ledger_method(results["adjoint"]) != "adjoint":
        out["first_failure"] = "the adjoint run's ledger does not say adjoint"
    elif chosen not in results:
        out["first_failure"] = f"no {chosen} run to compare the auto run with"
    else:
        pointer = first_difference(strip_timing(results["auto"]), strip_timing(results[chosen]))
        if pointer is not None:
            out["first_failure"] = f"the auto result differs from the {chosen} run's at {pointer}"
        else:
            out["pass"] = True
    return out


# ------------------------------------------------------------------------------------------------------ G6-G8
def gate_g6(timing, ratio):
    """Median forward wall over median adjoint wall of problem A's timing runs, against `ratio`."""
    forward = [r["wall_s"] for r in timing["forward"]]
    adjoint = [r["wall_s"] for r in timing["adjoint"]]
    if not forward or not adjoint:
        return {"pass": False, "first_failure": "no timing runs"}
    value = statistics.median(forward) / statistics.median(adjoint)
    out = {"median_forward_s": statistics.median(forward), "median_adjoint_s": statistics.median(adjoint),
           "ratio": value, "threshold": ratio}
    if ratio is None:
        return dict(out, **{"pass": False, "first_failure": "threshold not set"})
    return dict(out, **{"pass": value >= ratio,
                        "first_failure": None if value >= ratio else f"ratio {value:.3f} is below {ratio}"})


def gate_g7(timing):
    """The largest adjoint peak RSS of problem A's timing runs against MEMORY_RATIO times the smallest forward one."""
    forward = [r["peak_rss_kb"] for r in timing["forward"]]
    adjoint = [r["peak_rss_kb"] for r in timing["adjoint"]]
    if not forward or not adjoint:
        return {"pass": False, "first_failure": "no timing runs"}
    limit = MEMORY_RATIO * min(forward)
    ok = max(adjoint) <= limit
    return {"pass": ok, "max_adjoint_kb": max(adjoint), "min_forward_kb": min(forward), "limit_kb": limit,
            "ratio": max(adjoint) / min(forward) if min(forward) else None,
            "first_failure": None if ok else f"adjoint peak {max(adjoint)} KiB exceeds {limit:.0f} KiB"}


def gate_g8(runs):
    """Every run of the plan is present and exited 0."""
    missing = [i for i in plan() if i not in runs]
    failed = [i for i in plan() if i in runs and runs[i].get("exit") != 0]
    return {"pass": not missing and not failed, "runs": len(plan()), "missing": missing, "nonzero_exit": failed,
            "first_failure": (f"missing {missing[0]}" if missing else f"{failed[0]} exited nonzero" if failed else None)}


# -------------------------------------------------------------------------------------------------- evaluation
def evaluate(record, load_result, load_spec, ratio):
    """The verdict document for a record. `load_result(run)` and `load_spec(run)` return a run's parsed result and
    problem; they are called for one problem at a time so that only a pair of results is held."""
    runs = record["observe"]["runs"]
    g8 = gate_g8(runs)
    gates = {"G8": g8}
    observations = {}
    if g8["missing"]:
        return finish(gates, observations, runs, ratio)
    g2 = {"pass": True, "problems": {}, "first_failure": None}
    g3 = {"pass": True, "worst_ratio": 0.0, "problems": {}, "first_failure": None}
    g4 = {"pass": True, "worst_excess": 0.0, "problems": {}, "first_failure": None}
    g5 = {"pass": True, "problems": {}, "first_failure": None}
    for name in PROBLEMS:
        by_method = {m: runs[f"{name}_{m}"] for m in METHODS}
        if any(r.get("exit") != 0 or not r.get("result") for r in by_method.values()):
            continue
        spec = load_spec(by_method["auto"])
        results = {m: load_result(r) for m, r in by_method.items()}
        if "adjoint" in results:
            ok, pointer = gate_g2(results["forward"], results["adjoint"])
            g2["problems"][name] = {"pass": ok, "first_difference": pointer}
            if not ok and g2["pass"]:
                g2.update({"pass": False, "first_failure": f"{name}: {pointer}"})
            p3, p4 = gate_g3_g4(results["forward"], results["adjoint"])
            for gate, part, field in ((g3, p3, "worst_ratio"), (g4, p4, "worst_excess")):
                gate["problems"][name] = part
                gate[field] = max(gate[field], part[field])
                if not part["pass"] and gate["pass"]:
                    gate.update({"pass": False, "first_failure": f"{name}: {part['first_failure']}"})
        part = gate_g5(name, spec, by_method, results)
        g5["problems"][name] = part
        if not part["pass"] and g5["pass"]:
            g5.update({"pass": False, "first_failure": f"{name}: {part.get('first_failure')}"})
        observations[name] = {
            "tangents": part.get("tangents"), "tracked_states": part.get("tracked_states"),
            "steps": len(spec["schedule"]), "responses_listed": part.get("responses_listed"),
            "chosen": part.get("chosen"), "expected": part.get("expected"),
            "wall_s": {m: r["wall_s"] for m, r in by_method.items()},
            "peak_rss_kb": {m: r["peak_rss_kb"] for m, r in by_method.items()}}
        del results
    for gate in (g2, g3, g4, g5):
        if len(gate["problems"]) != len(PROBLEMS):
            gate.update({"pass": False, "first_failure": gate["first_failure"] or "a problem was not checked"})
    gates.update({"G2": g2, "G3": g3, "G4": g4, "G5": g5})
    timing = {m: [runs[f"A_timing{r}_{m}"] for r in range(1, TIMING_REPEATS + 1)] for m in ("forward", "adjoint")}
    observations["A_timing"] = {m: {"wall_s": [r["wall_s"] for r in rs], "peak_rss_kb": [r["peak_rss_kb"] for r in rs]}
                                for m, rs in timing.items()}
    gates["G6"], gates["G7"] = gate_g6(timing, ratio), gate_g7(timing)
    return finish(gates, observations, runs, ratio)


def finish(gates, observations, runs, ratio):
    required = ("G2", "G3", "G4", "G5", "G6", "G7", "G8")
    passed = all(gates.get(g, {}).get("pass") for g in required)
    return {"schema": SCHEMA, "verdict": "P201-PASS" if passed else "P201-FAIL",
            "gates": dict(sorted(gates.items())), "observations": observations}


# ----------------------------------------------------------------------------------------------------- driver
def load_record():
    if not RECORD.is_file():
        sys.exit(f"check_p201: no {RECORD.relative_to(ROOT)}: run the harness first")
    record = json.loads(RECORD.read_text())
    if record.get("schema") != RECORD_SCHEMA:
        sys.exit(f"check_p201: {RECORD.relative_to(ROOT)} is not {RECORD_SCHEMA}")
    return record


def read_file(path, digest, what):
    path = Path(path)
    if not path.is_file():
        sys.exit(f"check_p201: {what} {path} is missing")
    if sha256(path) != digest:
        sys.exit(f"check_p201: {what} {path} does not match the record's SHA-256")
    return json.loads(path.read_text())


def check():
    record = load_record()
    verdict = evaluate(record,
                       lambda run: read_file(run["result"], run["result_sha256"], "result"),
                       lambda run: read_file(run["spec"], run["spec_sha256"], "problem"),
                       RATIO)
    verdict["record_sha256"] = sha256(RECORD)
    return verdict


# --------------------------------------------------------------------------------------------------- selftest
def synthetic_band(scale=1.0):
    parameter = lambda i: {"library_row": i, "mt": 102}
    return {"nominal": 2.0, "unit": "Bq/g", "mf33_standard_uncertainty": 0.1 * scale, "covered_parameters": 3,
            "coverage": "complete", "normal_interval": [1.8, 2.2],
            "sensitivities": [{"parameter": parameter(i), "value": v * scale, "unit": "x"}
                              for i, v in enumerate([1.0, -2.0, 0.5])],
            "decay_sensitivities": [{"parameter": {"nuclide": "Mn56"}, "value": 3.0, "unit": "x"}],
            "voi": {"top": [{"parameter": parameter(1), "sensitivity": -2.0, "variance_share": 0.5}],
                    "total_propagated_variance": 0.01}}


def synthetic_result(method, ms=10.0, scale=1.0):
    uncertainty = {"method": "first-order", "responses": {"activity:Mn56": synthetic_band(scale)}}
    ledger = {"uncertainty": {"covered": 3}, "stages_ms": {"solve": ms}}
    if method == "adjoint":
        ledger["uncertainty"]["sensitivity_method"] = "adjoint"
        uncertainty["method"] = "first-order (adjoint)"
    return {"spec_title": "t", "mode": "coupled", "ms": ms, "ledger": ledger,
            "steps": [{"step": 0, "t_s": 1.0, "activity_Bq_per_g": {"Mn56": 2.0}, "uncertainty": uncertainty,
                       "elapsed": ms}]}


def synthetic_case(h_chooses="forward"):
    """(record, results by run id, specs by run id) of a passing set of runs."""
    runs, results, specs = {}, {}, {}
    for run_id in plan():
        name, method = run_id.split("_", 1)[0], run_id.rsplit("_", 1)[1]
        steps = 60 if name == "G" else 3
        spec = {"schedule": [{}] * steps, "uncertainty": {"responses": ["activity:*"] if name == "G" else ["a"] * 5}}
        chosen = "adjoint" if name != "G" else h_chooses
        actual = chosen if method == "auto" else method
        runs[run_id] = {"exit": 0, "result": run_id, "spec": run_id, "wall_s": 10.0 if actual == "forward" else 2.0,
                        "peak_rss_kb": 1000, "tangents": 100, "tracked_states": 10}
        results[run_id] = synthetic_result(actual, ms=runs[run_id]["wall_s"])
        specs[run_id] = spec
    return {"observe": {"runs": runs}}, results, specs


def run_case(record, results, specs, ratio=2.0):
    return evaluate(record, lambda run: results[run["result"]], lambda run: specs[run["spec"]], ratio)


def selftest():
    # strip_timing and G2
    forward, adjoint = synthetic_result("forward", ms=1.0), synthetic_result("adjoint", ms=9.0, scale=1.5)
    adjoint["ledger"]["extra_ms"] = 3.0
    assert strip_timing(forward) == strip_timing(adjoint)
    assert gate_g2(forward, adjoint) == (True, None)
    changed = copy.deepcopy(adjoint)
    changed["steps"][0]["activity_Bq_per_g"]["Mn56"] = 2.0000001
    assert gate_g2(forward, changed) == (False, "/steps/0/activity_Bq_per_g/Mn56")
    assert gate_g2(forward, dict(adjoint, extra=1))[0] is False
    assert first_difference({"a": [1, 2]}, {"a": [1, 2, 3]}) == "/a/length"
    assert first_difference({"a": 1}, {"a": 1.0}) == "/a", "an int and a float are different documents"
    # G3
    f, a = synthetic_band(), synthetic_band()
    assert compare_sensitivity_lists(f, a) == (True, 0.0, "3 lists")
    a["sensitivities"][1]["value"] = -2.0 * (1 + 5e-10)
    ok, ratio, _ = compare_sensitivity_lists(f, a)
    assert ok and 0.0 < ratio < SENSITIVITY_TOL
    a["sensitivities"][1]["value"] = -2.0 * (1 + 1e-6)
    assert compare_sensitivity_lists(f, a)[0] is False
    a = synthetic_band()
    a["sensitivities"].reverse()
    assert "different parameter" in compare_sensitivity_lists(f, a)[2]
    a = synthetic_band()
    del a["voi"]
    assert "only one" in compare_sensitivity_lists(f, a)[2]
    a = synthetic_band()
    a["decay_sensitivities"].append(a["decay_sensitivities"][0])
    assert "length" in compare_sensitivity_lists(f, a)[2]
    zero = {"sensitivities": [{"parameter": 1, "value": 0.0}]}
    assert compare_sensitivity_lists(zero, copy.deepcopy(zero))[:2] == (True, 0.0)
    assert compare_sensitivity_lists(zero, {"sensitivities": [{"parameter": 1, "value": 1e-30}]})[1] == float("inf")
    # G4
    f, a = synthetic_band(), synthetic_band()
    assert compare_band(f, a) == (True, 0.0, "ok")
    a["mf33_standard_uncertainty"] = 0.1 * (1 + 5e-9)
    ok, excess, _ = compare_band(f, a)
    assert ok and 0.0 < excess < 1.0
    a["mf33_standard_uncertainty"] = 0.1 * (1 + 1e-6)
    ok, excess, message = compare_band(f, a)
    assert not ok and excess > 1.0 and message.startswith("/mf33_standard_uncertainty")
    a = synthetic_band()
    a["normal_interval"][0] = 1.8 + 1e-13          # inside BAND_ABS of the nominal 2.0 and inside BAND_REL too
    assert compare_band(f, a)[0]
    f2 = synthetic_band()
    f2["mf33_standard_uncertainty"] = 1e-20        # tiny forward value: only the nominal-relative allowance saves it
    a = copy.deepcopy(f2)
    a["mf33_standard_uncertainty"] = 1e-20 + 1e-13
    assert compare_band(f2, a)[0]
    a["mf33_standard_uncertainty"] = 1e-20 + 1e-11
    assert not compare_band(f2, a)[0]
    a = synthetic_band()
    a["sensitivities"][0]["value"] = 99.0           # a G3 list: ignored by G4
    assert compare_band(f, a)[0]
    a["covered_parameters"] = 4
    assert "integers" in compare_band(f, a)[2]
    a = synthetic_band()
    a["coverage"] = "partial"
    assert "/coverage" in compare_band(f, a)[2]
    a = synthetic_band()
    del a["unit"]
    assert "different keys" in compare_band(f, a)[2]
    g3, g4 = gate_g3_g4(synthetic_result("forward"), synthetic_result("adjoint"))
    assert g3["pass"] and g4["pass"] and g3["bands"] == 1
    empty = {"steps": [{"step": 0}]}
    assert gate_g3_g4(empty, empty)[0]["pass"] is False
    other = synthetic_result("adjoint")
    other["steps"][0]["uncertainty"]["responses"]["activity:Co60"] = synthetic_band()
    assert gate_g3_g4(synthetic_result("forward"), other)[1]["pass"] is False
    # G5's rule
    assert auto_rule(100, 10, 3, ["a"] * 5) == "adjoint"            # 5*4 < 200
    assert auto_rule(100, 10, 3, ["a"] * 50) == "forward"           # 200 is not below 200 (50*4)
    assert auto_rule(100, 10, 3, ["a"] * 49) == "adjoint"
    assert auto_rule(100, 10, 3, []) == "adjoint"                   # (10+5)*4 = 60
    assert auto_rule(100, 10, 60, ["activity:*"]) == "forward"      # 15*61 = 915
    assert auto_rule(100, 10, 60, ["activity:*", "x"]) == "forward" # activity:* makes the list unlisted
    assert auto_rule(0, 10, 3, ["a"]) == "forward"
    # below_floor: an activity response under the step's numerical floor is counted, not compared
    step = {"numerical_floor_atoms_per_g": 1.0, "inventory": [{"nuclide": "Mn56", "atoms_per_g": 0.5},
                                                              {"nuclide": "Fe55", "atoms_per_g": 2.0}]}
    assert below_floor(step, "activity:Mn56") and not below_floor(step, "activity:Fe55")
    assert below_floor(step, "activity:Co60") and not below_floor(step, "heat.total")
    assert not below_floor({"inventory": []}, "activity:Mn56")
    # the whole verdict
    record, results, specs = synthetic_case()
    verdict = run_case(record, results, specs)
    assert verdict["verdict"] == "P201-PASS", json.dumps(verdict["gates"], indent=1)
    assert verdict["observations"]["G"]["chosen"] == "forward" and verdict["observations"]["A"]["chosen"] == "adjoint"
    assert verdict["gates"]["G6"]["ratio"] == 5.0 and verdict["gates"]["G7"]["ratio"] == 1.0
    assert run_case(record, results, specs, ratio=None)["gates"]["G6"]["first_failure"] == "threshold not set"
    assert run_case(record, results, specs, ratio=None)["verdict"] == "P201-FAIL"
    assert run_case(record, results, specs, ratio=6.0)["gates"]["G6"]["pass"] is False

    def broken(edit):
        r, res, sp = synthetic_case()
        edit(r, res, sp)
        return run_case(r, res, sp)

    v = broken(lambda r, res, sp: r["observe"]["runs"]["C_adjoint"].update(exit=1))
    assert not v["gates"]["G8"]["pass"] and v["verdict"] == "P201-FAIL"
    v = broken(lambda r, res, sp: r["observe"]["runs"].pop("E_auto"))
    assert v["gates"]["G8"]["missing"] == ["E_auto"] and v["verdict"] == "P201-FAIL"
    v = broken(lambda r, res, sp: res["B_adjoint"]["steps"][0]["activity_Bq_per_g"].update(Mn56=3.0))
    assert not v["gates"]["G2"]["pass"] and v["gates"]["G2"]["first_failure"].startswith("B: /steps/0/")
    v = broken(lambda r, res, sp: res["D_adjoint"]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]
               ["sensitivities"][0].update(value=1.001))
    assert not v["gates"]["G3"]["pass"] and v["gates"]["G3"]["problems"]["D"]["worst_ratio"] > 1e-4
    v = broken(lambda r, res, sp: res["F_adjoint"]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]
               .update(mf33_standard_uncertainty=0.11))
    assert not v["gates"]["G4"]["pass"] and v["gates"]["G4"]["first_failure"].startswith("F:")
    v = broken(lambda r, res, sp: res["E_auto"]["ledger"]["uncertainty"].pop("sensitivity_method"))
    assert not v["gates"]["G5"]["pass"] and "rule says adjoint" in v["gates"]["G5"]["first_failure"]
    v = broken(lambda r, res, sp: res["A_forward"]["ledger"]["uncertainty"].update(sensitivity_method="adjoint"))
    assert not v["gates"]["G5"]["pass"]
    v = broken(lambda r, res, sp: res["G_auto"]["steps"][0].update(t_s=2.0))
    assert not v["gates"]["G5"]["pass"] and "differs" in v["gates"]["G5"]["first_failure"]
    v = broken(lambda r, res, sp: r["observe"]["runs"]["A_auto"].update(tangents=7))
    assert "tangent counts" in v["gates"]["G5"]["first_failure"]
    v = broken(lambda r, res, sp: sp["A_auto"]["uncertainty"].update(responses=["a"] * 60))
    assert not v["gates"]["G5"]["pass"]
    v = broken(lambda r, res, sp: r["observe"]["runs"]["A_timing2_adjoint"].update(peak_rss_kb=1100))
    assert not v["gates"]["G7"]["pass"] and v["verdict"] == "P201-FAIL"
    v = broken(lambda r, res, sp: r["observe"]["runs"]["A_timing2_adjoint"].update(peak_rss_kb=1049))
    assert v["gates"]["G7"]["pass"]
    record, results, specs = synthetic_case(h_chooses="adjoint")      # H's auto run took adjoint against the rule
    assert not run_case(record, results, specs)["gates"]["G5"]["pass"]
    print("check_p201 selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-write", action="store_true", help="do not write the verdict; compare with the committed one")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    verdict = check()
    for gate, part in verdict["gates"].items():
        print(f"{gate}: {'pass' if part['pass'] else 'FAIL'}" + (f" ({part['first_failure']})" if part.get("first_failure") else ""))
    print(verdict["verdict"])
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.no_write:
        if VERDICT.is_file() and VERDICT.read_text() != text:
            print(f"check_p201: {VERDICT.relative_to(ROOT)} differs from the recomputed verdict", file=sys.stderr)
            return 1
    else:
        VERDICT.write_text(text)
        print(f"verdict -> {VERDICT.relative_to(ROOT)}")
    return 0 if verdict["verdict"] == "P201-PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
