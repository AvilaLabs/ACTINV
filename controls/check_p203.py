#!/usr/bin/env python3
"""P203 checker (protocols/ACTINV-P203_PROTOCOL.md). It reads results/p203_record.json, written by
controls/p203_geometry.py, and writes results/p203_verdict.json.

It uses check_p178's row rules unchanged (used row, material, control shift) on the scored arm P, whose rates take
the place of P178's mixture rates.

  G0  The SHA-256s of the protocol, the harness and this checker are in protocols/protocol_hash.txt.
  G1  Inputs. The record was assembled by the sealed harness from four model documents, none a rehearsal, each from a
      clean tree at the registration commit, all with one binary, the pinned library and the harness's constants.
      P178's record is the one committed. Control: for every scored P178 row, the library's unscaled fold equals
      P178's R_actinv to 1e-12 relative.
  G2  Runs. Every region of every model has both arms. Arm P's ledger reports the background and arm G's does not.
      Every row P178 scored is scored by both arms.
  The outcome, on arm P's used rows (check_p178.is_used with arm P in place of the mixture):
    QUALIFIED     the controls hold and no capture row is material in r_P, where at least one is material in r;
    IMPROVES      the controls hold, fewer capture rows are material in r_P than in r, and in every model the
                  largest |r_P| over capture rows is at most the largest |r|;
    NOT IMPROVED  otherwise.
  The controls hold when every used control row has |r_P - r| <= 0.01 and none is material in r_P but not in r.

The verdict is P203-PASS when G0-G2 hold (G3, CI green on the evidence commit, is recorded in the ledger), whatever
the outcome; the outcome decides which sentence, if any, may be used.

  python3 controls/check_p203.py              check, write results/p203_verdict.json
  python3 controls/check_p203.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p203.py --selftest
"""
import argparse
import copy
import hashlib
import json
import math
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import p203_geometry as harness  # noqa: E402  (imports p178_ce_rates first, which installs P178's tables)
import check_p178 as rules  # noqa: E402
import p173_ce_rates as p173  # noqa: E402

RECORD = ROOT / "results" / "p203_record.json"
VERDICT = ROOT / "results" / "p203_verdict.json"
PROTOCOL = ROOT / "protocols" / "ACTINV-P203_PROTOCOL.md"
HASHES = ROOT / "protocols" / "protocol_hash.txt"
SCHEMA = "actinv-p203-verdict-1"
CONTROL_TOL = 1e-12
CAPTURE_MT = rules.CAPTURE_MT


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def registration_commit():
    out = subprocess.run(["git", "log", "--diff-filter=A", "--format=%H", "--", str(PROTOCOL.relative_to(ROOT))],
                         capture_output=True, text=True, cwd=ROOT).stdout.split()
    return out[-1] if out else None


# --------------------------------------------------------------------------------------------------------- gates
def gate_g0():
    sealed = {}
    for line in HASHES.read_text().splitlines():
        parts = line.split()
        if len(parts) == 2:
            sealed[parts[1]] = parts[0]
    files = [PROTOCOL, ROOT / "controls" / "p203_geometry.py", ROOT / "controls" / "check_p203.py"]
    missing = [str(f.relative_to(ROOT)) for f in files if sealed.get(str(f.relative_to(ROOT))) != sha256(f)]
    return {"pass": not missing, "first_failure": f"not sealed: {missing}" if missing else None}


