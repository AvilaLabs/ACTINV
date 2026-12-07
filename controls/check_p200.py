#!/usr/bin/env python3
"""P200 checker (protocols/ACTINV-P200_PROTOCOL.md). It reads the shipped capture file, the activation library, both
sidecars and the run outputs with its own code (nothing from p200_harness.py or ACTINV). The data readers are P185's
sealed checker, imported unchanged through P198's.

  G0  The protocol's, errorr.py's, harness's and checker's SHA-256 are in protocols/protocol_hash.txt.
  G1  Provenance: 64 artifacts, merge and catalog hashes, the baseline sidecar, the binary at the registration commit,
      bounded scopes, exits, output and problem hashes.
  G2  Processing: 14 sampled nuclides rerun locally match the run's F F^T and the library's MT=102 row.
  G3  The sidecar: the candidate is the baseline plus the appended blocks, bit for bit; skipped and index counts.
  G4  Nothing else changed: nominals and sensitivities bit-identical, bands only widen, unaffected bands identical.
  G5  Every response's added variance equals the checker's s^T C_32 s from the shipped factors.
  G6  Observation (recorded, not gated).
  G7  CI green on the evidence commit (checked after the push, not here).

  python3 controls/check_p200.py              check results/p200_record.json and target/p200-work, write the verdict
  python3 controls/check_p200.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p200.py --selftest
"""
import argparse
import hashlib
import json
import random
import subprocess
import sys
import zipfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import check_p198 as p198  # noqa: E402

p185 = p198.p185
SEALED = ("protocols/ACTINV-P200_PROTOCOL.md", "scripts/mf32/errorr.py", "controls/p200_harness.py",
          "controls/check_p200.py")
RECORD = ROOT / "results" / "p200_record.json"
VERDICT = ROOT / "results" / "p200_verdict.json"
P184_RECORD = ROOT / "results" / "p184_record.json"
TARGETS = ROOT / "scripts" / "mf32" / "targets.json"
WORK = ROOT / "target" / "p200-work"
SCHEMA = "actinv-p200-verdict-1"
RUN_ID = "47671249572"
SHARDS = 64
SEED = 200001
SAMPLE_SIZE = 12
MAX_LINES = 2000
EXTRA = ("n-Co059.tendl", "n-Eu151.tendl")
PINS = dict(p198.PINS, cov_v130="622a62054973ffbf8e08059c5aeefaa15b8534a4ac1f6c5d31c5672ffdf4e859",
            mf32_run=RUN_ID)
RESPONSES = dict(p198.RESPONSES, D=p198.RESPONSES["C"] + ["Eu152"])
CAPTURE = 102
FACTOR_LB = FACTOR_KIND = 32
THERMAL_EV = 0.0253
FACTOR_TOL = 1e-8          # G2: |F F^T - F_ci F_ci^T| over the largest entry
XS_TOL, XS_SHARE = 0.01, 0.98
WIDEN = 1e-12              # G4: variance at least baseline * (1 - WIDEN)
VAR_TOL, VAR_ABS = 1e-9, 1e-30   # G5
sha256 = p185.sha256


# ------------------------------------------------------------------------------------------------------ readers
def manifest_digest(directory):
    """(file count, SHA-256 of the sorted 'relative path TAB SHA-256' listing) of a directory tree."""
    files = {str(p.relative_to(directory)): sha256(p) for p in sorted(directory.rglob("*")) if p.is_file()}
    listing = "".join(f"{name}\t{digest}\n" for name, digest in sorted(files.items()))
    return len(files), hashlib.sha256(listing.encode()).hexdigest()


def read_sidecar(path):
    with zipfile.ZipFile(path) as z:
        return {"comp": p185.npy(z, "components.npy").astype(np.int64), "offsets": p185.npy(z, "grid_offsets.npy"),
                "grids": p185.npy(z, "grid_values.npy"), "values": p185.npy(z, "values.npy")}


def read_rows(path):
    with zipfile.ZipFile(path) as z:
        return p185.npy(z, "rows.npy").astype(np.int64), p185.npy(z, "bounds.npy").astype(float)


def same_bits(a, b):
    a, b = np.ascontiguousarray(a), np.ascontiguousarray(b)
    return a.shape == b.shape and a.dtype == b.dtype and a.tobytes() == b.tobytes()


def pick_sample(records):
    """G2's sample: SAMPLE_SIZE ok nuclides with at most MAX_LINES MF=32 lines drawn with SEED from the sorted file
    names, then Co-59 and Eu-151 if they are not among them."""
    ok = {r["file"]: r for r in records if r["status"] == "ok"}
    chosen = random.Random(SEED).sample(sorted(f for f, r in ok.items() if r["mf32_lines"] <= MAX_LINES), SAMPLE_SIZE)
    for name in EXTRA:
        if name not in ok:
            raise ValueError(f"{name} is not an ok record in the merged report")
        if name not in chosen:
            chosen.append(name)
    return chosen


def appended_blocks(records, target_of, replaced_files):
    """(appended {target: (za, liso)}, skipped {target}, unknown [(za, liso)]): the catalog's ok nuclides, by the
    rule that a target whose MT=102 section P184 replaced is skipped."""
    ok = {(r["za"], r["liso"]): r for r in records if r["status"] == "ok"}
    unknown = sorted(k for k in ok if k not in target_of)
    skipped = {target_of[k] for k, r in ok.items() if k in target_of and r["file"] in replaced_files}
    return {target_of[k]: k for k in ok if k in target_of and target_of[k] not in skipped}, skipped, unknown


