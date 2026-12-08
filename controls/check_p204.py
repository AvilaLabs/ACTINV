#!/usr/bin/env python3
"""P204 checker (protocols/ACTINV-P204_PROTOCOL.md): ACTINV's `self_shielding.mixture` with the catalog's pointwise
tables on four held-out models (V-4Cr-4Ti, Pb-16Li, Zircaloy-4, tantalum), TENDL-2025 data, against OpenMC
continuous-energy tallies on the same data. Reads results/p204_ce_rates.json written by
`controls/p204_ce_rates.py assemble`. G0-G3 are evaluated here; G4 (CI on the pushed evidence commit) is external.

P178's rules are imported and used UNCHANGED: a row is used when R_openmc is at 0.5% relative standard error or better
and r and r_mix are both scored (`check_p178.is_used`); it is material when |x| > 0.05 and |x| > 3 se(x)
(`check_p178.is_material`); the fidelity checks of every row (`check_p178.g2`, with P173's under it) apply as they
did there. Importing check_p178 imports P178's harness first, and p204_ce_rates then rebinds P173's tables, paths,
pins and execution checks to P204's.

  G0  The protocol's SHA-256 is in protocols/protocol_hash.txt; the record's harness, P173-harness, P178-harness,
      constants and mixture-constants hashes match the files (and the harness' own constants).
  G1  P173's G1 with P204's pins (library, index, decay files, groups, binary), OpenMC 0.15.3, a clean tracked tree,
      an enforced cgroup or a GitHub Actions runner record for every mode and OpenMC run, the collapse check; every
      mixture model used the pinned binary, one cross_sections.xml and HDF5 files that match the xs manifest, tables
      with digests that cover every listed target, ledger table temperatures within 1 K of 293.6 K, and ran at one
      clean commit that descends from the protocol's registration commit; the HDF5 library's archive is the pinned
      TENDL archive.
  G2  P178's G2 (every listed row scored or reason-coded, r / r_proc / r_coll and their standard errors recompute,
      r = r_proc + r_coll, the batch schedule, r_mix recomputes from R_mixture).
  G3  The decision rules below, recomputed from the record and written to results/p204_verdict.json (with --no-write,
      compared with it).

Outcome (used rows):
  controls hold   no used threshold-reaction row (MT other than 102) moves by more than 0.01 between r and r_mix
                  (|r_mix - r|), and none becomes material in r_mix when it was not in r (P178's control rule).
  QUALIFIED       the controls hold, at least one capture row is used, and no used capture row is material in r_mix.
  IMPROVES        the controls hold, fewer used capture rows are material in r_mix than in r, and in every model the
                  largest |r_mix| over used capture rows is at most the largest |r|.
  NOT IMPROVED    otherwise (also when no capture row is used).
  k of n          n capture rows are listed, k of them are not used (not scored, or above 0.5% standard error).

Verdict: P204-PASS if G0-G3 hold (G4 external), whatever the outcome.

Usage: check_p204.py [--record FILE] [--no-write]
       check_p204.py --selftest
"""
import argparse
import copy
import json
import math
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import check_p178 as chk178  # noqa: E402  (first: imports P178's harness and P173's checker)
import p204_ce_rates as p204  # noqa: E402  (then rebinds P173's tables, paths, pins and execution checks to P204's)

base = chk178.base
p173 = p204.p173

PROTOCOL_REL = "protocols/ACTINV-P204_PROTOCOL.md"
PROTOCOL = ROOT / PROTOCOL_REL
HASH_LOG = base.HASH_LOG
REHEARSAL = p204.rehearsal()
RECORD = p204.RECORD
VERDICT = ROOT / "target/p204-rehearsal/verdict.json" if REHEARSAL else ROOT / "results" / "p204_verdict.json"
HARNESS = ROOT / "controls" / "p204_ce_rates.py"

CAPTURE_MT = chk178.CAPTURE_MT
CONTROL_SHIFT = chk178.CONTROL_SHIFT
TABLE_TEMPERATURE_K = p204.MIXTURE_TEMPERATURE_K
TABLE_TEMPERATURE_TOLERANCE_K = 1.0  # the solver's own tolerance for a pointwise table
sha256 = base.sha256
good = base.good
round_up_tenth = chk178.round_up_tenth


def is_sha(value):
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


# ------------------------------------------------------------------------------------------------------ gates

def g0(record, *, protocol=PROTOCOL, log_text=None, harness=HARNESS, groups=p173.GROUPS,
       p173_harness=p204.P173_HARNESS, p178_harness=p204.P178_HARNESS):
    problems = base.g0(record, protocol=protocol, log_text=log_text, harness=harness, groups=groups)
    if not protocol.is_file():
        return problems
    arm = record.get("mixture_arm")
    if not isinstance(arm, dict):
        return problems + ["the record has no mixture_arm block"]
    if arm.get("p173_harness_sha256") != sha256(p173_harness):
        problems.append("the record's P173-harness hash is not the P173 harness file's")
    if arm.get("p178_harness_sha256") != sha256(p178_harness):
        problems.append("the record's P178-harness hash is not the P178 harness file's")
    if arm.get("p204_constants_sha256") != p204.constants_digest():
        problems.append("the record's P204 constants hash is not the harness' constants")
    if arm.get("constants_sha256") != p204.mixture_constants_digest():
        problems.append("the record's mixture-constants hash is not the harness' mixture constants")
    return problems