def gate_g1(record, registration, p178_sha, harness_sha, constants):
    failures = []
    if record.get("schema") != harness.SCHEMA:
        failures.append("record schema")
    if record.get("harness_sha256") != harness_sha:
        failures.append("the record was not assembled by the sealed harness")
    if record.get("p178_record_sha256") != p178_sha:
        failures.append("P178's record differs from the committed one")
    models = record.get("models", {})
    if sorted(models) != sorted(harness.p178.MODEL_ORDER):
        failures.append(f"models {sorted(models)}")
    binaries = {d.get("actinv_bin_sha256") for d in models.values()}
    if len(binaries) != 1:
        failures.append("more than one binary")
    for name, d in sorted(models.items()):
        if d.get("rehearsal") or not d.get("clean_tree") or d.get("git_head") != registration:
            failures.append(f"{name}: not a clean run at the registration commit")
        if d.get("library_sha256") != harness.LIBRARY_SHA256 or d.get("constants_sha256") != constants:
            failures.append(f"{name}: library or constants differ")
    worst = 0.0
    for c in record.get("control", []):
        if not (isinstance(c.get("R_infinite_dilution"), float) and c["R_actinv_p178"] > 0):
            failures.append(f"control {c.get('region')} {c.get('reaction')}: no rate")
            continue
        worst = max(worst, abs(c["R_infinite_dilution"] / c["R_actinv_p178"] - 1.0))
    if not record.get("control") or worst > CONTROL_TOL:
        failures.append(f"control: worst relative difference {worst:.3g} > {CONTROL_TOL}")
    return {"pass": not failures, "control_rows": len(record.get("control", [])), "control_worst": worst,
            "first_failure": failures[0] if failures else None, "failures": failures[:20]}


def gate_g2(record):
    failures = []
    for model, regions in sorted(record.get("geometry", {}).items()):
        for region, arms in sorted(regions.items()):
            if sorted(arms) != sorted(harness.ARMS):
                failures.append(f"{region}: arms {sorted(arms)}")
                continue
            if arms["P"].get("background_per_cm") is None or arms["G"].get("background_per_cm") is not None:
                failures.append(f"{region}: the background is not reported as each arm asks")
    for arm, rows in record.get("arms", {}).items():
        for row in rows:
            if row["status"] == "scored" and row["arm_status"] != "scored":
                failures.append(f"{arm} {row['region']} {row['reaction']}: {row['arm_reason']}")
    if sorted(record.get("arms", {})) != sorted(harness.ARMS):
        failures.append("arms missing from the record")
    return {"pass": not failures, "first_failure": failures[0] if failures else None, "failures": failures[:20]}


# ------------------------------------------------------------------------------------------------------- outcome
def as_p178(row):
    """A P203 row in check_p178's shape, arm P in the mixture's place."""
    return {**row, "r_mix": row["r_arm"], "se_r_mix": row["se_r_arm"], "mixture_status": row["arm_status"]}


def outcome(rows):
    used = [as_p178(r) for r in rows if rules.is_used(as_p178(r))]
    capture = [r for r in used if r["mt"] == CAPTURE_MT]
    controls = [r for r in used if r["mt"] != CAPTURE_MT]
    mat_r = [r for r in capture if rules.is_material(r, "r")]
    mat_p = [r for r in capture if rules.is_material(r, "r_mix")]
    failed = [{"region": r["region"], "reaction": r["reaction"], "shift": r["r_mix"] - r["r"]} for r in controls
              if abs(r["r_mix"] - r["r"]) > rules.CONTROL_SHIFT
              or (rules.is_material(r, "r_mix") and not rules.is_material(r, "r"))]
    by_model = {}
    for r in capture:
        m = by_model.setdefault(r["model"], {"max_abs_r": 0.0, "max_abs_r_P": 0.0})
        m["max_abs_r"] = max(m["max_abs_r"], abs(r["r"]))
        m["max_abs_r_P"] = max(m["max_abs_r_P"], abs(r["r_mix"]))
    no_worse = bool(by_model) and all(m["max_abs_r_P"] <= m["max_abs_r"] for m in by_model.values())
    if failed:
        result = "NOT IMPROVED"
    elif mat_r and not mat_p:
        result = "QUALIFIED"
    elif len(mat_p) < len(mat_r) and no_worse:
        result = "IMPROVES"
    else:
        result = "NOT IMPROVED"
    x = max((math.expm1(abs(r["r_mix"])) * 100.0 for r in capture), default=None)
    y = max((math.expm1(abs(r["r"])) * 100.0 for r in capture), default=None)
    brief = lambda r: {k: r[k] for k in ("region", "reaction", "r", "se_r", "r_mix", "se_r_mix")}  # noqa: E731
    return {"outcome": result, "used_capture_rows": len(capture), "listed_capture_rows":
            sum(1 for r in rows if r["mt"] == CAPTURE_MT), "used_control_rows": len(controls),
            "material_in_r": [brief(r) for r in mat_r], "material_in_r_P": [brief(r) for r in mat_p],
            "controls_failed": failed, "by_model": by_model, "largest_P_percent": x, "largest_unshielded_percent": y}


