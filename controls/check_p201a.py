#!/usr/bin/env python3
"""P201 Amendment A checker (protocols/ACTINV-P201_AMENDMENT_A.md). The gates are check_p201.py's, imported
unchanged; only the way a result is read differs.

check_p201.py parses each result whole and holds a problem's three results at once. Problem B lists no responses,
so every tracked state gets a band. Each of its results is 4.3 GB of JSON, too large to parse in the 6 GB scope.
Here a result is read line by line instead. Every band (steps[i].uncertainty.responses[name]) is cut out and
replaced by null, which leaves a small skeleton, and its byte range in the file is kept. G2 and G5 compare
skeletons: check_p201's strip_timing drops steps[*].uncertainty before comparing, so this is the same comparison.
G3 and G4 load one forward/adjoint pair of bands at a time and run check_p201's compare functions on it, in
check_p201's order.

The cut relies on ACTINV's pretty-printed layout (serde_json, two-space indent). It is checked, not assumed:
- the skeleton must parse;
- every band must parse as an object;
- each step's responses must hold exactly the cut names, each with the value null;
- no band may be cut outside steps[*].uncertainty.responses.
A layout the reader does not know therefore stops the check. It never skips a band.

  python3 controls/check_p201a.py              check results/p201a_record.json, write results/p201a_verdict.json
  python3 controls/check_p201a.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p201a.py --selftest
"""
import argparse
import copy
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_p201 as base  # noqa: E402  (sealed; imported, never edited)

ROOT = base.ROOT
RECORD = ROOT / "results" / "p201a_record.json"
VERDICT = ROOT / "results" / "p201a_verdict.json"
SCHEMA = "actinv-p201a-verdict-1"

STEPS_OPEN = b'  "steps": ['
STEP_OPEN = b"    {"
UNCERTAINTY_OPEN = b'      "uncertainty": {'
RESPONSES_OPEN = b'        "responses": {'
BAND_INDENT = b" " * 10


class Result:
    """A result file read as a skeleton plus the byte range of every band."""

    def __init__(self, path):
        self.path = Path(path)
        self.spans = {}                       # (step index, response) -> (start, end) in the file
        pieces, offset, step = [], 0, -1
        in_steps = in_uncertainty = in_responses = False
        band, band_start = None, 0
        with open(self.path, "rb") as f:
            for line in f:
                body = line.rstrip(b"\n")
                if band is not None:
                    if body in (BAND_INDENT + b"}", BAND_INDENT + b"},"):
                        end = offset + len(BAND_INDENT) + 1
                        self.spans[(step, band)] = (band_start, end)
                        pieces.append(b"null" + (b"," if body.endswith(b",") else b"") + b"\n")
                        band = None
                    offset += len(line)
                    continue
                if body == STEPS_OPEN:
                    in_steps = True
                elif in_steps and body in (b"  ]", b"  ],"):
                    in_steps = False
                elif in_steps and body == STEP_OPEN:
                    step += 1
                elif in_steps and body == UNCERTAINTY_OPEN:
                    in_uncertainty = True
                elif in_uncertainty and body in (b"      }", b"      },"):
                    in_uncertainty = in_responses = False
                elif in_uncertainty and body == RESPONSES_OPEN:
                    in_responses = True
                elif in_responses and body in (b"        }", b"        },"):
                    in_responses = False
                elif (in_responses and body.startswith(BAND_INDENT + b'"') and body.endswith(b": {")
                      and not body.startswith(BAND_INDENT + b' ')):
                    band = json.loads(body[len(BAND_INDENT):-3])
                    if (step, band) in self.spans:
                        sys.exit(f"check_p201a: {self.path}: band {band!r} of step {step} appears twice")
                    band_start = offset + len(body) - 1
                    pieces.append(body[:-1])           # keep `"name": `, the value becomes null
                    offset += len(line)
                    continue
                pieces.append(line)
                offset += len(line)
        if band is not None:
            sys.exit(f"check_p201a: {self.path}: the file ends inside band {band!r}")
        try:
            self.skeleton = json.loads(b"".join(pieces))
        except ValueError as error:
            sys.exit(f"check_p201a: {self.path}: the skeleton does not parse ({error})")
        self._validate()

    def _validate(self):
        steps = self.skeleton.get("steps")
        if not isinstance(steps, list):
            sys.exit(f"check_p201a: {self.path}: no steps list")
        seen = set()
        for index, step in enumerate(steps):
            block = step.get("uncertainty") if isinstance(step, dict) else None
            responses = block.get("responses") if isinstance(block, dict) else None
            if responses is None:
                continue
            if not isinstance(responses, dict):
                sys.exit(f"check_p201a: {self.path}: step {index}'s responses is not an object")
            for name, value in responses.items():
                if value is not None or (index, name) not in self.spans:
                    sys.exit(f"check_p201a: {self.path}: step {index} band {name!r} was not cut out")
                seen.add((index, name))
        if seen != set(self.spans):
            sys.exit(f"check_p201a: {self.path}: a band was cut outside steps[*].uncertainty.responses")

    def band_keys(self):
        return set(self.spans)

    def band(self, key):
        start, end = self.spans[key]
        with open(self.path, "rb") as f:
            f.seek(start)
            value = json.loads(f.read(end - start))
        if not isinstance(value, dict):
            sys.exit(f"check_p201a: {self.path}: band {key} is not an object")
        return value


