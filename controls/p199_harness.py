#!/usr/bin/env python3
"""P199 harness (protocols/ACTINV-P199_PROTOCOL.md): the MF=33 band for a state-resolved row above its total.

  python3 controls/p199_harness.py build     the candidate (this checkout) and the baseline (BASE) release binaries
  python3 controls/p199_harness.py observe   problems A, B and C with each binary and the v1.3.0 sidecar
  python3 controls/p199_harness.py assemble  write results/p199_record.json

The problems are P198's, built by P198's sealed harness, with v1.3.0's default sidecar and Nb95 added to C. Outputs
go under target/p199-work. Each step refuses to start on a dirty tracked tree or a pin that differs; build and observe
also refuse outside a bounded cgroup (6 GiB, no swap, 128 tasks, at most 4 CPUs). The tree, pin, cgroup and build
helpers are P185's sealed harness, imported unchanged.
"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import p185_harness as p185  # noqa: E402
import p198_harness as p198  # noqa: E402

SCHEMA = "actinv-p199-record-1"
WORK = ROOT / "target" / "p199-work"
RECORD = ROOT / "results" / "p199_record.json"
DATA_V130 = Path(os.environ.get("ACTINV_DATA_V130", ROOT / "actinv-data" / "v1.3.0"))
COV_V130 = DATA_V130 / "uncertainty" / "tendl-2025-irdff-ii-neutron-709g.cov.npz"
BASE = "0c382ebbe7063646df1c80a9d402dca02d5e25f2"
BASE_SRC = WORK / "base-src"
BASE_TARGET = WORK / "base-target"
PINS = dict(p198.PINS, cov_v130="622a62054973ffbf8e08059c5aeefaa15b8534a4ac1f6c5d31c5672ffdf4e859")
RESPONSES = dict(p198.RESPONSES, C=p198.RESPONSES["C"] + ["Nb95"])


def problem(name):
    spec = p198.problem(name)
    spec["title"] = spec["title"].replace("P198 problem", "P199 problem")
    spec["uncertainty"] = {"channels": ["cross_section_mf33"],
                           "responses": [f"activity:{n}" for n in RESPONSES[name]],
                           "covariance": {"path": str(COV_V130), "sha256": PINS["cov_v130"]}}
    return spec


def require_pins():
    p198.require_pins()
    if not COV_V130.is_file() or p185.sha256(COV_V130) != PINS["cov_v130"]:
        sys.exit("p199_harness: refusing to run: not the pinned v1.3.0 sidecar")


def build():
    p185.require_clean()
    cg = p185.require_bounded()
    WORK.mkdir(parents=True, exist_ok=True)
    if not BASE_SRC.exists():
        p = subprocess.run(["git", "worktree", "add", "--detach", str(BASE_SRC), BASE], capture_output=True,
                           text=True, cwd=ROOT, timeout=600)
        if p.returncode:
            sys.exit(f"p199_harness: git worktree add failed: {p.stderr}")
    candidate_target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not candidate_target.is_absolute():
        candidate_target = ROOT / candidate_target
    record = {"cgroup": cg}
    for name, cwd, target_dir in (("candidate", ROOT, candidate_target), ("baseline", BASE_SRC, BASE_TARGET)):
        record[name] = p185.cargo_build(cwd, target_dir)
        print(f"build {name}: exit {record[name]['exit']}")
    p185.write_json(WORK / "build.json", record)


def observe():
    p185.require_clean()
    require_pins()
    cg = p185.require_bounded()
    builds = json.loads((WORK / "build.json").read_text())
    runs = {}
    for binary in ("baseline", "candidate"):
        exe = Path(builds[binary]["binary"])
        if p185.sha256(exe) != builds[binary]["binary_sha256"]:
            sys.exit(f"p199_harness: the {binary} binary changed since the build")
        for name in RESPONSES:
            spec = WORK / f"problem_{name}.json"
            p185.write_json(spec, problem(name))
            out = WORK / f"{binary}_{name}.json"
            out.unlink(missing_ok=True)
            p = subprocess.run([str(exe), "run", str(spec), str(out)], capture_output=True, text=True, cwd=ROOT,
                               timeout=7200)
            runs[f"{binary}_{name}"] = {"binary": binary, "problem": name, "spec": str(spec),
                                        "spec_sha256": p185.sha256(spec), "output": str(out), "exit": p.returncode,
                                        "stderr": p.stderr[-2000:], "binary_sha256": p185.sha256(exe),
                                        "output_sha256": p185.sha256(out) if out.is_file() else None}
            print(f"observe {binary} {name}: exit {p.returncode}")
    p185.write_json(WORK / "observe.json", {"runs": runs, "cgroup": cg,
                                            "git_head": p185.text(["git", "rev-parse", "HEAD"])})


def assemble():
    record = {"schema": SCHEMA, "pins": PINS, "base": BASE,
              "build": json.loads((WORK / "build.json").read_text()),
              "observe": json.loads((WORK / "observe.json").read_text())}
    p185.write_json(RECORD, record)
    print(f"record -> {RECORD.relative_to(ROOT)}")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", choices=["build", "observe", "assemble"])
    args = ap.parse_args(argv)
    return {"build": build, "observe": observe, "assemble": assemble}[args.step]() or 0


if __name__ == "__main__":
    sys.exit(main())
