#!/usr/bin/env python3
"""P200 harness (protocols/ACTINV-P200_PROTOCOL.md): resonance-range capture uncertainty from TENDL-2025's MF=32.

  python3 controls/p200_harness.py catalog   download run 47671249572's 64 shard artifacts, merge and catalog them
  python3 controls/p200_harness.py sample    rerun errorr.py on 14 sampled evaluations (G2)
  python3 controls/p200_harness.py build     the candidate binary, the baseline sidecar (P188's harness) and the
                                             candidate sidecar (the same build with --mf32-capture)
  python3 controls/p200_harness.py observe   problems A, B, C and D, each with the baseline and the candidate sidecar
  python3 controls/p200_harness.py assemble  write results/p200_record.json
  python3 controls/p200_harness.py --selftest

Outputs go under target/p200-work (P188's sidecar build under target/p188-work). Every step but assemble refuses to
start on a dirty tracked tree or outside a bounded cgroup (6 GiB, no swap, 128 tasks, at most 4 CPUs); each writes
target/p200-work/step_NAME.json, which assemble gathers. The problems are P198's, built by P198's sealed harness;
the tree, cgroup and build helpers are P185's, imported unchanged.
"""
import argparse
import hashlib
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
sys.path.insert(0, str(ROOT / "scripts"))
import p185_harness as p185  # noqa: E402
import p198_harness as p198  # noqa: E402

SCHEMA = "actinv-p200-record-1"
WORK = ROOT / "target" / "p200-work"
RECORD = ROOT / "results" / "p200_record.json"
ERRORR = ROOT / "scripts" / "mf32" / "errorr.py"
TARGETS = ROOT / "scripts" / "mf32" / "targets.json"
RUN_ID = "47671249572"
SHARDS = 64
SEED = 200001
SAMPLE_SIZE = 12
MAX_LINES = 2000
EXTRA = ("n-Co059.tendl", "n-Eu151.tendl")
NJOY = Path(os.environ.get("P200_NJOY", "/home/connoravila/micromamba/envs/openmc016/bin/njoy"))
CORPUS = Path.home() / "nuclear-data" / "tendl-2025-patched" / "files" / "n"
PINS = dict(p198.PINS, cov_v130="622a62054973ffbf8e08059c5aeefaa15b8534a4ac1f6c5d31c5672ffdf4e859",
            mf32_run=RUN_ID)
RESPONSES = dict(p198.RESPONSES, D=p198.RESPONSES["C"] + ["Eu152"])
EU_WT_PERCENT = 0.1
STEPS = ("catalog", "sample", "build", "observe")


# ---------------------------------------------------------------------------------------------------- helpers
def sha256(path):
    return p185.sha256(path)


def bounded():
    """The cgroup record, after the workstation precheck (scripts/preflight.py) and P185's limits."""
    from preflight import PreflightError, linux_safety_precheck
    try:
        linux_safety_precheck()
    except PreflightError as error:
        sys.exit(f"p200_harness: refusing to run: {error.__cause__ or error}")
    return p185.require_bounded()


def start(step):
    """Common start of a step: clean tree, bounded cgroup, work directory. Returns the cgroup record."""
    print(f"p200_harness {step}: checking the tree and the cgroup")
    p185.require_clean()
    cg = bounded()
    WORK.mkdir(parents=True, exist_ok=True)
    return cg


def finish(step, document):
    p185.write_json(WORK / f"step_{step}.json", document)
    print(f"p200_harness {step}: wrote {(WORK / f'step_{step}.json').relative_to(ROOT)}")


def step_record(step):
    path = WORK / f"step_{step}.json"
    if not path.is_file():
        sys.exit(f"p200_harness: no {path.relative_to(ROOT)}: run `{step}` first")
    return json.loads(path.read_text())


def run(cmd, timeout, env=None, cwd=ROOT):
    """Run a command, return its record (command, exit, output tails, seconds)."""
    cmd = [str(c) for c in cmd]
    print("  $ " + " ".join(cmd))
    started = time.monotonic()
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=cwd, env=env, timeout=timeout)
    return {"command": cmd, "exit": p.returncode, "stdout": p.stdout[-2000:], "stderr": p.stderr[-2000:],
            "seconds": round(time.monotonic() - started, 1)}