def gate_g3_g4(forward, adjoint):
    """check_p201.gate_g3_g4 over two Results, holding one pair of bands at a time."""
    f_keys, a_keys = forward.band_keys(), adjoint.band_keys()
    f_steps, a_steps = forward.skeleton["steps"], adjoint.skeleton["steps"]
    g3 = {"pass": True, "worst_ratio": 0.0, "bands": len(f_keys), "below_floor": [], "first_failure": None}
    g4 = {"pass": True, "worst_excess": 0.0, "bands": len(f_keys), "first_failure": None}
    if not f_keys or f_keys != a_keys or len(f_steps) != len(a_steps):
        message = "no bands" if not f_keys else "the two results do not carry the same bands"
        g3.update({"pass": False, "first_failure": message})
        g4.update({"pass": False, "first_failure": message})
        return g3, g4
    for key in sorted(f_keys):
        label = f"step {key[0]} {key[1]}"
        if base.below_floor(f_steps[key[0]], key[1]):
            g3["below_floor"].append(label)
            continue
        f_band, a_band = forward.band(key), adjoint.band(key)
        ok, ratio, message = base.compare_sensitivity_lists(f_band, a_band)
        g3["worst_ratio"] = max(g3["worst_ratio"], ratio)
        if not ok and g3["pass"]:
            g3.update({"pass": False, "first_failure": f"{label}: {message}"})
        ok, excess, message = base.compare_band(f_band, a_band)
        g4["worst_excess"] = max(g4["worst_excess"], excess)
        if not ok and g4["pass"]:
            g4.update({"pass": False, "first_failure": f"{label}: {message}"})
    return g3, g4


def evaluate(record, open_result, load_spec, ratio):
    """check_p201.evaluate with Results in place of parsed results: the same gates, fields and order."""
    runs = record["observe"]["runs"]
    g8 = base.gate_g8(runs)
    gates = {"G8": g8}
    observations = {}
    if g8["missing"]:
        return finish(gates, observations, runs, ratio)
    g2 = {"pass": True, "problems": {}, "first_failure": None}
    g3 = {"pass": True, "worst_ratio": 0.0, "problems": {}, "first_failure": None}
    g4 = {"pass": True, "worst_excess": 0.0, "problems": {}, "first_failure": None}
    g5 = {"pass": True, "problems": {}, "first_failure": None}
    for name in base.PROBLEMS:
        by_method = {m: runs[f"{name}_{m}"] for m in base.METHODS}
        if any(r.get("exit") != 0 or not r.get("result") for r in by_method.values()):
            continue
        spec = load_spec(by_method["auto"])
        results = {m: open_result(r) for m, r in by_method.items()}
        skeletons = {m: r.skeleton for m, r in results.items()}
        if "adjoint" in results:
            ok, pointer = base.gate_g2(skeletons["forward"], skeletons["adjoint"])
            g2["problems"][name] = {"pass": ok, "first_difference": pointer}
            if not ok and g2["pass"]:
                g2.update({"pass": False, "first_failure": f"{name}: {pointer}"})
            p3, p4 = gate_g3_g4(results["forward"], results["adjoint"])
            for gate, part, field in ((g3, p3, "worst_ratio"), (g4, p4, "worst_excess")):
                gate["problems"][name] = part
                gate[field] = max(gate[field], part[field])
                if not part["pass"] and gate["pass"]:
                    gate.update({"pass": False, "first_failure": f"{name}: {part['first_failure']}"})
        part = base.gate_g5(name, spec, by_method, skeletons)
        g5["problems"][name] = part
        if not part["pass"] and g5["pass"]:
            g5.update({"pass": False, "first_failure": f"{name}: {part.get('first_failure')}"})
        observations[name] = {
            "tangents": part.get("tangents"), "tracked_states": part.get("tracked_states"),
            "steps": len(spec["schedule"]), "responses_listed": part.get("responses_listed"),
            "chosen": part.get("chosen"), "expected": part.get("expected"),
            "wall_s": {m: r["wall_s"] for m, r in by_method.items()},
            "peak_rss_kb": {m: r["peak_rss_kb"] for m, r in by_method.items()}}
        del results, skeletons
    for gate in (g2, g3, g4, g5):
        if len(gate["problems"]) != len(base.PROBLEMS):
            gate.update({"pass": False, "first_failure": gate["first_failure"] or "a problem was not checked"})
    gates.update({"G2": g2, "G3": g3, "G4": g4, "G5": g5})
    timing = {m: [runs[f"A_timing{r}_{m}"] for r in range(1, base.TIMING_REPEATS + 1)]
              for m in ("forward", "adjoint")}
    observations["A_timing"] = {m: {"wall_s": [r["wall_s"] for r in rs], "peak_rss_kb": [r["peak_rss_kb"] for r in rs]}
                                for m, rs in timing.items()}
    gates["G6"], gates["G7"] = base.gate_g6(timing, ratio), base.gate_g7(timing)
    return finish(gates, observations, runs, ratio)


