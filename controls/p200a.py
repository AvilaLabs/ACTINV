#!/usr/bin/env python3
"""P200 Amendment A (protocols/ACTINV-P200_AMENDMENT_A.md): P200's harness and checker, run afresh from the
amendment's commit, with G2's cross-section condition on the shipped factor's variance instead of group by group.

  python3 controls/p200a.py run STEP      P200's harness step (catalog, sample, build, observe, assemble);
                                          the record is results/p200a_record.json
  python3 controls/p200a.py check [--no-write]   P200's gates with the amended G2; results/p200a_verdict.json
  python3 controls/p200a.py --selftest

Everything else is P200's sealed code (controls/p200_harness.py, controls/check_p200.py, scripts/mf32/errorr.py),
imported unchanged.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
sys.path.insert(0, str(ROOT / "scripts" / "mf32"))
import check_p200 as c  # noqa: E402
import errorr  # noqa: E402
import p200_harness as har  # noqa: E402

AMENDMENT = "protocols/ACTINV-P200_AMENDMENT_A.md"
RECORD = ROOT / "results" / "p200a_record.json"
VERDICT = ROOT / "results" / "p200a_verdict.json"
VARIANCE_TOL = 0.01   # G2: the shipped factor's 1/E one-group variance, library against ERRORR cross sections


def configure():
    """P200's code pointed at the amendment's record, verdict and registration commit."""
    har.RECORD = c.RECORD = RECORD
    c.VERDICT = VERDICT
    c.SEALED = (*c.SEALED, AMENDMENT, "controls/p200a.py")
    real_run = subprocess.run

    def run(cmd, *args, **kwargs):
        if cmd[:3] == ["git", "log", "--diff-filter=A"] and cmd[-1] == "protocols/ACTINV-P200_PROTOCOL.md":
            cmd = [*cmd[:-1], AMENDMENT]
        return real_run(cmd, *args, **kwargs)

    c.subprocess.run = run
    # G2's group-by-group share is kept as an observation; the condition is variance_agreement's.
    c.XS_SHARE = 0.0
    sealed_check_sample = c.check_sample

    def check_sample(files, merged_records, merged_npz, out_dir, library, target_of):
        bad, seen = sealed_check_sample(files, merged_records, merged_npz, out_dir, library, target_of)
        bounds = np.load(library_path())["bounds"]
        by_file = {r["file"]: r for r in merged_records}
        for name in files:
            stem, r = name.removesuffix(".tendl"), by_file[name]
            if name not in seen or not (out_dir / f"{stem}.npz").is_file():
                continue
            with np.load(out_dir / f"{stem}.npz") as z:
                first, factor, xs = int(z["first_group"]), z["factor"], z["xs"]
            row = library.base[(target_of[(r["za"], r["liso"])], c.CAPTURE)]
            sigma = library.sigma[row][first:first + len(xs)]
            ratio = variance_agreement(errorr.catalog_factor(factor)[0], xs, sigma, bounds[first:first + len(xs) + 1])
            seen[name]["variance_ratio"] = ratio
            if not abs(ratio - 1.0) <= VARIANCE_TOL:
                bad.append(f"{name}: 1/E variance with the library's cross sections is {ratio:.5f} of ERRORR's")
        return bad, seen

    c.check_sample = check_sample


def library_path():
    record = json.loads(RECORD.read_text())
    spec = json.loads(Path(record["observe"]["runs"]["candidate_A"]["spec"]).read_text())
    return spec["library"]["path"]


def variance_agreement(factor, xs, sigma, bounds):
    """The one-group variance of F F^T under a 1/E spectrum over its groups, with the library's cross sections, over
    the same with ERRORR's; 1 when both are zero."""
    lethargy = np.log(bounds[1:] / bounds[:-1])

    def variance(cross_section):
        v = (lethargy * cross_section) @ factor
        return float(v @ v)

    library, errorr_variance = variance(sigma), variance(xs)
    if errorr_variance == 0.0:
        return 1.0 if library == 0.0 else float("inf")
    return library / errorr_variance


def check(no_write):
    verdict = c.check()
    verdict["verdict"] = verdict["verdict"].replace("P200-", "P200A-")
    verdict["amendment"] = AMENDMENT
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if no_write:
        same = VERDICT.is_file() and VERDICT.read_text() == text
        print(f"{verdict['verdict']}; committed verdict {'matches' if same else 'DIFFERS'}")
        return 0 if same else 1
    VERDICT.write_text(text)
    for gate, body in verdict["gates"].items():
        print(gate, body["pass"])
    print(verdict["verdict"])
    return 0


def selftest():
    bounds = np.array([1.0, 2.0, 4.0, 8.0])
    factor = np.array([[0.1, 0.0], [0.05, 0.02], [0.0, 0.3]])
    xs = np.array([2.0, 1.0, 0.5])
    assert variance_agreement(factor, xs, xs, bounds) == 1.0
    assert abs(variance_agreement(factor, xs, 1.01 * xs, bounds) - 1.0201) < 1e-12
    assert variance_agreement(np.zeros((3, 1)), xs, xs, bounds) == 1.0
    # A dense check of the quadratic form.
    w = np.log(bounds[1:] / bounds[:-1]) * xs
    assert abs(float(w @ (factor @ factor.T) @ w) - float(((w @ factor) ** 2).sum())) < 1e-15
    c.selftest()
    print("p200a selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("action", nargs="?", choices=["run", "check"])
    ap.add_argument("step", nargs="?")
    ap.add_argument("--no-write", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    configure()
    if args.action == "run":
        return har.main([args.step])
    if args.action == "check":
        return check(args.no_write)
    ap.error("run STEP, check or --selftest")


if __name__ == "__main__":
    sys.exit(main())