def manifest(directory):
    """({relative path: SHA-256} of every file under the directory, SHA-256 of that listing)."""
    files = {str(p.relative_to(directory)): sha256(p) for p in sorted(directory.rglob("*")) if p.is_file()}
    listing = "".join(f"{name}\t{digest}\n" for name, digest in sorted(files.items()))
    return files, hashlib.sha256(listing.encode()).hexdigest()


def link(source, destination):
    destination.unlink(missing_ok=True)
    try:
        os.link(source, destination)
    except OSError:
        shutil.copyfile(source, destination)


def status_counts(records):
    counts = {}
    for r in records:
        counts[r["status"]] = counts.get(r["status"], 0) + 1
    return counts


# ---------------------------------------------------------------------------------------------------- catalog
def catalog():
    cg = start("catalog")
    parts, merged, shipped = WORK / "parts", WORK / "merged.npz", WORK / "catalog.npz"
    artifacts = sorted(d for d in parts.glob("mf32-shard-*") if d.is_dir()) if parts.is_dir() else []
    record = {"run_id": RUN_ID, "cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"])}
    if len(artifacts) == SHARDS:
        print(f"  reusing the {SHARDS} artifact directories in {parts.relative_to(ROOT)}")
        record["download"] = {"reused": True, "exit": 0}
    elif artifacts:
        sys.exit(f"p200_harness: {parts} holds {len(artifacts)} of {SHARDS} artifacts; delete it and rerun")
    else:
        record["download"] = run(["gh", "run", "download", RUN_ID, "-p", "mf32-shard-*", "-D", parts], 7200)
        artifacts = sorted(d for d in parts.glob("mf32-shard-*") if d.is_dir())
    print(f"  hashing {len(artifacts)} artifact directories")
    record["artifacts"] = {d.name: dict(zip(("files", "manifest_sha256"), manifest(d))) for d in artifacts}
    record["merge"] = run([sys.executable, ERRORR, "merge", "--parts", parts, "--out", merged], 3 * 3600)
    if record["merge"]["exit"] == 0:
        record["catalog"] = run([sys.executable, ERRORR, "catalog", "--merged", merged, "--out", shipped], 3 * 3600)
    if record["merge"]["exit"] == 0 and record["catalog"]["exit"] == 0:
        report = json.loads(shipped.with_suffix(".json").read_text())
        record.update(merged_npz_sha256=sha256(merged), merged_json_sha256=sha256(merged.with_suffix(".json")),
                      catalog_npz_sha256=sha256(shipped), catalog_json_sha256=sha256(shipped.with_suffix(".json")),
                      catalog_npz_bytes=shipped.stat().st_size, status=report["status"])
    finish("catalog", record)
    if record["merge"]["exit"] or record.get("catalog", {}).get("exit", 1):
        sys.exit("p200_harness: merge or catalog failed")


# ----------------------------------------------------------------------------------------------------- sample
def pick_sample(records):
    """G2's sample: 12 ok nuclides with at most MAX_LINES MF=32 lines, drawn with SEED from the files in order,
    then Co-59 and Eu-151 if they are not among them."""
    ok = {r["file"]: r for r in records if r["status"] == "ok"}
    candidates = sorted(f for f, r in ok.items() if r["mf32_lines"] <= MAX_LINES)
    chosen = random.Random(SEED).sample(candidates, SAMPLE_SIZE)
    for name in EXTRA:
        if name not in ok:
            raise ValueError(f"{name} is not an ok record in the merged report")
        if name not in chosen:
            chosen.append(name)
    return chosen


def njoy_version():
    """The banner NJOY prints on empty input; the SHA-256 is the identity, this is for the reader."""
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        try:
            p = subprocess.run([str(NJOY)], stdin=subprocess.DEVNULL, capture_output=True, text=True, cwd=tmp,
                               timeout=30)
        except (OSError, subprocess.SubprocessError) as error:
            return f"not read: {error}"
    return next((line.strip() for line in (p.stdout + p.stderr).splitlines() if "NJOY" in line), "no banner")