# ---------------------------------------------------------------------------------------------------------- G2
def compare_factor(local, ci):
    """Largest |F F^T - F_ci F_ci^T| over the largest entry of the latter; inf when the shapes differ."""
    if local.shape[0] != ci.shape[0]:
        return float("inf")
    a, b = local @ local.T, ci @ ci.T
    scale = float(np.abs(b).max())
    return float(np.abs(a - b).max()) / scale if scale > 0.0 else float(np.abs(a).max())


def library_agreement(xs, sigma):
    """(share of groups where both are positive that agree within XS_TOL, count of those groups)."""
    both = (xs > 0.0) & (sigma > 0.0)
    if not both.any():
        return 0.0, 0
    return float((np.abs(sigma[both] / xs[both] - 1.0) <= XS_TOL).mean()), int(both.sum())


def check_sample(files, merged_records, merged_npz, out_dir, library, target_of):
    """(G2 problems, {file: {...}}) for the sampled evaluations."""
    bad, seen = [], {}
    by_file = {r["file"]: r for r in merged_records}
    with np.load(merged_npz) as merged:
        for name in files:
            r, stem = by_file[name], name.removesuffix(".tendl")
            if not (out_dir / f"{stem}.npz").is_file():
                bad.append(f"{name}: no local output")
                continue
            local_record = json.loads((out_dir / f"{stem}.json").read_text())
            if local_record["status"] != "ok":
                bad.append(f"{name}: local status {local_record['status']}")
                continue
            key = f"{r['za']}_{r['liso']}"
            with np.load(out_dir / f"{stem}.npz") as z:
                first, factor, xs = int(z["first_group"]), z["factor"], z["xs"]
            ci_first, ci = int(merged[f"{key}/first_group"]), merged[f"{key}/factor"]
            err = compare_factor(factor, ci) if first == ci_first else float("inf")
            row = library.base[(target_of[(r["za"], r["liso"])], CAPTURE)]
            sigma = library.sigma[row][first:first + len(xs)]
            share, groups = library_agreement(xs, sigma) if len(sigma) == len(xs) else (0.0, 0)
            seen[name] = {"first_group": first, "ci_first_group": ci_first, "relative_factor_difference": err,
                          "library_share": share, "library_groups": groups, "rank": int(factor.shape[1])}
            if first != ci_first or not err <= FACTOR_TOL:
                bad.append(f"{name}: F F^T differs ({err!r}, first group {first} against {ci_first})")
            if not share >= XS_SHARE:
                bad.append(f"{name}: {100 * share:.2f}% of {groups} groups within {XS_TOL:.0%} of the library")
    return bad, seen


# ---------------------------------------------------------------------------------------------------------- G3
def index_problems(label, comp, index, sha, labels=None):
    """Problems with an index's counts against its npz's components (and, with labels, the per-target MF=32
    labels: {target: 'appended' | 'skipped_irdff'})."""
    bad = []
    if index["sha256_npz"] != sha:
        bad.append(f"{label}: index sha256_npz differs from the file")
    if index["components"] != len(comp):
        bad.append(f"{label}: index components {index['components']}, npz {len(comp)}")
    lbs = {int(lb): comp[:, 3] == lb for lb in np.unique(comp[:, 3])}
    if index["lb_counts"] != {str(lb): int(m.sum()) for lb, m in lbs.items()}:
        bad.append(f"{label}: index lb_counts differ")
    nt = len(index["targets"])
    if len(comp) and comp[:, 0].max() >= nt:
        return bad + [f"{label}: a component names a target past the index"]
    total = np.bincount(comp[:, 0], minlength=nt)
    per_lb = {lb: np.bincount(comp[m][:, 0], minlength=nt) for lb, m in lbs.items()}
    for t, entry in enumerate(index["targets"]):
        if entry["target"] != t or entry["components"] != total[t]:
            bad.append(f"{label}: target {t} components {entry['components']}, npz {int(total[t])}")
        if entry["lb_counts"] != {str(lb): int(c[t]) for lb, c in per_lb.items() if c[t]}:
            bad.append(f"{label}: target {t} lb_counts differ")
        if labels is not None and entry.get("mf32_capture") != labels.get(t):
            bad.append(f"{label}: target {t} mf32_capture {entry.get('mf32_capture')!r}, expected {labels.get(t)!r}")
    return bad