def sentences(result):
    o, x, y = result["outcome"], result["largest_P_percent"], result["largest_unshielded_percent"]
    if o not in ("QUALIFIED", "IMPROVES") or x is None:
        return []
    x, y = rules.round_up_tenth(x), rules.round_up_tenth(y)
    if o == "QUALIFIED":
        first = ("On four fusion materials held out from its development (Eurofer-97, Inconel 718, a W-Ni-Fe heavy "
                 "alloy and copper), ACTINV's geometry self-shielding with the potential-scattering background brought "
                 f"every listed resonance-capture rate within {x:.1f}% of OpenMC's continuous-energy rate on the same "
                 f"ENDF/B-VIII.1 data, where the unshielded rates differed by up to {y:.1f}%.")
    else:
        first = ("On four fusion materials held out from its development, ACTINV's geometry self-shielding with the "
                 "potential-scattering background cut the largest resonance-capture difference from OpenMC's "
                 f"continuous-energy rates on the same ENDF/B-VIII.1 data from {y:.1f}% to {x:.1f}%.")
    out = [first]
    unused = result["listed_capture_rows"] - result["used_capture_rows"]
    if unused:
        out.append(f"{unused} of {result['listed_capture_rows']} listed capture rows were not scored or did not "
                   f"reach a {100 * p173.REL_SE_TARGET:.1f}% standard error and are not covered by that sentence.")
    return out


def evaluate(record, gates):
    gates = dict(gates, G2=gate_g2(record))
    result = outcome(record["arms"]["P"])
    reference = outcome(record["arms"]["G"])
    passed = all(g["pass"] for g in gates.values())
    return {"schema": SCHEMA, "verdict": "P203-PASS" if passed else "P203-FAIL", "gates": dict(sorted(gates.items())),
            "outcome": result["outcome"] if passed else None, "arm_P": result,
            "arm_G_reference": {k: reference[k] for k in ("outcome", "largest_P_percent", "material_in_r_P",
                                                          "by_model")},
            "sentences": sentences(result) if passed else []}


def check():
    record = json.loads(RECORD.read_text())
    gates = {"G0": gate_g0(),
             "G1": gate_g1(record, registration_commit(), sha256(harness.P178_RECORD),
                           sha256(ROOT / "controls" / "p203_geometry.py"), harness.constants_digest())}
    verdict = evaluate(record, gates)
    verdict["record_sha256"] = sha256(RECORD)
    return verdict


# ------------------------------------------------------------------------------------------------------ selftest
def synthetic_row(model, region, reaction, mt, r, r_p, se=0.002, status="scored"):
    return {"model": model, "region": region, "target": reaction.split("(")[0], "mt": mt, "reaction": reaction,
            "status": status, "R_openmc": 1.0, "R_openmc_se": 0.001, "R_actinv": math.exp(r), "r": r, "se_r": se,
            "R_arm": math.exp(r_p), "r_arm": r_p, "se_r_arm": se, "arm_status": status, "arm_reason": None,
            "scale_effective": 0.9, "target_covered": True}


def synthetic_record(p_rows):
    geometry = {m: {f"{m}:1-2": {"G": {"background_per_cm": None}, "P": {"background_per_cm": {"X": 0.1}}}}
                for m in "EIHB"}
    return {"arms": {"P": p_rows, "G": copy.deepcopy(p_rows)}, "geometry": geometry}