def sample():
    cg = start("sample")
    merged = json.loads((WORK / "merged.json").read_text())
    files = pick_sample(merged["records"])
    targets = {t["file"]: t for t in json.loads(TARGETS.read_text())["targets"]}
    if not NJOY.is_file():
        sys.exit(f"p200_harness: no NJOY at {NJOY}")
    shutil.rmtree(WORK / "sample", ignore_errors=True)
    source = WORK / "sample" / "in"
    source.mkdir(parents=True)
    sources = {}
    for name in files:
        path = CORPUS / name
        sources[name] = sha256(path)
        if sources[name] != targets[name]["source_sha256"]:
            sys.exit(f"p200_harness: {path} is not the evaluation the covariance index names")
        os.symlink(path, source / name)
    print(f"  sample: {len(files)} evaluations ({SEED}): {', '.join(files)}")
    record = {"cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]), "seed": SEED, "files": files,
              "sources": sources, "njoy": {"path": str(NJOY), "sha256": sha256(NJOY), "banner": njoy_version()}}
    out = WORK / "sample" / "out"
    record["run"] = run([sys.executable, ERRORR, "run", "--shard", source, "--out", out, "--jobs", "2", "--njoy", NJOY],
                        6 * 3600)
    record["outputs"] = {p.name: sha256(p) for p in sorted(out.glob("*")) if p.is_file()}
    finish("sample", record)
    if record["run"]["exit"]:
        sys.exit("p200_harness: errorr.py run failed")


# ------------------------------------------------------------------------------------------------------ build
def candidate_command(baseline, exe, output, capture):
    """P184's build command (as P188's build recorded it) with the candidate binary, output and --mf32-capture."""
    if baseline[1] != "build-covariance" or baseline[5:7] != ["--workers", "4"] or baseline[7] != "--mf33-from":
        raise ValueError(f"not P184's build-covariance command: {baseline}")
    return [str(exe), "build-covariance", baseline[2], baseline[3], str(output), *baseline[5:],
            "--mf32-capture", str(capture)]


def baseline_sidecar(exe):
    """Run P188's sealed stage and build with the candidate binary as ACTINV_BIN (the build is byte-identical
    without --mf32-capture, which G1 checks by the sidecar's SHA-256). Returns its build record."""
    os.environ["ACTINV_BIN"] = str(exe)
    import p188
    p188.har184.ACTINV = exe
    work = p188.WORK
    build_json, sidecar = work / "build.json", work / "p184.cov.npz"
    if work.exists():
        done = json.loads(build_json.read_text()) if build_json.is_file() else {}
        if not (done.get("exit") == 0 and (work / "stage.json").is_file() and sidecar.is_file()
                and done.get("sidecar_sha256") == sha256(sidecar) and done.get("binary_sha256") == sha256(exe)):
            sys.exit(f"p200_harness: {work} is incomplete or built by another binary; delete it and rerun")
        print(f"  reusing P188's stage and build in {work.relative_to(ROOT)}")
    else:
        for name in ("stage", "build"):
            print(f"  P188 {name}")
            if p188.main([name]):
                sys.exit(f"p200_harness: P188's {name} failed")
    done = json.loads(build_json.read_text())
    stage = json.loads((work / "stage.json").read_text())
    meta = json.loads((work / "stage_meta.json").read_text())
    link(sidecar, WORK / "baseline.cov.npz")
    link(work / "p184.cov_index.json", WORK / "baseline.cov_index.json")
    done["stage"] = {"stage_json_sha256": sha256(work / "stage.json"), "replaced": len(stage["replaced"]),
                     "replaced_mt102": sum(1 for r in stage["replaced"] if r["mt"] == 102),
                     "skipped": len(stage["skipped"]), "git_head": meta["git_head"],
                     "extracted_from_archive": len(meta["extracted_from_archive"]),
                     "repaired": len(meta["repaired"])}
    done["copy_sha256"] = sha256(WORK / "baseline.cov.npz")
    done["index_sha256"] = sha256(WORK / "baseline.cov_index.json")
    return done