def temperatures_of(value):
    """The numbers in a ledger's `pointwise_temperatures_K` (a list, or a dict of nuclide -> K), or None."""
    if isinstance(value, dict):
        value = list(value.values())
    if isinstance(value, list) and value and all(good(v) for v in value):
        return [float(v) for v in value]
    return None


def ancestry_problems(heads, registration, is_ancestor):
    """The models ran at one commit that descends from the registration commit (`registration`: commits that added the
    protocol, newest first; the last is the registration). `is_ancestor(a, b)` answers `git merge-base`."""
    problems = []
    if not registration:
        return ["the P204 registration commit is not in the history"]
    for head in sorted(heads):
        if not is_ancestor(registration[-1], head):
            problems.append(f"the models ran at {head}, which does not descend from the registration commit "
                            f"{registration[-1]}")
    return problems


def g1(record, *, bin_pin, registration=None, is_ancestor=None):
    """P173's G1 with P204's pins, then the mixture arm, the HDF5 library and the commit. `registration` None skips the
    ancestry check (the selftest)."""
    problems = base.g1(record, bin_pin=bin_pin) + one_run(record)
    seen = {entry.get("where"): entry.get("cgroup") for entry in record.get("environment", {}).get("cgroups", [])}
    for m in p173.MODEL_ORDER:
        if f"actinv_mixture:{m}" not in seen:
            problems.append(f"no cgroup record for actinv_mixture:{m}")
    arm, library = record.get("mixture_arm"), record.get("openmc_library")
    if not isinstance(arm, dict):
        return problems + ["the record has no mixture_arm block"]
    if not isinstance(library, dict):
        return problems + ["the record has no openmc_library block"]
    if library.get("archive_sha256") != p204.ARCHIVE_SHA256:
        problems.append("the HDF5 library was not built from the pinned TENDL-n.tgz")
    for key in ("njoy_version", "openmc_version"):
        if not (isinstance(library.get(key), str) and library[key]):
            problems.append(f"the HDF5 library's {key} is not recorded")
    if library.get("openmc_version") and library.get("openmc_version") != record.get("environment", {}).get(
            "openmc_version"):
        problems.append("the HDF5 library was built with a different OpenMC than the one that ran")
    if library.get("temperature_K") != p204.OMC_TEMPERATURE_K:
        problems.append(f"the HDF5 library's temperature is not {p204.OMC_TEMPERATURE_K}")
    if not is_sha(library.get("cross_sections_xml_sha256")):
        problems.append("the HDF5 library's cross_sections.xml digest is not recorded")
    nuclides = library.get("nuclides") or {}
    heads = set()
    for m in p173.MODEL_ORDER:
        info = (arm.get("models") or {}).get(m)
        if info is None:
            problems.append(f"no mixture record for model {m}")
            continue
        if bin_pin is None or info.get("actinv_bin_sha256") != bin_pin:
            problems.append(f"mixture model {m} did not run with the pinned actinv binary")
        if info.get("cross_sections_xml_sha256") != library.get("cross_sections_xml_sha256"):
            problems.append(f"mixture model {m}: cross_sections.xml is not the library's")
        for name, sha in (info.get("hdf5_sha256") or {}).items():
            if (nuclides.get(name) or {}).get("h5_sha256") != sha:
                problems.append(f"mixture model {m}: HDF5 file {name} does not match the library manifest")
        tables = info.get("tables") or []
        if not tables:
            problems.append(f"mixture model {m} used no pointwise table")
        names = {t.get("nuclide") for t in tables}
        for t in tables:
            if not is_sha(t.get("sha256")):
                problems.append(f"mixture model {m}: table {t.get('nuclide')} has no digest")
        for target in sorted({t for t, _, _ in p173.model_spec(m)["reactions"]}):
            if target not in names:
                problems.append(f"mixture model {m}: no pointwise table for the listed target {target}")
            if target not in (info.get("hdf5_sha256") or {}):
                problems.append(f"mixture model {m}: listed target {target} is not in the HDF5 library")
        walls = info.get("wall_s") or {}
        if sorted(walls) != sorted(p173.regions_of(m)) or not all(good(w) and w >= 0 for w in walls.values()):
            problems.append(f"mixture model {m}: wall times are not recorded for every region")
        for region, data in (info.get("regions") or {}).items():
            temps = temperatures_of((data.get("mixture") or {}).get("pointwise_temperatures_K"))
            if temps is None:
                problems.append(f"mixture model {m} {region}: the ledger reports no table temperatures")
            elif any(abs(t - TABLE_TEMPERATURE_K) > TABLE_TEMPERATURE_TOLERANCE_K for t in temps):
                problems.append(f"mixture model {m} {region}: a table is not at {TABLE_TEMPERATURE_K} K")
        if info.get("clean_tree") is not True:
            problems.append(f"mixture model {m}: tracked tree was not clean")
        heads.add(info.get("git_head"))
    env_head = record.get("environment", {}).get("git_head")
    if len(heads) > 1 or (heads and env_head not in heads):
        problems.append(f"the models did not all run at the record's commit: {sorted(map(str, heads))} vs {env_head}")
    if registration is not None:
        problems += ancestry_problems({h for h in heads if h}, registration, is_ancestor)
    return problems


def g2(record):
    """P178's G2 (which includes P173's), run with P204's tables."""
    return chk178.g2(record)


# ------------------------------------------------------------------------------------------------------ decision rules

def mark(row, which):
    return chk178.is_material(row, which)


