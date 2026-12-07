#!/usr/bin/env python3
"""P202 Amendment A checker (protocols/ACTINV-P202_AMENDMENT_A.md). It reads results/p202a_record.json, the record of
P202's repair run, and writes results/p202a_verdict.json.

check_p202.py stays sealed and unedited; this checker imports it and uses its gates, tolerances, problem list, record
schema and reader. One thing differs, in G6:

  An activity band whose nuclide sits below the step's numerical floor (check_p201.below_floor) is counted and
  listed in G6, not compared: neither its numbers nor its counts. P201's G4, which P202's G6 names, did the same,
  and so does P202's own G5. Every other band is compared as check_p202 compares it.

The verdict is P202A-PASS or P202A-FAIL.

  python3 controls/check_p202a.py              check results/p202a_record.json, write results/p202a_verdict.json
  python3 controls/check_p202a.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p202a.py --selftest
"""
import argparse
import copy
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_p201 as p201  # noqa: E402  (sealed; imported, never edited)
import check_p201a as p201a  # noqa: E402  (sealed; imported, never edited)
import check_p202 as p202  # noqa: E402  (sealed; imported, never edited)

ROOT = p202.ROOT
RECORD = ROOT / "results" / "p202a_record.json"
VERDICT = ROOT / "results" / "p202a_verdict.json"
SCHEMA = "actinv-p202a-verdict-1"


def gate_adjoint(forward, adjoint):
    """G5 and G6 over one problem's forward and adjoint Results. G5 is check_p202's, line for line. G6 is
    check_p202's except that a band below the step's numerical floor is counted and listed, not compared."""
    g5 = {"pass": True, "worst_effect_ratio": 0.0, "bands": 0, "below_floor": [], "first_failure": None,
          "p201_list_ratio_worst": 0.0}
    g6 = {"pass": True, "worst_excess": 0.0, "bands": 0, "below_floor": [], "count_differences": 0,
          "first_failure": None}
    keys, f_steps = forward.band_keys(), forward.skeleton["steps"]
    if not keys or keys != adjoint.band_keys() or len(f_steps) != len(adjoint.skeleton["steps"]):
        message = "no bands" if not keys else "the two results do not carry the same bands"
        g5.update({"pass": False, "first_failure": message})
        g6.update({"pass": False, "first_failure": message})
        return g5, g6
    for key in sorted(keys):
        label = f"step {key[0]} {key[1]}"
        g5["bands"] += 1
        g6["bands"] += 1
        f_band, a_band = forward.band(key), adjoint.band(key)
        if p201.below_floor(f_steps[key[0]], key[1]):
            g5["below_floor"].append(label)
            g6["below_floor"].append(label)
            continue
        ok, ratio, message = p202.compare_effects(f_band, a_band)
        g5["worst_effect_ratio"] = max(g5["worst_effect_ratio"], ratio)
        if not ok and g5["pass"]:
            g5.update({"pass": False, "first_failure": f"{label}: {message}"})
        g5["p201_list_ratio_worst"] = max(g5["p201_list_ratio_worst"],
                                          p201.compare_sensitivity_lists(f_band, a_band)[1])
        ok, excess, message = p201.compare_band(p202.without_counts(f_band), p202.without_counts(a_band))
        g6["worst_excess"] = max(g6["worst_excess"], excess)
        if not ok and g6["pass"]:
            g6.update({"pass": False, "first_failure": f"{label}: {message}"})
        if p202.reported_counts(f_band) != p202.reported_counts(a_band):
            g6["count_differences"] += 1
            why = p202.straddlers_explain(f_band, a_band)
            if why is not None and g6["pass"]:
                g6.update({"pass": False, "first_failure": f"{label}: {why}"})
    return g5, g6


def evaluate(record, open_result, load_spec, ratio=p202.RATIO):
    """check_p202.evaluate with this G6. check_p202 looks gate_adjoint up as a module global at call time, so the
    replacement holds for this call only and is undone afterwards."""
    sealed = p202.gate_adjoint
    p202.gate_adjoint = gate_adjoint
    try:
        verdict = p202.evaluate(record, open_result, load_spec, ratio)
    finally:
        p202.gate_adjoint = sealed
    verdict["schema"] = SCHEMA
    verdict["verdict"] = "P202A-PASS" if verdict["verdict"] == "P202-PASS" else "P202A-FAIL"
    return verdict


def load_record():
    if not RECORD.is_file():
        sys.exit(f"check_p202a: no {RECORD.relative_to(ROOT)}: run P202's harness and move its record there")
    record = json.loads(RECORD.read_text())
    if record.get("schema") != p202.RECORD_SCHEMA:
        sys.exit(f"check_p202a: {RECORD.relative_to(ROOT)} is not {p202.RECORD_SCHEMA}")
    return record