def finish(gates, observations, runs, ratio):
    verdict = base.finish(gates, observations, runs, ratio)
    verdict["schema"] = SCHEMA
    verdict["verdict"] = verdict["verdict"].replace("P201-", "P201A-")
    return verdict


# ----------------------------------------------------------------------------------------------------- driver
def load_record():
    if not RECORD.is_file():
        sys.exit(f"check_p201a: no {RECORD.relative_to(ROOT)}: run the harness and move its record there")
    record = json.loads(RECORD.read_text())
    if record.get("schema") != base.RECORD_SCHEMA:
        sys.exit(f"check_p201a: {RECORD.relative_to(ROOT)} is not {base.RECORD_SCHEMA}")
    return record


def open_checked(path, digest, what):
    path = Path(path)
    if not path.is_file():
        sys.exit(f"check_p201a: {what} {path} is missing")
    if base.sha256(path) != digest:
        sys.exit(f"check_p201a: {what} {path} does not match the record's SHA-256")
    return Result(path)


def check():
    record = load_record()
    verdict = evaluate(record,
                       lambda run: open_checked(run["result"], run["result_sha256"], "result"),
                       lambda run: base.read_file(run["spec"], run["spec_sha256"], "problem"),
                       base.RATIO)
    verdict["record_sha256"] = base.sha256(RECORD)
    return verdict


# --------------------------------------------------------------------------------------------------- selftest
def written(directory, results):
    """Each synthetic result written as ACTINV writes it (two-space pretty JSON); run id -> Result."""
    out = {}
    for run_id, result in results.items():
        path = Path(directory) / f"{run_id}.json"
        path.write_text(json.dumps(result, indent=2) + "\n")
        out[run_id] = Result(path)
    return out


def same_gates(a, b):
    """Two verdicts agree on every gate and observation (the verdict label and schema aside)."""
    return a["gates"] == b["gates"] and a["observations"] == b["observations"]