def sentences_for(outcome, n_listed, n_used, x_percent, y_percent, material_r, material_mix, no_correction_needed):
    """The protocol's allowed public sentences for `outcome` (empty for NOT IMPROVED)."""
    if outcome not in ("QUALIFIED", "IMPROVES") or x_percent is None:
        return []
    x, y = round_up_tenth(x_percent), round_up_tenth(y_percent)
    held = "four materials held out from its development and from P178's (V-4Cr-4Ti, Pb-16Li, Zircaloy-4 and tantalum)"
    if outcome == "QUALIFIED" and no_correction_needed:
        first = (f"On {held}, ACTINV's unshielded resonance-capture rates were already within {y:.1f}% of OpenMC's "
                 f"continuous-energy rates on the same TENDL-2025 data, and its mixture self-shielding with pointwise "
                 f"tables kept them within {x:.1f}%.")
    elif outcome == "QUALIFIED":
        first = (f"On {held}, ACTINV's mixture self-shielding with pointwise tables brought every listed "
                 f"resonance-capture rate within {x:.1f}% of OpenMC's continuous-energy rate on the same TENDL-2025 "
                 f"data, where the unshielded rates differed by up to {y:.1f}%.")
    else:
        first = (f"On {held}, ACTINV's mixture self-shielding with pointwise tables cut the listed resonance-capture "
                 f"rates that differ materially (by more than 5% and three standard errors) from OpenMC's "
                 f"continuous-energy rates on the same TENDL-2025 data from {material_r} to {material_mix} of "
                 f"{n_used} scored, and the largest difference from {y:.1f}% to {x:.1f}%.")
    out = [first]
    if n_listed - n_used:
        out.append(f"{n_listed - n_used} of {n_listed} listed capture rows were not scored or did not reach a "
                   f"{100 * p173.REL_SE_TARGET:.1f}% standard error and are not covered by that sentence.")
    return out


def summary(record):
    rows = record["rows"]
    used = [r for r in rows if chk178.is_used(r)]
    capture_listed = [r for r in rows if r["mt"] == CAPTURE_MT]
    capture = [r for r in used if r["mt"] == CAPTURE_MT]
    controls = [r for r in used if r["mt"] != CAPTURE_MT]
    mat_r = [r for r in capture if mark(r, "r")]
    mat_mix = [r for r in capture if mark(r, "r_mix")]
    failed = []
    for r in controls:
        shift = r["r_mix"] - r["r"]
        why = []
        if abs(shift) > CONTROL_SHIFT:
            why.append(f"|r_mix - r| = {abs(shift):.4f} > {CONTROL_SHIFT}")
        if mark(r, "r_mix") and not mark(r, "r"):
            why.append("material in r_mix but not in r")
        if why:
            failed.append({**chk178.brief(r), "r_mix_minus_r": shift, "failed": why})
    controls_hold = not failed

    def max_abs(which, model):
        return max((abs(r[which]) for r in capture if r["model"] == model), default=None)
    by_model = {m: {"capture_rows_used": sum(r["model"] == m for r in capture),
                    "max_abs_r_capture": max_abs("r", m), "max_abs_r_mix_capture": max_abs("r_mix", m),
                    "nuclides_without_table": ((record.get("mixture_arm") or {}).get("models", {}).get(m) or {}).get(
                        "nuclides_without_table")}
                for m in p173.MODEL_ORDER}
    models_not_worse = all(v["max_abs_r_mix_capture"] <= v["max_abs_r_capture"] for v in by_model.values()
                           if v["capture_rows_used"])
    if not capture:
        outcome = "NOT IMPROVED"
    elif controls_hold and not mat_mix:
        outcome = "QUALIFIED"
    elif controls_hold and len(mat_mix) < len(mat_r) and models_not_worse:
        outcome = "IMPROVES"
    else:
        outcome = "NOT IMPROVED"
    x = max((math.expm1(abs(r["r_mix"])) * 100.0 for r in capture), default=None)
    y = max((math.expm1(abs(r["r"])) * 100.0 for r in capture), default=None)
    not_scored = {}
    for r in rows:
        if r["status"] == "not_scored":
            not_scored[r["reason_code"]] = not_scored.get(r["reason_code"], 0) + 1
    diagnostics = [{"model": r["model"], "mt": r["mt"], "kind": "capture" if r["mt"] == CAPTURE_MT else "control",
                    **chk178.diagnostic(r)} for r in used]
    result = {
        "outcome": outcome, "controls_hold": controls_hold, "controls_failed": failed,
        "models_not_worse": models_not_worse, "no_correction_needed": not mat_r,
        "rows": len(rows), "rows_used": len(used), "capture_rows_listed": len(capture_listed),
        "capture_rows_used": len(capture), "capture_rows_not_used": len(capture_listed) - len(capture),
        "control_rows_used": len(controls),
        "rows_not_scored": sum(r["status"] == "not_scored" for r in rows), "not_scored_by_reason": not_scored,
        "rows_mixture_not_scored": sum(r["status"] == "scored" and r["mixture_status"] != "scored" for r in rows),
        "material_capture_r_rows": [chk178.brief(r) for r in mat_r],
        "material_capture_r_mix_rows": [chk178.brief(r) for r in mat_mix],
        "max_percent_r_capture": y, "max_percent_r_mix_capture": x,
        "by_model": by_model, "diagnostics": diagnostics,
    }
    sentences = sentences_for(outcome, len(capture_listed), len(capture), x, y, len(mat_r), len(mat_mix), not mat_r)
    return result, sentences