def check_sidecars(base, cand, base_index, cand_index, shas, appended, skipped, load, bounds, catalog_sha, not_ok):
    """G3 problems. base, cand: read_sidecar dicts; appended {target: (za, liso)}; load(za, liso) -> (first group,
    factor); shas: (baseline, candidate) file hashes."""
    bad = []
    nb, nc = len(base["comp"]), len(cand["comp"])
    if nc < nb or not np.array_equal(cand["comp"][:nb], base["comp"]):
        bad.append("the candidate's first components are not the baseline's")
    if len(cand["offsets"]) < len(base["offsets"]) or not np.array_equal(cand["offsets"][:len(base["offsets"])],
                                                                         base["offsets"]):
        bad.append("the baseline's grid offsets are not a prefix of the candidate's")
    if not same_bits(cand["grids"][:len(base["grids"])], base["grids"]):
        bad.append("the baseline's grid values are not a prefix of the candidate's")
    if not same_bits(cand["values"][:len(base["values"])], base["values"]):
        bad.append("the baseline's values are not a prefix of the candidate's")
    if bad:
        return bad
    new = cand["comp"][nb:]
    offsets, grids = cand["offsets"], cand["grids"]
    expected, position = dict(appended), len(base["values"])
    if len(new) != len(expected):
        bad.append(f"{len(new)} appended components, {len(expected)} expected")
    for row in new:
        target, mt, mt1, lb, kind, rg, cg, off, length = (int(v) for v in row)
        label = f"target {target}"
        if (mt, mt1, lb, kind) != (CAPTURE, CAPTURE, FACTOR_LB, FACTOR_KIND) or rg != cg:
            bad.append(f"{label}: appended block is ({mt}, {mt1}) LB {lb} kind {kind}, grids {rg}/{cg}")
        if target not in expected:
            bad.append(f"{label}: appended but not expected")
            continue
        first, factor = load(*expected.pop(target))
        if off != position or length != factor.size:
            bad.append(f"{label}: value offset/length {off}/{length}, expected {position}/{factor.size}")
        position = off + length
        if not same_bits(cand["values"][off:off + length], factor.reshape(-1)):
            bad.append(f"{label}: values differ from the shipped factor")
        if not same_bits(grids[offsets[rg]:offsets[rg + 1]], bounds[first:first + factor.shape[0] + 1]):
            bad.append(f"{label}: grid is not the library's boundaries {first}..{first + factor.shape[0]}")
    if expected:
        bad.append(f"{len(expected)} expected blocks are missing, e.g. targets {sorted(expected)[:5]}")
    if position != len(cand["values"]):
        bad.append("the candidate's values hold more than the blocks")
    labels = {t: "skipped_irdff" for t in skipped} | {t: "appended" for t in appended}
    bad += index_problems("baseline", base["comp"], base_index, shas[0])
    bad += index_problems("candidate", cand["comp"], cand_index, shas[1], labels)
    capture = cand_index.get("mf32_capture") or {}
    want = {"sha256": catalog_sha, "appended": len(appended), "skipped_irdff": len(skipped), "not_ok": not_ok}
    for key, value in want.items():
        if capture.get(key) != value:
            bad.append(f"index mf32_capture.{key} is {capture.get(key)!r}, expected {value!r}")
    return bad


# ---------------------------------------------------------------------------------------------------------- G4
def touches(entry, rows, targets):
    """Does a nonzero sensitivity sit on an MT=102 row (total or state-resolved) of one of the targets?"""
    return any(s["value"] != 0.0 and int(rows[s["parameter"]["library_row"], 1]) == CAPTURE
               and int(rows[s["parameter"]["library_row"], 0]) in targets for s in entry["sensitivities"])


def compare_runs(base, cand, problem, rows, targets):
    """(G4 problems, [response descriptions whose band moved]) for one problem's baseline and candidate."""
    bad, moved = [], []
    bs, cs = p185.responses(base), p185.responses(cand)
    if [x[:2] for x in bs] != [x[:2] for x in cs]:
        return ["steps differ"], moved
    for (i, _, bblock, _), (_, _, cblock, _) in zip(bs, cs):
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
            sb, sc = b["mf33_standard_uncertainty"], c["mf33_standard_uncertainty"]
            if sc * sc < sb * sb * (1.0 - WIDEN):
                bad.append(f"step {i} {name}: variance fell, {sb * sb!r} -> {sc * sc!r}")
            if sb != sc:
                moved.append(f"{problem} step {i} {name}")
                if not touches(c, rows, targets):
                    bad.append(f"step {i} {name}: no MT=102 row of an appended nuclide, but the band moved "
                               f"{sb!r} -> {sc!r}")
    return bad, moved


# ---------------------------------------------------------------------------------------------------------- G5
def block_contribution(phi, entry, rows, sigma_of, factor_of, targets, excluded):
    """s^T C_32 s for one response: for each appended target T (factor F on groups g0..g0+n), the collapsed vector
    u_a[j] = sum_i w_{g0+i} sigma_a[g0+i] F[i, j] of each of its MT=102 rows a (w = phi / sum phi, the spectrum's
    shape, as the collapse normalizes by the total flux), and the sum over j of (sum_a s_a u_a[j])^2."""
    total = phi.sum()
    if total <= 0.0:
        return 0.0
    w = phi / total
    by_target = {}
    for s in entry["sensitivities"]:
        p = s["parameter"]
        row = p["library_row"]
        if (s["value"] == 0.0 or p["spectrum"] != 0 or not p["covariance_covered"]
                or int(rows[row, 1]) != CAPTURE or int(rows[row, 0]) not in targets):
            continue
        by_target.setdefault(int(rows[row, 0]), []).append((row, s["value"]))
    out = 0.0
    for target, items in by_target.items():
        if (target, CAPTURE, CAPTURE) in excluded:
            continue
        first, factor = factor_of(target)
        groups = slice(first, first + factor.shape[0])
        vector = sum(value * sigma_of(row)[groups] for row, value in items) * w[groups]
        out += float(((vector @ factor) ** 2).sum())
    return out


