#!/usr/bin/env python3
"""P199 checker (protocols/ACTINV-P199_PROTOCOL.md). It reads the activation library, the v1.3.0 sidecar and the run
outputs with its own code (nothing from p199_harness.py or ACTINV). The data readers, the band recomputation and the
per-run checks are P185's and P198's sealed checkers, imported unchanged; the baseline is checked under P198's rule
for a state-resolved row's share of its reaction total and the candidate under P199's.

  G0  The protocol's, harness's and checker's SHA-256 are in protocols/protocol_hash.txt.
  G1  Pins, builds (candidate at the registration commit, baseline at BASE, clean, exit 0), bounded scopes, outputs.
  G2  Baseline against candidate: nominals and sensitivities bit-identical, same excluded blocks and uncovered rows,
      and bit-identical bands for every response the rule does not affect.
  G3  Every band equals its s^T C s and every share the checker's, under the binary's own rule.
  G4  P198's reporting checks in every run; Nb95 in C above 100% before and at most 100% after, with its Mo-97 (n,nd)
      parameter's share at least 1%.
  G5  Observation: relative standard deviations, largest shares, coverage and the affected responses.
  G6  CI green on the evidence commit (checked after the push, not here).

  python3 controls/check_p199.py              check results/p199_record.json and target/p199-work, write the verdict
  python3 controls/check_p199.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p199.py --selftest
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import check_p198 as p198  # noqa: E402

p185 = p198.p185
PROTOCOL = ROOT / "protocols" / "ACTINV-P199_PROTOCOL.md"
SEALED = ("protocols/ACTINV-P199_PROTOCOL.md", "controls/p199_harness.py", "controls/check_p199.py",
          "controls/check_p198.py", "controls/p198_harness.py", "controls/check_p185.py", "controls/p185_harness.py")
RECORD = ROOT / "results" / "p199_record.json"
VERDICT = ROOT / "results" / "p199_verdict.json"
SCHEMA = "actinv-p199-verdict-1"
BASE = "0c382ebbe7063646df1c80a9d402dca02d5e25f2"
PINS = dict(p198.PINS, cov_v130="622a62054973ffbf8e08059c5aeefaa15b8534a4ac1f6c5d31c5672ffdf4e859")
RESPONSES = dict(p198.RESPONSES, C=p198.RESPONSES["C"] + ["Nb95"])
ROUNDING = 1e-6
CASE = ("Mo97", 32, 41095, 0)  # target nuclide, MT, ZAP, LFS of the case's parameter

OLD_RATIO, OLD_SHARE = p198.ratio, p198.share


def defined(s, t):
    """P199's rule: a state-resolved row has a share of its total where the total is positive and the row is not
    above it by more than one part in a million."""
    return (t > 0.0) & (s <= t * (1.0 + ROUNDING))


def ratio(library, row, key):
    """P199's rule: the row's share of its reaction total, and 0 where the share is undefined."""
    b = library.base[key]
    if b == row:
        return np.ones(len(library.bounds) - 1)
    s, t = library.sigma[row], library.sigma[b]
    ok = defined(s, t)
    return np.where(ok, s / np.where(t > 0.0, t, 1.0), 0.0)


def share(library, components, phi, row, cache):
    """The share of the row's reaction rate phi*sigma in groups the covariance does not reach, by P199's rule."""
    target, mt = int(library.rows[row, 0]), int(library.rows[row, 1])
    if (target, mt) not in cache:
        cache[(target, mt)] = p198.reaches(library, components, target, mt)
    rate = phi * library.sigma[row]
    outside = ~cache[(target, mt)]
    base = library.base.get((target, mt))
    if base is not None and base != row:
        outside |= ~defined(library.sigma[row], library.sigma[base])
    total = rate[rate != 0.0].sum()
    return float(rate[outside & (rate != 0.0)].sum() / total) if total > 0.0 else 0.0


def use(rule):
    """Make P185's band and P198's share use one rule: "P198" (the baseline's) or "P199" (the candidate's)."""
    p185.ratio, p198.share = (OLD_RATIO, OLD_SHARE) if rule == "P198" else (ratio, share)


p198.RESPONSES = RESPONSES


# ---------------------------------------------------------------------------------------------------- the runs
def compare(library, components, spec, base, cand, problem):
    """(G2 problems, affected responses) for one problem's baseline and candidate outputs."""
    bad, affected = [], []
    phi = p185.spectrum(spec)
    bs, cs = p185.responses(base), p185.responses(cand)
    if [x[:2] for x in bs] != [x[:2] for x in cs]:
        return ["steps differ"], affected
    for (i, _, bblock, bwhole), (_, _, cblock, cwhole) in zip(bs, cs):
        for key in ("excluded_blocks", "uncovered_library_rows"):
            if bwhole[key] != cwhole[key]:
                bad.append(f"step {i}: {key} differ")
        excluded = {(b["target"], min(b["mt"], b["mt1"]), max(b["mt"], b["mt1"])) for b in cwhole["excluded_blocks"]}
        for name in RESPONSES[problem]:
            b, c = bblock.get(f"activity:{name}"), cblock.get(f"activity:{name}")
            if not (isinstance(b, dict) and isinstance(c, dict)):
                bad.append(f"step {i} {name}: missing")
                continue
            if b["nominal"] != c["nominal"]:
                bad.append(f"step {i} {name}: nominal {b['nominal']!r} against {c['nominal']!r}")
            bsens = [(s["parameter"]["library_row"], s["value"]) for s in b["sensitivities"]]
            csens = [(s["parameter"]["library_row"], s["value"]) for s in c["sensitivities"]]
            if bsens != csens:
                bad.append(f"step {i} {name}: sensitivities differ")
                continue
            sens = {s["parameter"]["library_row"]: s["value"] for s in c["sensitivities"]
                    if s["parameter"]["covariance_covered"] and s["value"] != 0.0}
            use("P198")
            old, _ = p185.variance(library, components, phi, sens, excluded)
            use("P199")
            new, _ = p185.variance(library, components, phi, sens, excluded)
            if old != new:
                affected.append(f"{problem} step {i} {name}")
            elif b["mf33_standard_uncertainty"] != c["mf33_standard_uncertainty"]:
                bad.append(f"step {i} {name}: unaffected, but the band moved "
                           f"{b['mf33_standard_uncertainty']!r} -> {c['mf33_standard_uncertainty']!r}")
    return bad, affected