def build():
    cg = start("build")
    if not (WORK / "catalog.npz").is_file():
        sys.exit("p200_harness: no catalog.npz: run `catalog` first")
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    print("  building the candidate binary")
    candidate = p185.cargo_build(ROOT, target_dir)
    record = {"cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"]), "candidate": candidate}
    if candidate["exit"]:
        finish("build", record)
        sys.exit("p200_harness: the candidate build failed")
    exe = Path(candidate["binary"])
    record["candidate"]["version"] = p185.text([exe, "--version"])
    record["baseline"] = baseline_sidecar(exe)
    finish("build", record)
    if record["baseline"]["exit"]:
        sys.exit("p200_harness: the baseline sidecar build failed")
    output = WORK / "candidate.cov.npz"
    output.unlink(missing_ok=True)
    cmd = candidate_command(record["baseline"]["command"], exe, output, WORK / "catalog.npz")
    print("  building the candidate sidecar")
    record["candidate_sidecar"] = run(cmd, 6 * 3600)
    index = output.with_name("candidate.cov_index.json")
    if record["candidate_sidecar"]["exit"] == 0:
        record["candidate_sidecar"].update(sha256=sha256(output), index_sha256=sha256(index),
                                           binary_sha256=sha256(exe),
                                           mf32_capture=json.loads(index.read_text()).get("mf32_capture"))
    finish("build", record)
    if record["candidate_sidecar"]["exit"]:
        sys.exit("p200_harness: the candidate sidecar build failed")


# ---------------------------------------------------------------------------------------------------- observe
def problem(name, covariance, covariance_sha):
    """P198's problem (D is C with 0.1 wt% Eu, taken from the iron to keep the sum at 100, and Eu152 as a
    response) with the cross_section_mf33 channel and the given sidecar."""
    spec = p198.problem("C" if name == "D" else name)
    spec["title"] = spec["title"].replace("P198 problem", "P200 problem")
    if name == "D":
        composition = spec["material"]["composition"]
        composition["Fe"] = round(composition["Fe"] - EU_WT_PERCENT, 6)
        composition["Eu"] = EU_WT_PERCENT
        spec["title"] = spec["title"].replace("problem C", "problem D").replace("cobalt,", "cobalt and 0.1 wt% europium,")
    spec["uncertainty"] = {"channels": ["cross_section_mf33"],
                           "responses": [f"activity:{n}" for n in RESPONSES[name]],
                           "covariance": {"path": str(covariance), "sha256": covariance_sha}}
    return spec


def observe():
    cg = start("observe")
    p198.require_pins()
    built = step_record("build")
    exe = Path(built["candidate"]["binary"])
    if sha256(exe) != built["candidate"]["binary_sha256"]:
        sys.exit("p200_harness: the candidate binary changed since the build")
    sidecars = {"baseline": WORK / "baseline.cov.npz", "candidate": WORK / "candidate.cov.npz"}
    shas = {k: sha256(p) for k, p in sidecars.items()}
    if shas["baseline"] != PINS["cov_v130"] or shas["candidate"] != built["candidate_sidecar"]["sha256"]:
        sys.exit("p200_harness: a sidecar differs from the build's")
    env = dict(os.environ, RAYON_NUM_THREADS="2")
    runs = {}
    for variant in sidecars:
        for name in RESPONSES:
            spec = WORK / f"problem_{variant}_{name}.json"
            p185.write_json(spec, problem(name, sidecars[variant], shas[variant]))
            out = WORK / f"{variant}_{name}.json"
            out.unlink(missing_ok=True)
            r = run([exe, "run", spec, out], 7200, env=env)
            runs[f"{variant}_{name}"] = {"binary": variant, "problem": name, "spec": str(spec),
                                         "spec_sha256": sha256(spec), "output": str(out), "exit": r["exit"],
                                         "stderr": r["stderr"], "seconds": r["seconds"],
                                         "binary_sha256": sha256(exe), "sidecar_sha256": shas[variant],
                                         "output_sha256": sha256(out) if out.is_file() else None}
            print(f"observe {variant} {name}: exit {r['exit']}")
    finish("observe", {"runs": runs, "cgroup": cg, "git_head": p185.text(["git", "rev-parse", "HEAD"])})


# --------------------------------------------------------------------------------------------------- assemble
def assemble():
    steps = {s: step_record(s) for s in STEPS}
    catalog_record = dict(steps["catalog"])
    catalog_record["artifacts"] = {name: {"files": len(a["files"]), "manifest_sha256": a["manifest_sha256"]}
                                   for name, a in steps["catalog"]["artifacts"].items()}
    record = {"schema": SCHEMA, "pins": PINS, "targets_sha256": sha256(TARGETS), "base_sidecar": PINS["cov_v130"],
              "catalog": catalog_record, "sample": steps["sample"], "build": steps["build"],
              "observe": steps["observe"]}
    p185.write_json(RECORD, record)
    print(f"record -> {RECORD.relative_to(ROOT)}")