def check_added_variance(library, spec, base, cand, problem, targets, factor_of):
    """(G5 problems, worst relative difference, responses with a nonzero addition) for one problem."""
    phi = p185.spectrum(spec)
    bad, worst, nonzero = [], 0.0, 0
    for (i, _, bblock, _), (_, _, cblock, cwhole) in zip(p185.responses(base), p185.responses(cand)):
        excluded = {(b["target"], min(b["mt"], b["mt1"]), max(b["mt"], b["mt1"])) for b in cwhole["excluded_blocks"]}
        for name in RESPONSES[problem]:
            b, c = bblock.get(f"activity:{name}"), cblock.get(f"activity:{name}")
            if not (isinstance(b, dict) and isinstance(c, dict)):
                continue
            vb, vc = b["mf33_standard_uncertainty"] ** 2, c["mf33_standard_uncertainty"] ** 2
            mine = block_contribution(phi, c, library.rows, lambda row: library.sigma[row], factor_of, targets,
                                      excluded)
            tol = VAR_TOL * vc if vc > 0.0 else VAR_ABS
            diff = abs(mine - (vc - vb))
            if diff > tol:
                bad.append(f"step {i} {name}: s^T C32 s {mine:.9e}, candidate minus baseline {vc - vb:.9e}")
            worst = max(worst, diff / vc if vc > 0.0 else diff)
            nonzero += mine > 0.0
    return bad, worst, nonzero


# ---------------------------------------------------------------------------------------------------------- G6
def thermal_group(bounds):
    return int(np.searchsorted(bounds, THERMAL_EV) - 1)


def mf32_thermal_sd(first, factor, bounds):
    g = thermal_group(bounds)
    return float(np.sqrt((factor[g - first] ** 2).sum())) if 0 <= g - first < factor.shape[0] else None


def irdff_thermal_sd(base, target):
    """The baseline sidecar's relative standard deviation at 0.0253 eV from the target's (MT=102, MT=102) relative
    matrices (LB=1 to 6, square, one grid) added; LB=8/9 blocks are counted but not included. (sd, blocks, lb8)."""
    var, blocks, short = 0.0, 0, 0
    for row in base["comp"][base["comp"][:, 0] == target]:
        _, mt, mt1, _, kind, rg, cg, off, length = (int(v) for v in row)
        if mt != CAPTURE or mt1 != CAPTURE:
            continue
        if kind in (8, 9):
            short += 1
        elif kind == 1 and rg == cg:
            grid = base["grids"][base["offsets"][rg]:base["offsets"][rg + 1]]
            n = len(grid) - 1
            b = int(np.searchsorted(grid, THERMAL_EV, side="right") - 1)
            if 0 <= b < n:
                var += float(base["values"][off:off + length].reshape(n, n)[b, b])
                blocks += 1
    return (float(np.sqrt(var)) if blocks else None), blocks, short


def observation(out, problem):
    """{response: [(t_s, relative sd, parameters with uncovered energies, largest uncovered share)]}."""
    seen = {}
    for _, t, block, _ in p185.responses(out):
        for name in RESPONSES[problem]:
            e = block.get(f"activity:{name}") or {}
            seen.setdefault(name, []).append((t, e.get("relative_standard_uncertainty"),
                                              e.get("parameters_with_uncovered_energies", 0),
                                              e.get("largest_uncovered_rate_fraction", 0.0)))
    return seen


# ---------------------------------------------------------------------------------------------------------- G1
def provenance(record, registration):
    cat, smp, bld, obs = record["catalog"], record["sample"], record["build"], record["observe"]
    parts, merged, shipped = WORK / "parts", WORK / "merged.npz", WORK / "catalog.npz"
    names = sorted(d.name for d in parts.glob("mf32-shard-*") if d.is_dir()) if parts.is_dir() else []
    artifacts_ok = (len(names) == SHARDS and names == sorted(cat["artifacts"]) and all(
        [cat["artifacts"][n]["files"], cat["artifacts"][n]["manifest_sha256"]] == list(manifest_digest(parts / n))
        for n in names))
    merge_ok = (cat["merge"]["exit"] == 0 and cat["catalog"]["exit"] == 0
                and cat["merged_npz_sha256"] == sha256(merged) and cat["catalog_npz_sha256"] == sha256(shipped)
                and cat["merged_json_sha256"] == sha256(merged.with_suffix(".json"))
                and cat["catalog_json_sha256"] == sha256(shipped.with_suffix(".json"))
                and json.loads(merged.with_suffix(".json").read_text())["npz_sha256"] == cat["merged_npz_sha256"]
                and json.loads(shipped.with_suffix(".json").read_text())["merged_npz_sha256"]
                == cat["merged_npz_sha256"])
    candidate, baseline, side = bld["candidate"], bld["baseline"], bld["candidate_sidecar"]
    exe = Path(candidate["binary"])
    runs = obs["runs"]
    expected = sorted(f"{v}_{p}" for v in ("baseline", "candidate") for p in RESPONSES)
    njoy = Path(smp["njoy"]["path"])
    cmd, base_cmd = side["command"], baseline["command"]
    steps = (cat, smp, bld, obs)
    g1 = {
        "pins": record["pins"] == PINS and record["targets_sha256"] == sha256(TARGETS),
        "artifacts": artifacts_ok and cat["download"]["exit"] == 0,
        "merge_and_catalog": merge_ok,
        "registration_commit": bool(registration) and all(s["git_head"] == registration[-1] for s in steps)
        and baseline["stage"]["git_head"] == registration[-1] and candidate["git_head"] == registration[-1],
        "clean_trees": candidate["git_dirty"] == "" and baseline["git_dirty"] == "",
        "binary": candidate["exit"] == 0 and exe.is_file() and sha256(exe) == candidate["binary_sha256"]
        and baseline["binary_sha256"] == candidate["binary_sha256"] == side["binary_sha256"]
        and all(r["binary_sha256"] == candidate["binary_sha256"] for r in runs.values()),
        "baseline_sidecar": baseline["exit"] == 0 and baseline["sidecar_sha256"] == baseline["copy_sha256"]
        == sha256(WORK / "baseline.cov.npz") == PINS["cov_v130"]
        and baseline["index_sha256"] == sha256(WORK / "baseline.cov_index.json"),
        "candidate_sidecar": side["exit"] == 0 and side["sha256"] == sha256(WORK / "candidate.cov.npz")
        and side["index_sha256"] == sha256(WORK / "candidate.cov_index.json")
        and cmd[1] == "build-covariance" and cmd[2:4] == base_cmd[2:4] and cmd[5:5 + len(base_cmd[5:])] == base_cmd[5:]
        and cmd[-2:] == ["--mf32-capture", str(shipped)] and len(cmd) == len(base_cmd) + 2,
        "bounded": all(p185.bounded(s["cgroup"]) for s in steps) and p185.bounded(baseline["cgroup"]),
        "sample": smp["run"]["exit"] == 0 and all(
            sha256(WORK / "sample" / "out" / n) == h for n, h in smp["outputs"].items())
        and sorted(smp["outputs"]) == sorted(p.name for p in (WORK / "sample" / "out").glob("*") if p.is_file())
        and (not njoy.is_file() or sha256(njoy) == smp["njoy"]["sha256"]),
        "runs": sorted(runs) == expected and all(runs[k]["exit"] == 0 for k in expected)
        and all(runs[k]["sidecar_sha256"] == (PINS["cov_v130"] if k.startswith("baseline") else side["sha256"])
                for k in expected),
        "outputs": all(runs[k]["output_sha256"] and sha256(runs[k]["output"]) == runs[k]["output_sha256"]
                       for k in expected) and all(sha256(r["spec"]) == r["spec_sha256"] for r in runs.values()),
    }
    return g1, expected