def case_parameter(entry):
    for s in entry["sensitivities"]:
        p = s["parameter"]
        if (p["target_nuclide"], p["MT"], p["ZAP"], p["LFS"]) == CASE:
            return p
    return None


def check_case(observed, out_c):
    """G4's case: Nb95 in C above 100% in the baseline, at most 100% in the candidate, with its share reported."""
    bad = []
    old = observed["baseline_C"].get("Nb95", [])
    new = observed["candidate_C"].get("Nb95", [])
    if not old or old[0][1] is None or not old[0][1] > 1.0:
        bad.append(f"baseline_C: Nb95 at the end of irradiation is not above 100% ({old[:1]})")
    if not new or any(row[1] is None or not row[1] <= 1.0 for row in new):
        bad.append(f"candidate_C: Nb95 is above 100% at some step ({new})")
    for i, _, block, _ in p185.responses(out_c):
        p = case_parameter(block.get("activity:Nb95", {"sensitivities": []}))
        if p is None or p.get("uncovered_rate_fraction", 0.0) < p198.LIMIT:
            got = p and p.get("uncovered_rate_fraction")
            bad.append(f"candidate_C step {i}: Nb95's Mo97 MT32 parameter share {got}")
    return bad


def check():
    record = json.loads(RECORD.read_text())
    gates = {}
    sealed = (ROOT / "protocols" / "protocol_hash.txt").read_text()
    g0 = {path: p185.sha256(ROOT / path) in sealed for path in SEALED}
    gates["G0"] = {"pass": all(g0.values()), **g0}

    build, observe = record["build"], record["observe"]
    registration = subprocess.run(["git", "log", "--diff-filter=A", "--format=%H", "--",
                                   "protocols/ACTINV-P199_PROTOCOL.md"], capture_output=True, text=True,
                                  cwd=ROOT).stdout.split()
    runs = observe["runs"]
    expected = sorted(f"{b}_{p}" for b in ("baseline", "candidate") for p in RESPONSES)
    g1 = {
        "pins": record["pins"] == PINS and record["base"] == BASE,
        "build_exit": build["candidate"]["exit"] == 0 and build["baseline"]["exit"] == 0,
        "registration_commit": bool(registration) and build["candidate"]["git_head"] == registration[-1]
        and observe["git_head"] == registration[-1],
        "baseline_commit": build["baseline"]["git_head"] == BASE,
        "clean_trees": build["candidate"]["git_dirty"] == "" and build["baseline"]["git_dirty"] == "",
        "bounded": p185.bounded(build["cgroup"]) and p185.bounded(observe["cgroup"]),
        "runs": sorted(runs) == expected
        and all(r["binary_sha256"] == build[r["binary"]]["binary_sha256"] for r in runs.values())
        and all(runs[k]["exit"] == 0 for k in expected),
        "outputs": all(runs[k]["output_sha256"] and p185.sha256(runs[k]["output"]) == runs[k]["output_sha256"]
                       for k in expected)
        and all(p185.sha256(r["spec"]) == r["spec_sha256"] for r in runs.values()),
    }
    gates["G1"] = {"pass": all(g1.values()), **g1}
    if not g1["outputs"] or not g1["runs"]:
        return {"schema": SCHEMA, "gates": gates, "verdict": "P199-FAIL", "record_sha256": p185.sha256(RECORD)}

    specs = {k: json.loads(Path(runs[k]["spec"]).read_text()) for k in expected}
    if any(p185.sha256(s["library"]["path"]) != PINS["activation"]
           or p185.sha256(s["uncertainty"]["covariance"]["path"]) != PINS["cov_v130"] for s in specs.values()):
        raise SystemExit("check_p199: a run's library or sidecar is not the pinned file")
    outs = {k: json.loads(Path(runs[k]["output"]).read_text()) for k in expected}
    wanted = {s["parameter"]["library_row"] for out in outs.values() for _, _, block, _ in p185.responses(out)
              for e in block.values() for s in e.get("sensitivities", [])}
    library = p185.Library(specs["candidate_A"]["library"]["path"], wanted)
    components = p185.sidecar(specs["candidate_A"]["uncertainty"]["covariance"]["path"])

    g2, g3, g4, affected, worst, worst_share, observed = [], [], [], [], 0.0, 0.0, {}
    for problem in RESPONSES:
        bad, hit = compare(library, components, specs[f"candidate_{problem}"], outs[f"baseline_{problem}"],
                           outs[f"candidate_{problem}"], problem)
        g2 += [f"{problem}: {x}" for x in bad]
        affected += hit
    for name in expected:
        problem = name[-1]
        use("P198" if name.startswith("baseline") else "P199")
        p3, p4, w, ws, obs = p198.check_run(library, components, specs[name], outs[name], problem, True)
        g3 += [f"{name}: {x}" for x in p3]
        g4 += [f"{name}: {x}" for x in p4]
        worst, worst_share = max(worst, w), max(worst_share, ws)
        observed[name] = obs
    use("P199")
    g4 += check_case(observed, outs["candidate_C"])
    gates["G2"] = {"pass": not g2, "problems": g2[:20]}
    gates["G3"] = {"pass": not g3, "problems": g3[:20], "worst_relative_band_difference": worst,
                   "worst_share_difference": worst_share}
    gates["G4"] = {"pass": not g4, "problems": g4[:20]}
    gates["G5"] = {"pass": True, "observations": observed, "affected": affected}
    gates["G6"] = {"pass": None, "note": "CI green on the evidence commit, checked after the push"}
    verdict = {"schema": SCHEMA, "gates": gates, "record_sha256": p185.sha256(RECORD)}
    passed = all(gates[g]["pass"] for g in ("G0", "G1", "G2", "G3", "G4", "G5"))
    verdict["verdict"] = "P199-PASS (pending G6)" if passed else "P199-FAIL"
    if passed:
        verdict["allowed_sentences"] = sentences(observed)
    return verdict