# ---------------------------------------------------------------------------------------------------- selftest
def selftest():
    records = [{"file": f"n-X{i:03d}.tendl", "status": "ok" if i % 7 else "error", "mf32_lines": 100 * i}
               for i in range(1, 80)]
    records += [{"file": n, "status": "ok", "mf32_lines": 5000} for n in EXTRA]
    first = pick_sample(records)
    assert first == pick_sample(list(reversed(records))), "the draw is a function of the sorted candidates"
    assert len(first) == len(set(first)) == SAMPLE_SIZE + len(EXTRA)
    assert first[-2:] == list(EXTRA) and all(f in {r["file"] for r in records} for f in first)
    assert all(next(r for r in records if r["file"] == f)["status"] == "ok" for f in first)
    assert all(next(r for r in records if r["file"] == f)["mf32_lines"] <= MAX_LINES for f in first[:SAMPLE_SIZE])
    ok_only = sorted(r["file"] for r in records if r["status"] == "ok" and r["mf32_lines"] <= MAX_LINES)
    assert first[:SAMPLE_SIZE] == random.Random(SEED).sample(ok_only, SAMPLE_SIZE)
    records[-1]["status"] = "error"
    try:
        pick_sample(records)
    except ValueError:
        pass
    else:
        raise AssertionError("an extra that is not ok must be refused")
    baseline = ["/b/actinv", "build-covariance", "/w/inputs", "/d/act.npz", "/w/p184.cov.npz", "--workers", "4",
                "--mf33-from", "/w/mf33"]
    cmd = candidate_command(baseline, Path("/c/actinv"), Path("/o/c.cov.npz"), Path("/o/catalog.npz"))
    assert cmd == ["/c/actinv", "build-covariance", "/w/inputs", "/d/act.npz", "/o/c.cov.npz", "--workers", "4",
                   "--mf33-from", "/w/mf33", "--mf32-capture", "/o/catalog.npz"], cmd
    try:
        candidate_command(baseline[:5], Path("/c/actinv"), Path("/o"), Path("/c"))
    except ValueError:
        pass
    else:
        raise AssertionError("a different command must be refused")
    d = problem("D", Path("/x/b.cov.npz"), "ab")
    c = problem("C", Path("/x/b.cov.npz"), "ab")
    assert d["material"]["composition"]["Eu"] == EU_WT_PERCENT and "Eu" not in c["material"]["composition"]
    assert abs(sum(d["material"]["composition"].values()) - sum(c["material"]["composition"].values())) < 1e-9
    assert d["uncertainty"]["responses"] == c["uncertainty"]["responses"] + ["activity:Eu152"]
    assert d["uncertainty"]["channels"] == ["cross_section_mf33"] == c["uncertainty"]["channels"]
    assert d["uncertainty"]["covariance"] == {"path": "/x/b.cov.npz", "sha256": "ab"} and d["schedule"] == c["schedule"]
    assert problem("A", Path("/x"), "z")["material"]["composition"] == {"FE": 100.0}
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        (tmp / "a").mkdir()
        (tmp / "a" / "x.bin").write_bytes(b"1")
        (tmp / "a" / "y.bin").write_bytes(b"2")
        files, digest = manifest(tmp / "a")
        assert sorted(files) == ["x.bin", "y.bin"] and len(digest) == 64
        (tmp / "a" / "y.bin").write_bytes(b"3")
        assert manifest(tmp / "a")[1] != digest
        link(tmp / "a" / "x.bin", tmp / "z.bin")
        assert (tmp / "z.bin").read_bytes() == b"1"
    assert status_counts([{"status": "ok"}, {"status": "ok"}, {"status": "error"}]) == {"ok": 2, "error": 1}
    print("p200_harness selftest: PASS")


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
    return {"catalog": catalog, "sample": sample, "build": build, "observe": observe,
            "assemble": assemble}[args.step]() or 0


if __name__ == "__main__":
    sys.exit(main())