def selftest():
    ok = {"G0": {"pass": True}, "G1": {"pass": True}}
    base = [synthetic_row(m, f"{m}:1-2", f"X{m}(n,gamma)", 102, 0.20, 0.02) for m in "EIHB"]
    base += [synthetic_row(m, f"{m}:1-2", f"Y{m}(n,p)", 103, 0.01, 0.012) for m in "EIHB"]
    v = evaluate(synthetic_record(base), ok)
    assert v["verdict"] == "P203-PASS" and v["outcome"] == "QUALIFIED", v["arm_P"]
    assert len(v["sentences"]) == 1 and "within 2.1%" in v["sentences"][0], v["sentences"]
    # A capture row still material in r_P, but fewer than in r and no model worse: IMPROVES.
    rows = copy.deepcopy(base)
    rows[0]["r_arm"] = -0.10
    v = evaluate(synthetic_record(rows), ok)
    assert v["outcome"] == "IMPROVES" and "from 22.2% to 10.6%" in v["sentences"][0], v["sentences"]
    # A model made worse: NOT IMPROVED, no sentence.
    rows = copy.deepcopy(base)
    rows[0]["r_arm"] = -0.10
    rows[1].update(r=0.01, r_arm=-0.30)
    v = evaluate(synthetic_record(rows), ok)
    assert v["outcome"] == "NOT IMPROVED" and not v["sentences"]
    # A control moved by more than 0.01: NOT IMPROVED.
    rows = copy.deepcopy(base)
    rows[4]["r_arm"] = 0.025
    assert evaluate(synthetic_record(rows), ok)["outcome"] == "NOT IMPROVED"
    # An unconverged OpenMC row is not used; the second sentence counts it.
    rows = copy.deepcopy(base)
    rows[3]["R_openmc_se"] = 0.02
    v = evaluate(synthetic_record(rows), ok)
    assert v["arm_P"]["used_capture_rows"] == 3 and len(v["sentences"]) == 2
    # G2: a scored row without an arm rate, and a background reported in arm G.
    rows = copy.deepcopy(base)
    rows[2]["arm_status"] = "not_scored"
    assert evaluate(synthetic_record(rows), ok)["verdict"] == "P203-FAIL"
    record = synthetic_record(base)
    record["geometry"]["E"]["E:1-2"]["G"]["background_per_cm"] = {"X": 0.1}
    assert not gate_g2(record)["pass"]
    # G1: the control.
    record = {"schema": harness.SCHEMA, "harness_sha256": "h", "p178_record_sha256": "p",
              "models": {m: {"actinv_bin_sha256": "b", "rehearsal": False, "clean_tree": True, "git_head": "c",
                             "library_sha256": harness.LIBRARY_SHA256, "constants_sha256": "k"} for m in "EIHB"},
              "control": [{"region": "E:5-7", "reaction": "x", "R_actinv_p178": 2.0, "R_infinite_dilution": 2.0}]}
    assert gate_g1(record, "c", "p", "h", "k")["pass"]
    record["control"][0]["R_infinite_dilution"] = 2.0 * (1 + 1e-9)
    assert not gate_g1(record, "c", "p", "h", "k")["pass"]
    assert not gate_g1(record, "other", "p", "h", "k")["pass"]
    print("check_p203 selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-write", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    verdict = check()
    for gate, part in verdict["gates"].items():
        print(f"{gate}: {'pass' if part['pass'] else 'FAIL'}"
              + (f" ({part['first_failure']})" if part.get("first_failure") else ""))
    print(verdict["verdict"], verdict["outcome"])
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.no_write:
        if VERDICT.read_text() != text:
            print("check_p203: the committed verdict differs from the recomputed one", file=sys.stderr)
            return 1
    else:
        VERDICT.write_text(text)
        print(f"verdict -> {VERDICT.relative_to(ROOT)}")
    return 0 if verdict["verdict"] == "P203-PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