def current_bin_pin(record):
    """The binary pin is the evidence run's own build: the record's binary digest. G1 holds every mode to it and to
    one workflow run and one commit (`one_run`), so a record mixing builds, runs or commits fails."""
    pin = record.get("environment", {}).get("actinv_bin_sha256")
    return pin if is_sha(pin) else None


def one_run(record):
    """Every execution record is a runner record of one workflow run at one commit."""
    entries = record.get("environment", {}).get("cgroups", [])
    if not entries:
        return ["the record has no execution records"]
    problems, runs, shas = [], set(), set()
    for entry in entries:
        cg = entry.get("cgroup")
        if not p204.runner_ok(cg):
            problems.append(f"{entry.get('where')} did not run on a GitHub Actions runner")
            continue
        runs.add(cg.get("run_id"))
        shas.add(cg.get("sha"))
    if len(runs) > 1:
        problems.append(f"the modes ran in {len(runs)} workflow runs, not one")
    if len(shas) > 1:
        problems.append(f"the modes ran at {len(shas)} commits, not one")
    return problems


def evaluate(record, *, g0_args=None, bin_pin="record", registration=None, is_ancestor=None):
    if bin_pin == "record":
        bin_pin = current_bin_pin(record)
    gates = {"G0": g0(record, **(g0_args or {})),
             "G1": g1(record, bin_pin=bin_pin, registration=registration, is_ancestor=is_ancestor),
             "G2": g2(record)}
    if gates["G2"] or gates["G0"] and not isinstance(record.get("mixture_arm"), dict):
        result, sentences = {}, []
        gates["G3"] = ["summary not computed (fidelity failed)"]
    else:
        result, sentences = summary(record)
        gates["G3"] = []
    return gates, result, sentences


def registration_commits():
    """Commits that added the P204 protocol, newest first (the last is the registration)."""
    return subprocess.run(["git", "log", "--diff-filter=A", "--format=%H", "--", PROTOCOL_REL],
                          capture_output=True, text=True, cwd=ROOT).stdout.split()


def git_is_ancestor(ancestor, descendant):
    return subprocess.run(["git", "merge-base", "--is-ancestor", ancestor, descendant], cwd=ROOT,
                          capture_output=True).returncode == 0


# ------------------------------------------------------------------------------------------------------ self-test

HEAD = "a" * 40


def synthetic_record(harness_sha, groups_sha, p173_harness_sha, p178_harness_sha):
    """P173's synthetic record (93 rows here, every one used and unremarkable) with the P204 blocks added: every
    R_mixture is 1.005 R_openmc (r_mix 0.005), every target covered by a table and a HDF5 file."""
    record = base.synthetic_record(harness_sha, groups_sha)
    runner = {"kind": p204.RUNNER_KIND, "github_actions": "true", "runner_os": "Linux", "run_id": "1", "sha": HEAD,
              "cpus": 4}
    record["environment"]["git_head"] = HEAD
    record["environment"]["cgroups"] += [{"where": f"actinv_mixture:{m}", "cgroup": dict(runner)}
                                         for m in p173.MODEL_ORDER]
    # The evidence runs on runners only: every mode's record is the one run's.
    for entry in record["environment"]["cgroups"]:
        entry["cgroup"] = dict(runner)
    xs_sha = "f" * 64
    targets = {m: sorted({t for t, _, _ in p173.model_spec(m)["reactions"]}) for m in p173.MODEL_ORDER}
    record["openmc_library"] = {
        "archive_sha256": p204.ARCHIVE_SHA256, "temperature_K": p204.OMC_TEMPERATURE_K,
        "njoy_version": "NJOY 2016.78", "openmc_version": p173.OPENMC_VERSION, "tapes_missing": [],
        "cross_sections_xml_sha256": xs_sha,
        "nuclides": {t: {"tape": p204.tape_name(t), "tape_sha256": "1" * 64, "h5_sha256": "2" * 64}
                     for m in p173.MODEL_ORDER for t in targets[m]}}
    record["mixture_arm"] = {
        "constants_sha256": p204.mixture_constants_digest(), "p204_constants_sha256": p204.constants_digest(),
        "p173_harness_sha256": p173_harness_sha, "p178_harness_sha256": p178_harness_sha,
        "temperature_K": 293.6,
        "models": {m: {"tables": [{"nuclide": t, "name": f"{t}.npz", "sha256": "e" * 64} for t in targets[m]],
                       "nuclides_without_table": {}, "actinv_bin_sha256": "b" * 64, "actinv_version": "actinv 1.8.0",
                       "git_head": HEAD, "clean_tree": True, "cross_sections_xml_sha256": xs_sha,
                       "hdf5_sha256": {t: "2" * 64 for t in targets[m]},
                       "wall_s": {r: 3.0 for r in p173.regions_of(m)},
                       "regions": {r: {"mixture": {"pointwise_temperatures_K": [293.6]}}
                                   for r in p173.regions_of(m)}}
                   for m in p173.MODEL_ORDER}}
    for row in record["rows"]:
        row.update(R_mixture=1.005, R_mixture_se_bound=0.001, mixture_target_covered=True, mixture_groups_scaled=5,
                   mixture_min_scale=0.9, mixture_status="scored", mixture_reason=None)
        chk178.refresh_mix(row)
    return record