def selftest():
    with tempfile.TemporaryDirectory() as directory:
        # The reader: a round trip gives back the parsed document, band for band.
        doc = base.synthetic_result("forward")
        doc["steps"].append(copy.deepcopy(doc["steps"][0]))
        doc["steps"][1]["uncertainty"]["responses"]["heat.total"] = base.synthetic_band(2.0)
        doc["steps"].append({"step": 2, "t_s": 3.0})                       # a step without a band block
        path = Path(directory) / "doc.json"
        path.write_text(json.dumps(doc, indent=2) + "\n")
        r = Result(path)
        assert r.band_keys() == {(0, "activity:Mn56"), (1, "activity:Mn56"), (1, "heat.total")}
        rebuilt = copy.deepcopy(r.skeleton)
        for (i, name) in r.band_keys():
            rebuilt["steps"][i]["uncertainty"]["responses"][name] = r.band((i, name))
        assert rebuilt == doc
        assert base.strip_timing(r.skeleton) == base.strip_timing(doc), "G2 and G5 see the same document"

        # A band the reader cannot cut stops the check: here one written on a single line.
        compact = json.dumps(doc, indent=2).replace(
            json.dumps(doc["steps"][1]["uncertainty"]["responses"]["heat.total"], indent=2).replace("\n", "\n          "),
            json.dumps(doc["steps"][1]["uncertainty"]["responses"]["heat.total"]))
        assert compact != json.dumps(doc, indent=2)
        bad = Path(directory) / "compact.json"
        bad.write_text(compact + "\n")
        try:
            Result(bad)
        except SystemExit as stop:
            assert "was not cut out" in str(stop), stop
        else:
            raise AssertionError("a band on one line was not refused")
        # A response-shaped object outside steps[*].uncertainty.responses is never cut.
        odd = dict(doc, ledger={"uncertainty": {"responses": {"activity:Mn56": {"a": 1}}}})
        path = Path(directory) / "odd.json"
        path.write_text(json.dumps(odd, indent=2) + "\n")
        assert Result(path).skeleton["ledger"] == odd["ledger"]

        # The whole verdict agrees with check_p201's on the same documents: passing, and each way of failing.
        def both(edit=None, ratio=2.0):
            record, results, specs = base.synthetic_case()
            if edit:
                edit(record, results, specs)
            expected = base.run_case(record, results, specs, ratio)
            sub = Path(tempfile.mkdtemp(dir=directory))
            files = written(sub, results)
            actual = evaluate(record, lambda run: files[run["result"]], lambda run: specs[run["spec"]], ratio)
            assert same_gates(expected, actual), (json.dumps(expected["gates"])[:400], json.dumps(actual["gates"])[:400])
            assert actual["verdict"] == expected["verdict"].replace("P201-", "P201A-")
            assert actual["schema"] == SCHEMA
            return actual

        assert both()["verdict"] == "P201A-PASS"
        assert both(ratio=6.0)["verdict"] == "P201A-FAIL"
        assert not both(lambda r, res, sp: res["B_adjoint"]["steps"][0]["activity_Bq_per_g"].update(Mn56=3.0))[
            "gates"]["G2"]["pass"]
        v = both(lambda r, res, sp: res["D_adjoint"]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]
                 ["sensitivities"][0].update(value=1.001))
        assert not v["gates"]["G3"]["pass"]
        v = both(lambda r, res, sp: res["F_adjoint"]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]
                 .update(mf33_standard_uncertainty=0.11))
        assert not v["gates"]["G4"]["pass"]
        v = both(lambda r, res, sp: res["C_adjoint"]["steps"][0]["uncertainty"]["responses"].update(
            {"activity:Co60": base.synthetic_band()}))
        assert not v["gates"]["G3"]["pass"] and "same bands" in v["gates"]["G3"]["first_failure"]
        v = both(lambda r, res, sp: res["G_auto"]["steps"][0].update(t_s=2.0))
        assert not v["gates"]["G5"]["pass"]
        v = both(lambda r, res, sp: res["E_auto"]["ledger"]["uncertainty"].pop("sensitivity_method"))
        assert not v["gates"]["G5"]["pass"]
        v = both(lambda r, res, sp: r["observe"]["runs"]["C_adjoint"].update(exit=1))
        assert not v["gates"]["G8"]["pass"]

        def floor(r, res, sp):
            for run_id in ("A_forward", "A_adjoint", "A_auto"):
                step = res[run_id]["steps"][0]
                step.update(numerical_floor_atoms_per_g=1.0, inventory=[{"nuclide": "Mn56", "atoms_per_g": 0.5}])
            res["A_adjoint"]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]["sensitivities"][0]["value"] = 9.0
        v = both(floor)
        assert v["gates"]["G3"]["pass"] and v["gates"]["G3"]["problems"]["A"]["below_floor"] == ["step 0 activity:Mn56"]
    print("check_p201a selftest: PASS")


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
        print(f"{gate}: {'pass' if part['pass'] else 'FAIL'}"
              + (f" ({part['first_failure']})" if part.get("first_failure") else ""))
    print(verdict["verdict"])
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.no_write:
        if VERDICT.is_file() and VERDICT.read_text() != text:
            print(f"check_p201a: {VERDICT.relative_to(ROOT)} differs from the recomputed verdict", file=sys.stderr)
            return 1
    else:
        VERDICT.write_text(text)
        print(f"verdict -> {VERDICT.relative_to(ROOT)}")
    return 0 if verdict["verdict"] == "P201A-PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