def check():
    record = load_record()
    verdict = evaluate(record,
                       lambda run: p201a.open_checked(run["result"], run["result_sha256"], "result"),
                       lambda run: p201.read_file(run["spec"], run["spec_sha256"], "problem"))
    verdict["record_sha256"] = p201.sha256(RECORD)
    return verdict


# --------------------------------------------------------------------------------------------------- selftest
def run_case(directory, record, results, specs, ratio=2.0):
    sub = Path(tempfile.mkdtemp(dir=directory))
    files = p201a.written(sub, results)
    return evaluate(record, lambda run: files[run["result"]], lambda run: specs[run["spec"]], ratio)


def selftest():
    # check_p202's own selftest, unchanged, while it runs: its synthetic bands sit above the floor.
    sealed = p202.gate_adjoint
    p202.gate_adjoint = gate_adjoint
    try:
        p202.selftest()
    finally:
        p202.gate_adjoint = sealed
    assert p202.gate_adjoint is sealed

    band_of = lambda res, run_id: res[run_id]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]  # noqa

    def below_floor_case(directory, floor):
        """The adjoint's band differs from the forward's in a number (1e-6 relative) and in a count whose parameter's
        effect is far above the straddle allowance; the step's floor is `floor`."""
        record, results, specs = p202.synthetic_case()
        for run_id in results:
            results[run_id]["steps"][0]["numerical_floor_atoms_per_g"] = floor
        for name in p202.PROBLEMS:
            band = band_of(results, f"{name}_adjoint")
            band["mf33_standard_uncertainty"] *= 1.0 + 1e-6
            band["covered_parameters"] += 1
        return run_case(directory, record, results, specs)

    with tempfile.TemporaryDirectory() as directory:
        record, results, specs = p202.synthetic_case()
        verdict = run_case(directory, record, results, specs)
        assert verdict["verdict"] == "P202A-PASS" and verdict["schema"] == SCHEMA, verdict["verdict"]
        assert verdict["gates"]["G6"]["problems"]["A"]["below_floor"] == []
        # Above the floor (Mn56 holds 5 atoms/g, the floor 1e-20) the differences fail G6, as in check_p202.
        v = below_floor_case(directory, 1e-20)
        assert not v["gates"]["G6"]["pass"] and v["verdict"] == "P202A-FAIL"
        assert "mf33_standard_uncertainty" in v["gates"]["G6"]["first_failure"], v["gates"]["G6"]["first_failure"]
        # Below it (floor 1e3 atoms/g) the band is listed, not compared: G6 passes, and so does G5.
        v = below_floor_case(directory, 1e3)
        assert v["gates"]["G6"]["pass"], v["gates"]["G6"]["first_failure"]
        assert v["gates"]["G6"]["problems"]["A"]["below_floor"] == ["step 0 activity:Mn56"]
        assert v["gates"]["G6"]["problems"]["A"]["count_differences"] == 0
        assert v["gates"]["G5"]["pass"] and v["gates"]["G5"]["problems"]["A"]["below_floor"]
        # check_p202 itself fails the same below-floor case: the amendment is the only difference.
        record, results, specs = p202.synthetic_case()
        for run_id in results:
            results[run_id]["steps"][0]["numerical_floor_atoms_per_g"] = 1e3
        band_of(results, "A_adjoint")["mf33_standard_uncertainty"] *= 1.0 + 1e-6
        sub = Path(tempfile.mkdtemp(dir=directory))
        files = p201a.written(sub, results)
        sealed_verdict = p202.evaluate(record, lambda run: files[run["result"]], lambda run: specs[run["spec"]], 2.0)
        assert not sealed_verdict["gates"]["G6"]["pass"]
        # Other gates still bind below the floor: G1 compares the baseline and candidate forward bands.
        record, results, specs = p202.synthetic_case()
        for run_id in results:
            results[run_id]["steps"][0]["numerical_floor_atoms_per_g"] = 1e3
        band_of(results, "C_forward")["mf33_standard_uncertainty"] = 0.6
        v = run_case(directory, record, results, specs)
        assert not v["gates"]["G1"]["pass"] and v["gates"]["G6"]["pass"]
    assert copy.deepcopy(SCHEMA) == "actinv-p202a-verdict-1"
    print("check_p202a selftest: PASS")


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
            print(f"check_p202a: {VERDICT.relative_to(ROOT)} differs from the recomputed verdict", file=sys.stderr)
            return 1
    else:
        VERDICT.write_text(text)
        print(f"verdict -> {VERDICT.relative_to(ROOT)}")
    return 0 if verdict["verdict"] == "P202A-PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