def selftest():
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        protocol, harness, groups = tmp / "ACTINV-P204_PROTOCOL.md", tmp / "harness.py", tmp / "groups.json"
        p173_harness, p178_harness = tmp / "p173_harness.py", tmp / "p178_harness.py"
        for f in (protocol, harness, groups, p173_harness, p178_harness):
            f.write_text(f"{f.name} text")
        log_text = f"{sha256(protocol)}  protocols/{protocol.name}\n"
        g0_args = {"protocol": protocol, "log_text": log_text, "harness": harness, "groups": groups,
                   "p173_harness": p173_harness, "p178_harness": p178_harness}
        pin = "b" * 64
        registration = ["c" * 40]

        def fresh():
            return synthetic_record(sha256(harness), sha256(groups), sha256(p173_harness), sha256(p178_harness))

        def run(label, mutate, gate, args=None, pin_=pin, reg=None, ancestor=None):
            trial = fresh()
            mutate(trial)
            gates, result, sentences = evaluate(trial, g0_args=dict(g0_args, **(args or {})), bin_pin=pin_,
                                                registration=reg, is_ancestor=ancestor)
            bad = [name for name, problems in gates.items() if problems and name != "G3"]
            if gate is None and bad:
                failures.append(f"{label}: expected pass, failed {bad}: {[gates[b][:3] for b in bad]}")
            if gate is not None and gate not in bad:
                failures.append(f"{label}: expected {gate} to fail")
            return result, sentences

        def rows_of(r, region, target, mt):
            return [x for x in r["rows"] if (x["region"], x["target"], x["mt"]) == (region, target, mt)]

        total = len(list(p173.expected_rows()))
        capture_total = sum(mt == CAPTURE_MT for _, _, _, mt in p173.expected_rows())
        if (total, capture_total) != (93, 36):
            failures.append(f"row counts {total}/{capture_total}, expected 93/36")
        if p173.MODEL_ORDER != ("V", "L", "Z", "T"):
            failures.append("the installed model order is not P204's: the harness' install() was overridden")
        if p173.THREADS not in (p204.THREADS_RUNNER, p204.THREADS_CGROUP):
            failures.append("the thread count is not P204's")
        v0, l0, z0 = p173.regions_of("V")[0], p173.regions_of("L")[0], p173.regions_of("Z")[0]
        t0 = p173.regions_of("T")[0]
        # the layouts: V and L share shells and body, T and Z their own
        for model, last_edge in (("V", 35), ("L", 35), ("Z", 30), ("T", 12)):
            lay = p173.layout(p173.SHELLS[model])
            if lay[-1][1] != last_edge or lay[-1][2]:
                failures.append(f"model {model}: layout does not end with an untallied body to {last_edge} cm: {lay}")
        # materials
        for m in p204.MATERIALS:
            w = p173.final_wo(m)
            if abs(math.fsum(w.values()) - 1.0) > 1e-12:
                failures.append(f"material {m}: normalised mass fractions do not sum to 1")
        li = p173.final_wo("pb16li")["Li"]
        if not 0.0061 < li < 0.0063:
            failures.append(f"Pb-16Li lithium mass fraction {li} is not about 0.62 wt%")
        if p204.tape_name("Fe56") != "n-Fe056.tendl" or p204.tape_name("Ta181") != "n-Ta181.tendl":
            failures.append("tape names are not n-<El><AAA>.tendl")
        if p204.natural_nuclides({"V", "Ti"}, {"V50": 0.0025, "V51": 0.9975, "Ti46": 0.08, "Fe56": 0.9, "Ti48": 0.0}
                                 ) != ["Ti46", "V50", "V51"]:
            failures.append("natural_nuclides does not select the elements' nuclides in order")
        # an execution record: runner and cgroup both accepted, a forged or partial runner record not
        if not (p204.execution_ok({"kind": p204.RUNNER_KIND, "github_actions": "true", "runner_os": "Linux",
                                   "run_id": "9", "sha": HEAD})
                and p204.execution_ok({"memory.max": str(6 * p173.GIB), "memory.swap.max": "0", "pids.max": "128",
                                       "cpu.max": "200000 100000"})):
            failures.append("a runner record and an enforced cgroup must both be accepted")
        for bad_cg in ({"kind": p204.RUNNER_KIND, "github_actions": "false", "runner_os": "Linux", "run_id": "9",
                        "sha": HEAD},
                       {"kind": p204.RUNNER_KIND, "github_actions": "true", "runner_os": "Windows", "run_id": "9",
                        "sha": HEAD},
                       {"kind": p204.RUNNER_KIND, "github_actions": "true", "runner_os": "Linux"}, {}):
            if p204.execution_ok(bad_cg):
                failures.append(f"execution record accepted though invalid: {bad_cg}")
        # clean: nothing material, controls hold -> QUALIFIED, nothing to correct, both numbers in the sentence
        result, sentences = run("clean", lambda r: None, None)
        if (result.get("outcome") != "QUALIFIED" or not result["controls_hold"] or not result["no_correction_needed"]
                or result["rows_used"] != total or result["capture_rows_used"] != capture_total
                or result["capture_rows_not_used"] != 0 or len(sentences) != 1
                or "already within 1.0% of OpenMC's continuous-energy rates" not in sentences[0]
                or "kept them within 0.5%." not in sentences[0]):
            failures.append(f"clean summary wrong: {result.get('outcome')} {sentences}")
        # QUALIFIED: a capture row material in r (20 %) that the mixture removes
        result, sentences = run("qualified", lambda r: chk178.tweak(r, "T", t0, {("Ta181", 102)}, actinv=1.2, omg=1.2,
                                                                    mix=1.0), None)
        if result.get("outcome") != "QUALIFIED" or len(sentences) != 1 or sentences[0] != (
                "On four materials held out from its development and from P178's (V-4Cr-4Ti, Pb-16Li, Zircaloy-4 and "
                "tantalum), ACTINV's mixture self-shielding with pointwise tables brought every listed "
                "resonance-capture rate within 0.5% of OpenMC's continuous-energy rate on the same TENDL-2025 data, "
                "where the unshielded rates differed by up to 20.0%."):
            failures.append(f"QUALIFIED outcome or sentence wrong: {result.get('outcome')} {sentences}")
        # the second sentence: a capture row that did not reach 0.5 % is counted (k of n)
        def unused_capture(r):
            chk178.tweak(r, "T", t0, {("Ta181", 102)}, actinv=1.2, omg=1.2, mix=1.0)
            for row in rows_of(r, v0, "Cr50", 102):
                row.update(R_openmc_se=0.1, rel_se_openmc=0.1, converged=False)
                base.refresh(row)
                chk178.refresh_mix(row)
        result, sentences = run("capture row not used", unused_capture, None)
        if (result.get("capture_rows_used") != capture_total - 1 or result.get("capture_rows_not_used") != 1
                or len(sentences) != 2 or not sentences[1].startswith(f"1 of {capture_total} listed capture rows")):
            failures.append(f"an unused capture row must be counted in a second sentence: {sentences}")
        # IMPROVES: two capture rows material in r, one removed, one halved but still material in r_mix
        def improves(r):
            chk178.tweak(r, "V", v0, {("V51", 102)}, actinv=1.2, omg=1.2, mix=1.0)
            chk178.tweak(r, "V", v0, {("Cr50", 102)}, actinv=1.2, omg=1.2, mix=1.1)
        result, sentences = run("improves", improves, None)
        if (result.get("outcome") != "IMPROVES" or len(sentences) != 1 or "from 2 to 1 of" not in sentences[0]
                or "from 20.0% to 10.0%" not in sentences[0]):
            failures.append(f"IMPROVES outcome or sentence wrong: {result.get('outcome')} {sentences}")
        # ... but not when another model's largest |r_mix| exceeds its largest |r|
        def improves_but_worse(r):
            improves(r)  # V: two rows material in r, one in r_mix
            chk178.tweak(r, "V", v0, {("Ti50", 102)}, actinv=1.2, omg=1.2, mix=1.0)  # three in r, one in r_mix
            chk178.tweak(r, "Z", z0, {("Zr96", 102)}, actinv=1.0, omg=1.0, mix=1.06)  # Z: r_mix 0.058 > max |r| 0.010
        result, sentences = run("improves in V, worse in Z", improves_but_worse, None)
        if (len(result.get("material_capture_r_mix_rows", [])) != 2 or len(result.get("material_capture_r_rows", [])) != 3
                or result.get("models_not_worse") is not False):
            failures.append(f"the worse-model case is not set up as intended: {result.get('models_not_worse')}")
        if result.get("outcome") != "NOT IMPROVED" or sentences:
            failures.append(f"a model whose largest |r_mix| grew must stop IMPROVES: {result.get('outcome')}")
        # NOT IMPROVED: as many material rows in r_mix as in r
        def same_count(r):
            chk178.tweak(r, "V", v0, {("V51", 102)}, actinv=1.2, omg=1.2, mix=1.15)
        result, sentences = run("same count", same_count, None)
        if result.get("outcome") != "NOT IMPROVED" or sentences:
            failures.append(f"as many material rows in r_mix as in r is NOT IMPROVED: {result.get('outcome')}")
        # NOT IMPROVED by a capture row material in r_mix only (overcorrection)
        result, sentences = run("overcorrected", lambda r: chk178.tweak(r, "L", l0, {("Pb208", 102)}, mix=0.8), None)
        if result.get("outcome") != "NOT IMPROVED" or sentences or len(result["material_capture_r_mix_rows"]) != 1:
            failures.append(f"a capture row material only in r_mix must be NOT IMPROVED: {result.get('outcome')}")
        # NOT IMPROVED by controls although the capture rows are corrected
        def control_moves(r):
            chk178.tweak(r, "T", t0, {("Ta181", 102)}, actinv=1.2, omg=1.2, mix=1.0)
            chk178.tweak(r, "T", t0, {("Ta181", 107)}, mix=1.05)  # r_mix 0.049 (not material) but 0.039 from r
        result, sentences = run("controls fail", control_moves, None)
        if (result.get("outcome") != "NOT IMPROVED" or result["controls_hold"] or len(result["controls_failed"]) != 1
                or sentences or result["controls_failed"][0]["reaction"] != "Ta181(n,a)Lu178"):
            failures.append(f"a control moved by the mixture must make the outcome NOT IMPROVED: {result.get('outcome')} "
                            f"{result.get('controls_failed')}")
        result, _ = run("controls fail, nothing to correct", lambda r: chk178.tweak(r, "T", t0, {("Ta181", 107)},
                                                                                   mix=1.05), None)
        if result.get("outcome") != "NOT IMPROVED":
            failures.append("controls that fail also stop QUALIFIED when nothing needed correcting")
        # the second control clause: within 0.01 of r, but over the materiality line while r is below it
        result, _ = run("control crosses materiality",
                        lambda r: chk178.tweak(r, "T", t0, {("Ta181", 107)}, actinv=math.exp(0.0499),
                                               omg=math.exp(0.0499), mix=math.exp(0.0505)), None)
        if result.get("outcome") != "NOT IMPROVED" or "material in r_mix but not in r" not in " ".join(
                result["controls_failed"][0]["failed"] if result.get("controls_failed") else []):
            failures.append(f"a control material in r_mix only must fail: {result.get('controls_failed')}")
        # a control material in both r and r_mix and unmoved holds
        result, _ = run("control material in both",
                        lambda r: chk178.tweak(r, "T", t0, {("Ta181", 107)}, actinv=1.2, omg=1.2, mix=1.2), None)
        if not result.get("controls_hold") or result.get("outcome") != "QUALIFIED":
            failures.append("a control material in r and r_mix and unmoved must hold")
        # no used capture row at all: nothing shown
        def no_capture(r):
            for row in r["rows"]:
                if row["mt"] == CAPTURE_MT:
                    row.update(R_openmc_se=0.1, rel_se_openmc=0.1, converged=False)
                    base.refresh(row)
                    chk178.refresh_mix(row)
        result, sentences = run("no used capture row", no_capture, None)
        if result.get("outcome") != "NOT IMPROVED" or result.get("capture_rows_used") != 0 or sentences:
            failures.append(f"without a used capture row the outcome must be NOT IMPROVED: {result.get('outcome')}")
        # rounding in the sentence: r_mix 2.34 %, r 3.01 % -> within 2.4%, up to 3.1%
        result, sentences = run("rounding", lambda r: [chk178.tweak(r, "T", t0, {("Ta181", 102)}, actinv=1.0301,
                                                                    omg=1.0301, mix=1.0234)] + [
            chk178.tweak(r, "V", v0, {(t, 102)}, mix=1.0234) for t in ("V51", "Cr50", "Ti50")], None)
        if not sentences or "within 2.4%" not in sentences[0] or "within 3.1%" not in sentences[0]:
            failures.append(f"percentages must round up to 0.1: {sentences}")
        # rows without a mixture rate are excluded from the used set
        def mixture_unscored(r):
            for row in rows_of(r, l0, "Pb208", 102):
                row.update(mixture_status="not_scored", mixture_reason="no ledger factors", r_mix=None, se_r_mix=None)
        result, sentences = run("mixture not scored is excluded", mixture_unscored, None)
        if (result.get("capture_rows_used") != capture_total - 1 or result.get("rows_mixture_not_scored") != 1
                or len(sentences) != 2):
            failures.append(f"a row without a mixture rate must be excluded and counted: {result.get('capture_rows_used')}")
        # gate failures: G0
        run("protocol hash", lambda r: None, "G0", args={"log_text": ""})
        run("harness hash", lambda r: r["environment"].update(harness_sha256="0" * 64), "G0")
        run("p173 harness hash", lambda r: r["mixture_arm"].update(p173_harness_sha256="0" * 64), "G0")
        run("p178 harness hash", lambda r: r["mixture_arm"].update(p178_harness_sha256="0" * 64), "G0")
        run("p204 constants hash", lambda r: r["mixture_arm"].update(p204_constants_sha256="0" * 64), "G0")
        run("mixture constants hash", lambda r: r["mixture_arm"].update(constants_sha256="0" * 64), "G0")
        run("p173 constants hash", lambda r: r["environment"].update(constants_sha256="0" * 64), "G0")
        run("no mixture arm", lambda r: r.pop("mixture_arm"), "G0")
        # G1
        run("binary pin", lambda r: r["environment"].update(actinv_bin_sha256="0" * 64), "G1")
        run("unpinned binary", lambda r: None, "G1", pin_=None)
        run("mixture binary", lambda r: r["mixture_arm"]["models"]["Z"].update(actinv_bin_sha256="0" * 64), "G1")
        run("input pin", lambda r: r["inputs"]["tendl_library"].update(sha256="0" * 64), "G1")
        run("schema", lambda r: r.update(schema="actinv-p178-ce-rates-1"), "G1")
        run("no tables", lambda r: r["mixture_arm"]["models"]["V"].update(tables=[]), "G1")
        run("table without digest", lambda r: r["mixture_arm"]["models"]["V"]["tables"][0].update(sha256="x"), "G1")
        run("listed target without table",
            lambda r: r["mixture_arm"]["models"]["T"].update(tables=[t for t in r["mixture_arm"]["models"]["T"]["tables"]
                                                                       if t["nuclide"] != "Ta181"]), "G1")
        run("hdf5 file not in manifest", lambda r: r["mixture_arm"]["models"]["L"]["hdf5_sha256"].update(Pb208="0" * 64),
            "G1")
        run("cross_sections.xml differs", lambda r: r["mixture_arm"]["models"]["L"].update(
            cross_sections_xml_sha256="0" * 64), "G1")
        run("archive not pinned", lambda r: r["openmc_library"].update(archive_sha256="0" * 64), "G1")
        run("njoy version missing", lambda r: r["openmc_library"].update(njoy_version=None), "G1")
        run("library built with another openmc", lambda r: r["openmc_library"].update(openmc_version="0.16.0"), "G1")
        run("library temperature", lambda r: r["openmc_library"].update(temperature_K=300.0), "G1")
        run("table temperature", lambda r: r["mixture_arm"]["models"]["V"]["regions"][v0]["mixture"].update(
            pointwise_temperatures_K=[600.0]), "G1")
        run("table temperature missing", lambda r: r["mixture_arm"]["models"]["V"]["regions"][v0]["mixture"].pop(
            "pointwise_temperatures_K"), "G1")
        run("wall time missing", lambda r: r["mixture_arm"]["models"]["V"]["wall_s"].pop(v0), "G1")
        run("mixture model missing", lambda r: r["mixture_arm"]["models"].pop("L"), "G1")
        run("dirty mixture tree", lambda r: r["mixture_arm"]["models"]["T"].update(clean_tree=False), "G1")
        run("models at different commits", lambda r: r["mixture_arm"]["models"]["T"].update(git_head="d" * 40), "G1")
        run("p173 check still applies", lambda r: r["environment"].update(clean_tree=False), "G1")
        run("mixture cgroup missing", lambda r: r["environment"].update(
            cgroups=[c for c in r["environment"]["cgroups"] if c["where"] != "actinv_mixture:Z"]), "G1")
        run("forged runner record", lambda r: next(c for c in r["environment"]["cgroups"]
                                                   if c["where"] == "actinv_mixture:Z")["cgroup"].update(
            github_actions="false"), "G1")
        run("a mode ran off the runners", lambda r: next(c for c in r["environment"]["cgroups"]
                                                         if c["where"] == "openmc:V").update(
            cgroup={"memory.max": str(6 << 30), "memory.swap.max": "0"}), "G1")
        run("modes from two workflow runs", lambda r: next(c for c in r["environment"]["cgroups"]
                                                           if c["where"] == "openmc:V")["cgroup"].update(run_id="2"),
            "G1")
        run("modes at two commits", lambda r: next(c for c in r["environment"]["cgroups"]
                                                  if c["where"] == "actinv_mixture:T")["cgroup"].update(sha="d" * 40),
            "G1")
        run("no execution records", lambda r: r["environment"].update(cgroups=[]), "G1")
        run("registration ancestry holds", lambda r: None, None, reg=registration, ancestor=lambda a, b: True)
        run("not a descendant of the registration", lambda r: None, "G1", reg=registration,
            ancestor=lambda a, b: False)
        run("no registration commit", lambda r: None, "G1", reg=[], ancestor=lambda a, b: True)
        # G2
        run("p173 fidelity still applies", lambda r: r["rows"][7].update(r=0.5), "G2")
        run("r_mix does not recompute", lambda r: r["rows"][3].update(r_mix=0.4), "G2")
        run("se_r_mix does not recompute", lambda r: r["rows"][3].update(se_r_mix=0.5), "G2")
        run("R_mixture changed after r_mix", lambda r: r["rows"][4].update(R_mixture=1.2), "G2")
        run("mixture status missing", lambda r: r["rows"][5].pop("mixture_status"), "G2")
        run("mixture not scored without reason", lambda r: r["rows"][6].update(mixture_status="not_scored",
                                                                              mixture_reason=None), "G2")
        run("coverage not recorded", lambda r: r["rows"][8].update(mixture_target_covered=None), "G2")
        run("row list differs", lambda r: r["rows"].pop(), "G2")
        # evaluation does not mutate the record
        trial = fresh()
        snapshot = copy.deepcopy(trial)
        evaluate(trial, g0_args=g0_args, bin_pin=pin)
        if trial != snapshot:
            failures.append("evaluation must not mutate the record")
    print("selftest:", "PASS" if not failures else "FAIL")
    for failure in failures:
        print("  " + failure)
    return not failures


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--record", type=Path, default=RECORD)
    parser.add_argument("--no-write", action="store_true")
    parser.add_argument("--self-test", "--selftest", dest="selftest", action="store_true")
    args = parser.parse_args()
    if args.selftest:
        sys.exit(0 if selftest() else 1)
    record = json.loads(args.record.read_text())
    registration = None if REHEARSAL else registration_commits()
    gates, result, sentences = evaluate(record, registration=registration, is_ancestor=git_is_ancestor)
    passed = all(not problems for problems in gates.values())
    verdict = {
        "protocol": "ACTINV-P204",
        "verdict": "P204-PASS (pending G4, CI on the evidence commit)" if passed else "P204-FAIL",
        "gates": {name: {"pass": not problems, "problems": problems} for name, problems in gates.items()},
        "summary": result,
        "allowed_sentences": sentences,
    }
    for name, problems in gates.items():
        print(f"{name}: {'PASS' if not problems else 'FAIL'}")
        for problem in problems[:20]:
            print(f"  {problem}")
    if args.no_write:
        if VERDICT.is_file():
            recorded = json.loads(VERDICT.read_text())
            if recorded.get("summary") != json.loads(json.dumps(result)) or recorded.get(
                    "allowed_sentences") != sentences:
                print("G3: FAIL (verdict file differs from the recomputed summary)")
                passed = False
    else:
        VERDICT.parent.mkdir(parents=True, exist_ok=True)
        VERDICT.write_text(json.dumps(verdict, indent=1, sort_keys=True, ensure_ascii=False) + "\n")
    if result:
        print(f"outcome: {result['outcome']} (controls {'hold' if result['controls_hold'] else 'FAIL'}; "
              f"{result['capture_rows_not_used']} of {result['capture_rows_listed']} listed capture rows not used)")
    for sentence in sentences:
        print("  " + sentence)
    print(verdict["verdict"] if passed else "P204-FAIL")
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