# ---------------------------------------------------------------------------------------------------------- check
def check():
    record = json.loads(RECORD.read_text())
    gates = {}
    sealed = set((ROOT / "protocols" / "protocol_hash.txt").read_text().splitlines())
    g0 = {path: f"{sha256(ROOT / path)}  {path}" in sealed for path in SEALED}
    gates["G0"] = {"pass": all(g0.values()), **g0}
    registration = subprocess.run(["git", "log", "--diff-filter=A", "--format=%H", "--",
                                   "protocols/ACTINV-P200_PROTOCOL.md"], capture_output=True, text=True,
                                  cwd=ROOT).stdout.split()
    g1, expected = provenance(record, registration)
    gates["G1"] = {"pass": all(g1.values()), **g1}
    if not all(g1.values()):
        return {"schema": SCHEMA, "gates": gates, "verdict": "P200-FAIL", "record_sha256": sha256(RECORD)}

    runs = record["observe"]["runs"]
    specs = {k: json.loads(Path(runs[k]["spec"]).read_text()) for k in expected}
    outs = {k: json.loads(Path(runs[k]["output"]).read_text()) for k in expected}
    lib_path = Path(specs["candidate_A"]["library"]["path"])
    if sha256(lib_path) != PINS["activation"] or any(s["library"]["path"] != str(lib_path) for s in specs.values()):
        raise SystemExit("check_p200: a run's library is not the pinned file")
    activation_index = json.loads(lib_path.with_name(lib_path.stem + "_index.json").read_text())
    if activation_index["sha256_npz"] != PINS["activation"]:
        raise SystemExit("check_p200: the activation index is not the pinned library's")
    target_of = {(t["za"], t["liso"]): i for i, t in enumerate(activation_index["targets"])}
    key_of = {i: k for k, i in target_of.items()}
    catalog_report = json.loads((WORK / "catalog.json").read_text())
    merged_report = json.loads((WORK / "merged.json").read_text())
    p184 = json.loads(P184_RECORD.read_text())["stage"]["replaced"]
    replaced_files = {r["file"] for r in p184 if r["mt"] == CAPTURE}
    appended, skipped, unknown = appended_blocks(catalog_report["records"], target_of, replaced_files)
    cand_index = json.loads((WORK / "candidate.cov_index.json").read_text())
    base_index = json.loads((WORK / "baseline.cov_index.json").read_text())
    rows, bounds = read_rows(lib_path)
    sample_files = pick_sample(merged_report["records"])
    sample_rows = {int(np.flatnonzero((rows[:, 0] == target_of[(r["za"], r["liso"])]) & (rows[:, 1] == CAPTURE)
                                      & (rows[:, 2] == -1))[0])
                   for r in merged_report["records"] if r["file"] in sample_files}
    wanted = set(sample_rows) | {s["parameter"]["library_row"] for out in outs.values()
                                 for _, _, block, _ in p185.responses(out) for e in block.values()
                                 for s in e.get("sensitivities", [])
                                 if int(rows[s["parameter"]["library_row"], 1]) == CAPTURE
                                 and int(rows[s["parameter"]["library_row"], 0]) in appended}
    library = p185.Library(lib_path, wanted)

    # G2
    g2, seen = [], {}
    if record["sample"]["files"] != sample_files:
        g2.append("the record's sample is not the registered draw")
    else:
        g2, seen = check_sample(sample_files, merged_report["records"], WORK / "merged.npz",
                                WORK / "sample" / "out", library, target_of)
    gates["G2"] = {"pass": not g2, "problems": g2[:20], "sample": sample_files, "nuclides": seen}

    # G3
    shipped = np.load(WORK / "catalog.npz")

    def load(za, liso):
        return int(shipped[f"{za}_{liso}/first_group"]), shipped[f"{za}_{liso}/factor"]
    base, cand = read_sidecar(WORK / "baseline.cov.npz"), read_sidecar(WORK / "candidate.cov.npz")
    not_ok = {s: n for s, n in catalog_report["status"].items() if s != "ok"}
    g3 = [f"catalog nuclide {k} has no target in the activation index" for k in unknown]
    g3 += check_sidecars(base, cand, base_index, cand_index,
                         (sha256(WORK / "baseline.cov.npz"), sha256(WORK / "candidate.cov.npz")), appended, skipped,
                         load, bounds, sha256(WORK / "catalog.npz"), not_ok)
    gates["G3"] = {"pass": not g3, "problems": g3[:20], "appended": len(appended), "skipped": len(skipped),
                   "components": [len(base["comp"]), len(cand["comp"])]}

    # G4 and G5
    targets = set(appended)
    g4, g5, moved, worst, nonzero = [], [], [], 0.0, 0
    cache = {}

    def factor_of(target):
        if target not in cache:
            cache[target] = load(*key_of[target])
        return cache[target]
    for problem in RESPONSES:
        bad, hit = compare_runs(outs[f"baseline_{problem}"], outs[f"candidate_{problem}"], problem, library.rows,
                                targets)
        g4 += [f"{problem}: {x}" for x in bad]
        moved += hit
        bad, w, n = check_added_variance(library, specs[f"candidate_{problem}"], outs[f"baseline_{problem}"],
                                         outs[f"candidate_{problem}"], problem, targets, factor_of)
        g5 += [f"{problem}: {x}" for x in bad]
        worst, nonzero = max(worst, w), nonzero + n
    gates["G4"] = {"pass": not g4, "problems": g4[:20], "responses_with_a_moved_band": len(moved)}
    gates["G5"] = {"pass": not g5, "problems": g5[:20], "worst_relative_difference": worst,
                   "responses_with_an_addition": nonzero}

    # G6
    kept_replaced = sorted(target_of[(r["za"], r["liso"])] for r in catalog_report["records"]
                           if r["status"] == "ok" and r["file"] in replaced_files
                           and (r["za"], r["liso"]) in target_of)
    thermal = {}
    for t in kept_replaced:
        first, factor = load(*key_of[t])
        sd, blocks, short = irdff_thermal_sd(base, t)
        thermal[activation_index["targets"][t]["file"]] = {
            "mf32_relative_sd": mf32_thermal_sd(first, factor, bounds),
            "irdff_lb1to6_relative_sd": sd, "irdff_lb1to6_blocks": blocks, "irdff_lb8_9_blocks_not_included": short}
    observed = {k: observation(outs[k], k[-1]) for k in expected}
    removed = [r.get("groups_removed", 0) for r in catalog_report["records"]]
    gates["G6"] = {"pass": True, "catalog_status": catalog_report["status"],
                   "groups_removed": sum(removed), "nuclides_with_groups_removed": sum(1 for n in removed if n),
                   "catalog_npz_bytes": record["catalog"]["catalog_npz_bytes"],
                   "kept_among_replaced_capture": len(kept_replaced), "thermal_sd": thermal,
                   "responses": observed}
    gates["G7"] = {"pass": None, "note": "CI green on the evidence commit, checked after the push"}
    verdict = {"schema": SCHEMA, "gates": gates, "record_sha256": sha256(RECORD)}
    passed = all(gates[g]["pass"] for g in ("G0", "G1", "G2", "G3", "G4", "G5", "G6"))
    verdict["verdict"] = "P200-PASS (pending G7)" if passed else "P200-FAIL"
    if passed:
        verdict["allowed_sentences"] = sentences(len(appended), observed)
    return verdict