def sentences(observed):
    old = observed["baseline_C"]["Nb95"][0][1]
    new = observed["candidate_C"]["Nb95"][0][1]
    return [
        "In ACTINV's MF=33 band, a state-resolved (MF=10) row that exceeds its reaction total in an energy group takes "
        "no share of the total's absolute covariance there, and its rate there is reported outside the band.",
        f"For Learn ACTINV's steel bracket with 0.1 wt% cobalt after 30 days in its moderated field, the "
        f"cross-section part of the relative standard deviation of the Nb95 activity was {100 * old:.3g}% before "
        f"this change and is {100 * new:.2g}% after it.",
    ]


# ---------------------------------------------------------------------------------------------------- selftest
def selftest():
    class Lib:
        pass
    # the runtime's unit test state_row_above_its_total_takes_no_share_there (covariance/tests.rs)
    lib = Lib()
    lib.bounds = np.array([1.0, 2.0, 5.0])
    lib.rows = np.array([[0, 32, -1, -1, 0], [0, 32, 41095, 0, 10], [0, 32, 41095, 1, 10]], dtype=np.int64)
    lib.sigma = {0: np.array([1e-12, 4.0]), 1: np.array([3.0, 2.0]), 2: np.array([1e-12 * (1.0 + 1e-7), 1.0])}
    lib.base = {(0, 32): 0}
    one = np.array([1.0, 5.0])
    phi = np.array([1.0, 3.0])
    cases = {
        0: lambda a, b: 0.25 * (0.25 * a + 0.75 * b) ** 2,
        8: lambda a, b: 0.25 * 4.0 * ((0.25 * a) ** 2 / 1.0 + (0.75 * b) ** 2 / 3.0),
    }
    for kind, per_share in cases.items():
        comps = {0: [{"target": 0, "mt": 32, "mt1": 32, "kind": kind, "row_grid": one, "column_grid": one,
                      "values": np.array([0.25])}]}
        use("P199")
        for row, (a, b) in ((0, (1.0, 1.0)), (1, (0.0, 0.5)), (2, (1.0 + 1e-7, 0.25))):
            v, _ = p185.variance(lib, comps, phi, {row: 1.0}, set())
            assert abs(v - per_share(a, b)) <= 1e-14 * per_share(a, b), (kind, row, v)
        assert abs(share(lib, comps, phi, 1, {}) - 1.0 / 3.0) < 1e-15
        assert share(lib, comps, phi, 2, {}) == 0.0
        # P198's rule takes the row above its total at its share of 3e12 in group 0
        use("P198")
        v, _ = p185.variance(lib, comps, phi, {1: 1.0}, set())
        assert abs(v - per_share(3e12, 0.5)) <= 1e-12 * per_share(3e12, 0.5), (kind, v)
        assert OLD_SHARE(lib, comps, phi, 1, {}) == 0.0
    use("P199")
    assert ratio(lib, 1, (0, 32)).tolist() == [0.0, 0.5]
    assert p185.ratio is ratio and p198.share is share
    use("P198")
    p198.selftest()
    use("P199")
    print("check_p199 selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-write", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    verdict = check()
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.no_write:
        same = VERDICT.is_file() and VERDICT.read_text() == text
        print(f"{verdict['verdict']}; committed verdict {'matches' if same else 'DIFFERS'}")
        return 0 if same else 1
    VERDICT.write_text(text)
    for gate, body in verdict["gates"].items():
        print(gate, body["pass"])
    print(verdict["verdict"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