def sentences(n, observed):
    a = observed["baseline_D"]["Eu152"][0][1]
    b = observed["candidate_D"]["Eu152"][0][1]
    return [
        "ACTINV's default covariance data (catalog 1.4.0) include TENDL-2025's resonance-range capture covariances "
        f"(MF=32), processed with NJOY's ERRORR, for {n} of its 2,850 evaluations.",
        "For Learn ACTINV's steel bracket with 0.1 wt% cobalt and 0.1 wt% europium after 30 days in its moderated "
        f"field, the cross-section part of the relative standard deviation of the Eu-152 activity is {100 * b:.3g}% "
        f"with them and {100 * a:.3g}% without.",
    ]


# ---------------------------------------------------------------------------------------------------- selftest
def selftest():
    rng = np.random.default_rng(200)
    # G5: the collapse formula against an explicit dense F F^T quadratic form, on a tiny problem with two rows of
    # one target (a total and a state-resolved row), a second target that is not appended, and a flux shape
    bounds = np.array([1.0, 2.0, 4.0, 8.0, 16.0, 32.0])
    phi = np.array([0.0, 3.0, 1.0, 2.0, 5.0])
    first, factor = 1, rng.normal(size=(3, 2))
    rows = np.array([[0, 102, -1, -1, 0], [0, 102, 5, 1, 10], [0, 16, -1, -1, 0], [1, 102, -1, -1, 0]])
    sigma = {0: rng.uniform(1, 2, 5), 1: rng.uniform(0, 1, 5), 2: rng.uniform(1, 2, 5), 3: rng.uniform(1, 2, 5)}
    param = lambda row, covered=True, spectrum=0: {"library_row": row, "covariance_covered": covered,
                                                   "spectrum": spectrum}
    entry = {"sensitivities": [{"parameter": param(0), "value": 0.7}, {"parameter": param(1), "value": -0.4},
                               {"parameter": param(2), "value": 9.0}, {"parameter": param(3), "value": 5.0}]}
    mine = block_contribution(phi, entry, rows, lambda r: sigma[r], lambda t: (first, factor), {0}, set())
    w = phi / phi.sum()
    g = slice(first, first + 3)
    s = 0.7 * sigma[0][g] * w[g] - 0.4 * sigma[1][g] * w[g]
    assert abs(mine - s @ (factor @ factor.T) @ s) <= 1e-14 * abs(mine), (mine, s @ (factor @ factor.T) @ s)
    assert mine > 0.0
    assert block_contribution(phi, entry, rows, lambda r: sigma[r], lambda t: (first, factor), {0}, {(0, 102, 102)}) == 0.0
    assert block_contribution(phi, entry, rows, lambda r: sigma[r], lambda t: (first, factor), {2}, set()) == 0.0
    entry["sensitivities"][0]["parameter"] = param(0, covered=False)
    uncovered = block_contribution(phi, entry, rows, lambda r: sigma[r], lambda t: (first, factor), {0}, set())
    assert abs(uncovered - (0.4 * sigma[1][g] * w[g]) @ (factor @ factor.T) @ (0.4 * sigma[1][g] * w[g])) < 1e-14
    assert block_contribution(np.zeros(5), entry, rows, lambda r: sigma[r], lambda t: (first, factor), {0}, set()) == 0.0

    # G4: comparisons on synthetic outputs
    def out(sd, nominal=2.0, sens=((0, 0.5), (3, 1.0))):
        block = {"activity:A1": {"nominal": nominal, "mf33_standard_uncertainty": sd, "sensitivities": [
            {"parameter": {"library_row": r}, "value": v} for r, v in sens]}}
        return {"steps": [{"t_s": 10.0, "uncertainty": {"responses": block}}]}
    RESPONSES["T"] = ["A1"]
    try:
        assert compare_runs(out(0.1), out(0.1), "T", rows, {1})[0] == []                       # unchanged, untouched
        assert compare_runs(out(0.1), out(0.2), "T", rows, {0})[0] == []                       # widened on row 0
        assert len(compare_runs(out(0.1), out(0.2), "T", rows, {7})[0]) == 1                   # moved untouched band
        assert len(compare_runs(out(0.2), out(0.1), "T", rows, {0})[0]) == 1                   # narrowed
        assert len(compare_runs(out(0.1), out(0.1, nominal=2.0000001), "T", rows, {0})[0]) == 1
        assert len(compare_runs(out(0.1), out(0.1, sens=((0, 0.5), (3, 1.0000001))), "T", rows, {0})[0]) == 1
        assert compare_runs(out(0.1), out(0.1 * (1 - 1e-14)), "T", rows, {0})[0] == []         # rounding is allowed
        # a response on a row of another target's MT=102 does not count as touching target 0
        assert not touches(out(0.1, sens=((3, 1.0),))["steps"][0]["uncertainty"]["responses"]["activity:A1"], rows, {0})
        assert touches(out(0.1, sens=((1, 1.0),))["steps"][0]["uncertainty"]["responses"]["activity:A1"], rows, {0})
        assert not touches(out(0.1, sens=((1, 0.0),))["steps"][0]["uncertainty"]["responses"]["activity:A1"], rows, {0})
        assert not touches(out(0.1, sens=((2, 1.0),))["steps"][0]["uncertainty"]["responses"]["activity:A1"], rows, {0})
    finally:
        del RESPONSES["T"]

    # G3: baseline plus appended blocks
    grids = np.array([1.0, 2.0, 4.0, 8.0, 16.0, 32.0])
    base = {"comp": np.array([[0, 102, 102, 5, 1, 0, 0, 0, 4], [1, 16, 16, 8, 8, 1, 1, 4, 2]], dtype=np.int64),
            "offsets": np.array([0, 3, 6]), "grids": np.array([1.0, 2.0, 4.0, 1.0, 2.0, 3.0]),
            "values": np.array([1.0, 0.0, 0.0, 1.0, 0.5, 0.5])}
    f2, f3 = np.array([[1.0, 2.0], [3.0, 4.0]]), np.array([[0.5], [0.25], [0.125]])
    cand = {"comp": np.vstack([base["comp"], [[2, 102, 102, 32, 32, 2, 2, 6, 4]], [[3, 102, 102, 32, 32, 3, 3, 10, 3]]]),
            "offsets": np.array([0, 3, 6, 9, 13]), "grids": np.concatenate([base["grids"], grids[0:3], grids[1:5]]),
            "values": np.concatenate([base["values"], f2.reshape(-1), f3.reshape(-1)])}
    catalog = {(100, 0): (0, f2), (101, 0): (1, f3)}
    appended, skip = {2: (100, 0), 3: (101, 0)}, {1}

    def idx(comp, labels=None, sha="s"):
        lb = {}
        for c in comp[:, 3]:
            lb[str(int(c))] = lb.get(str(int(c)), 0) + 1
        targets = [{"target": t, "components": int((comp[:, 0] == t).sum()),
                    "lb_counts": {str(int(lb_)): int(((comp[:, 0] == t) & (comp[:, 3] == lb_)).sum())
                                  for lb_ in np.unique(comp[comp[:, 0] == t][:, 3])}} for t in range(4)]
        for t, label in (labels or {}).items():
            targets[t]["mf32_capture"] = label
        return {"sha256_npz": sha, "components": len(comp), "lb_counts": lb, "targets": targets}
    labels = {1: "skipped_irdff", 2: "appended", 3: "appended"}
    cand_index = idx(cand["comp"], labels, "c") | {"mf32_capture": {"sha256": "cat", "appended": 2, "skipped_irdff": 1,
                                                                    "not_ok": {"error": 3}}}
    base_index = idx(base["comp"], None, "b")
    # the grid of target 3 is bounds[1:5]; target 2's is bounds[0:3]
    cand["grids"][-4:] = grids[1:5]
    run = lambda c=cand, ci=cand_index, **kw: check_sidecars(
        base, c, base_index, ci, ("b", "c"), kw.get("appended", appended), skip, lambda za, li: catalog[(za, li)],
        grids, "cat", {"error": 3})
    # the synthetic bounds have six edges; target 3's block would need rows 1..4 of five groups
    assert run() == [], run()
    broken = dict(cand, values=cand["values"].copy())
    broken["values"][1] = 9.0
    assert any("prefix" in p for p in run(broken))
    broken = dict(cand, comp=cand["comp"].copy())
    broken["comp"][0, 8] = 5
    assert any("components" in p for p in run(broken))
    broken = dict(cand, comp=cand["comp"].copy())
    broken["comp"][3, 3] = 8
    assert any("LB" in p for p in run(broken))
    broken = dict(cand, values=cand["values"].copy())
    broken["values"][-1] = 0.2
    assert any("differ from the shipped" in p for p in run(broken))
    broken = dict(cand, grids=cand["grids"].copy())
    broken["grids"][-1] = 17.0
    assert any("boundaries" in p for p in run(broken))
    assert any("not expected" in p or "missing" in p for p in run(appended={2: (100, 0)}))
    assert any("missing" in p for p in run(appended={2: (100, 0), 3: (101, 0), 0: (100, 0)}))
    bad_index = dict(cand_index, components=7)
    assert any("components" in p for p in run(ci=bad_index))
    bad_labels = idx(cand["comp"], {1: "appended", 2: "appended", 3: "appended"}, "c") | {
        "mf32_capture": cand_index["mf32_capture"]}
    assert any("mf32_capture" in p for p in run(ci=bad_labels))
    short = dict(cand, comp=cand["comp"][:3])
    assert any("expected" in p or "missing" in p for p in run(short, idx(short["comp"], None, "c")))
    assert not same_bits(np.array([0.0]), np.array([-0.0])) and same_bits(np.array([1.5]), np.array([1.5]))
    # skipped nuclides are the kept ones among P184's replaced MT=102 reactions
    records = [{"za": 100, "liso": 0, "status": "ok", "file": "a"}, {"za": 101, "liso": 0, "status": "ok", "file": "b"},
               {"za": 102, "liso": 0, "status": "error", "file": "c"}, {"za": 103, "liso": 0, "status": "ok", "file": "d"}]
    got = appended_blocks(records, {(100, 0): 0, (101, 0): 1, (102, 0): 2}, {"b", "c"})
    assert got == ({0: (100, 0)}, {1}, [(103, 0)]), got

    # G2
    a = rng.normal(size=(6, 3))
    assert compare_factor(a, a @ np.linalg.qr(rng.normal(size=(3, 3)))[0]) < 1e-14   # same F F^T, other basis
    assert compare_factor(a, a * 1.001) > FACTOR_TOL and compare_factor(a, a[:5]) == float("inf")
    share, groups = library_agreement(np.array([1.0, 2.0, 0.0, 4.0]), np.array([1.005, 2.5, 1.0, 4.0]))
    assert abs(share - 2 / 3) < 1e-15 and groups == 3
    assert library_agreement(np.zeros(2), np.ones(2)) == (0.0, 0)
    recs = [{"file": f"n-X{i:03d}.tendl", "status": "ok", "mf32_lines": 10 * i} for i in range(1, 60)]
    recs += [{"file": n, "status": "ok", "mf32_lines": 9999} for n in EXTRA]
    sample = pick_sample(recs)
    assert sample == pick_sample(recs[::-1]) and sample[-2:] == list(EXTRA) and len(sample) == SAMPLE_SIZE + 2
    assert sample[:SAMPLE_SIZE] == random.Random(SEED).sample(sorted(r["file"] for r in recs[:59]), SAMPLE_SIZE)

    # G6
    assert thermal_group(np.array([1e-5, 0.01, 0.05, 1.0])) == 1
    assert abs(mf32_thermal_sd(0, np.array([[0.0, 0.0], [3.0, 4.0]]), np.array([1e-5, 0.01, 0.05, 1.0])) - 5.0) < 1e-15
    assert mf32_thermal_sd(2, f2, np.array([1e-5, 0.01, 0.05, 1.0])) is None
    ir = {"comp": np.array([[0, 102, 102, 5, 1, 0, 0, 0, 4], [0, 102, 102, 8, 8, 1, 1, 4, 2]], dtype=np.int64),
          "offsets": np.array([0, 3, 6]), "grids": np.array([0.001, 0.01, 0.1, 0.001, 0.01, 0.1]),
          "values": np.array([0.01, 0.0, 0.0, 0.04, 0.5, 0.5])}
    sd, blocks, short = irdff_thermal_sd(ir, 0)
    assert abs(sd - 0.2) < 1e-15 and (blocks, short) == (1, 1) and irdff_thermal_sd(ir, 1) == (None, 0, 0)
    sentence = sentences(2791, {"baseline_D": {"Eu152": [(1.0, 0.0002)]}, "candidate_D": {"Eu152": [(1.0, 0.0465)]}})
    assert "2791 of its 2,850" in sentence[0] and "4.65% with them and 0.02% without" in sentence[1], sentence
    p198.selftest()
    print("check_p200 selftest: PASS")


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
