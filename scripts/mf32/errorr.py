#!/usr/bin/env python3
"""Process TENDL-2025's MF=32 resonance-parameter covariances into 709-group capture covariances with NJOY ERRORR.

ACTINV's MF=33 sidecar has no capture uncertainty in the resonance range: TENDL puts it in MF=32, as resonance
parameter covariances. NJOY's ERRORR turns those into group covariances (its 1% sensitivity method). For each
evaluation this script runs ERRORR twice, on the evaluation as published and with MF=32 hidden, and keeps the
difference: the resonance parameters' own contribution to the capture (MT=102) covariance, relative to the group
cross section, on the CCFE-709 groups up to the evaluation's top energy. That difference is what ACTINV will add to
its MF=33 covariance. It is stored as a factor F (groups x rank), with the relative covariance F F^T, keeping the
eigenvalues above 1e-10 of the largest.

    errorr.py plan --shards N --out plan.json                          split the evaluations into N shards
    errorr.py extract --archive TENDL-n.tgz --plan plan.json --shard 7 --out DIR   one shard's evaluations, verified
    errorr.py run --shard DIR --out OUT [--jobs 4]                     ERRORR on a directory of evaluations
    errorr.py merge --parts DIR... --out FILE.npz                  every nuclide's factor, with a report
    errorr.py catalog --merged FILE.npz --out CATALOG.npz              the file ACTINV ships, by the rules below

`catalog` keeps a nuclide only if its difference is close to positive semi-definite (the negative eigenvalues it
dropped are at most NEGATIVE_SHARE_LIMIT of the kept ones); removes each group whose relative standard deviation
exceeds GROUP_SD_LIMIT (where the evaluation's capture cross section is so small that a first-order covariance
means nothing: ACTINV reports the group's rate as uncovered); and keeps the fewest factor columns, largest first,
that hold every group's standard deviation within SD_TRUNCATION of the full factor's.

`targets.json` beside this script lists the evaluations (data catalog 1.3.0's covariance index) with their SHA-256.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGETS = HERE / "targets.json"
GROUPS = ROOT / "crates" / "actinv-data" / "data" / "fispact_709_groups.json"
EIGEN_FLOOR = 1e-10
NEGATIVE_SHARE_LIMIT = 1e-3
GROUP_SD_LIMIT = 1.0
SD_TRUNCATION = 1e-3
TEMPERATURE = 293.6


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    return h.hexdigest()


def boundaries() -> np.ndarray:
    data = json.loads(GROUPS.read_text())
    values = data if isinstance(data, list) else next(v for v in data.values() if isinstance(v, list))
    return np.sort(np.asarray(values, dtype=float))


# --- prepare ---------------------------------------------------------------------------------------------------


def cost(target: dict) -> float:
    """A job-size estimate in seconds: Co-59 (493 MF=32 lines) took 230 s, and time grows faster than the lines."""
    return 230.0 * (max(target["mf32_lines"], 50) / 493.0) ** 1.4


def plan(shards: int, out: Path) -> None:
    """Split the evaluations into shards, longest first into the least-loaded one."""
    targets = json.loads(TARGETS.read_text())["targets"]
    loads = [[0.0, i, []] for i in range(shards)]
    for t in sorted(targets, key=cost, reverse=True):
        slot = min(loads)
        slot[0] += cost(t)
        slot[2].append(t["file"])
    shards_out = [{"shard": i, "estimated_s": round(load), "files": sorted(files)}
                  for load, i, files in sorted(loads, key=lambda s: s[1])]
    out.write_text(json.dumps({"shards": shards_out}, indent=1) + "\n")
    print(json.dumps({"shards": shards, "max_estimated_h": round(max(s["estimated_s"] for s in shards_out) / 3600, 2),
                      "total_estimated_h": round(sum(s["estimated_s"] for s in shards_out) / 3600, 1)}))


def extract(archive: Path, plan_file: Path, shard: int, out: Path) -> None:
    """One shard's evaluations from the pinned archive, repaired as P10 Amendment D says and checked against the
    covariance index's SHA-256."""
    spec = json.loads(TARGETS.read_text())
    want = spec["archive"]
    if archive.stat().st_size != want["bytes"] or sha256(archive) != want["sha256"]:
        raise SystemExit(f"{archive} is not the pinned TENDL-n.tgz")
    targets = {t["file"]: t for t in spec["targets"]}
    names = set(json.loads(plan_file.read_text())["shards"][shard]["files"])
    out.mkdir(parents=True, exist_ok=False)
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            if member.isfile() and Path(member.name).name in names:
                member.name = Path(member.name).name
                tar.extract(member, out, filter="data")
    for name in sorted(names):
        path = out / name
        if not path.is_file():
            raise SystemExit(f"{name} is not in the archive")
        if sha256(path) != targets[name]["source_sha256"]:
            lines = path.read_text().splitlines(keepends=True)
            for r in spec["repairs"]:
                line = lines[r["line"] - 1]
                if int(line[66:70]) == r["mat"] and line[55:66].strip() == r["original_field"]:
                    lines[r["line"] - 1] = line[:55] + r["replacement_field"].rjust(11) + line[66:]
            path.write_text("".join(lines))
            if sha256(path) != targets[name]["source_sha256"]:
                raise SystemExit(f"{name} does not match the covariance index after the P10 Amendment D repairs")
    print(f"shard {shard}: {len(names)} evaluations verified")


# --- run -------------------------------------------------------------------------------------------------------


def endf_float(text: str) -> float:
    text = text.strip()
    if not text:
        return 0.0
    m = re.match(r"^([+-]?[\d.]+)([+-]\d+)$", text)
    return float(f"{m.group(1)}e{m.group(2)}") if m else float(text)


def fields(line: str) -> list[float]:
    return [endf_float(line[i:i + 11]) for i in range(0, 66, 11)]


def emax(evaluation: Path) -> float:
    """EMAX from the MF=1/MT=451 header (its third record)."""
    with evaluation.open() as f:
        records = [line for _, line in zip(range(6), f)]
    head = [line for line in records if line[70:72].strip() == "1" and line[72:75].strip() == "451"]
    return endf_float(head[2][11:22])


def hide_mf32(src: Path, dst: Path) -> None:
    """The evaluation without MF=32: its sections dropped and its dictionary entry pointed at MF=31/MT=999, a
    section no NJOY module looks for, so the dictionary keeps its length."""
    out = []
    with src.open() as f:
        for line in f:
            mf = line[70:72].strip()
            if mf == "32":
                continue
            if (mf == "1" and line[72:75].strip() == "451" and line[:22].strip() == ""
                    and line[22:33].strip() == "32" and line[33:44].strip() == "151"):
                line = line[:22] + "31".rjust(11) + "999".rjust(11) + line[44:]
            out.append(line)
    dst.write_text("".join(out))


def deck(mat: int, bounds: np.ndarray, mts: list[int]) -> str:
    rows = [" ".join(f"{v:.17E}" for v in bounds[i:i + 6]) for i in range(0, len(bounds), 6)]
    n = len(bounds) - 1
    return "\n".join([
        "moder", "20 -21 /",
        "reconr", "-21 -22 /", "'ACTINV MF=32 capture covariance' /", f"{mat} 0 0 /", "0.001 /", "0 /",
        "broadr", "-21 -22 -23 /", f"{mat} 1 0 0 0 /", "0.001 /", f"{TEMPERATURE} /", "0 /",
        "groupr", "-21 -23 0 -24 /", f"{mat} 1 0 2 1 1 1 0 /", "'ACTINV MF=32 capture covariance' /",
        f"{TEMPERATURE} /", "1.0E10 /", f"{n} /", *rows,
        *[f"3 {mt} /" for mt in mts], "0 /", "0 /",
        "errorr", "-21 -23 -24 34 0 0 /", f"{mat} 1 2 0 0 /", f"0 {TEMPERATURE} /", "0 33 1 1 -1 /",
        f"{n} /", *rows, "stop", "",
    ])


def read_errorr(tape: Path, mt: int) -> tuple[np.ndarray, np.ndarray]:
    """(group cross sections, absolute MT x MT covariance) from ERRORR's formatted output."""
    lines = tape.read_text().splitlines()
    xs: list[float] = []
    groups = None
    i = 0
    while i < len(lines):
        line = lines[i]
        mf, this = line[70:72].strip(), line[72:75].strip()
        if mf == "3" and this == str(mt) and not xs:
            groups = int(fields(line)[4])
            i += 1
            while len(xs) < groups:
                xs.extend(fields(lines[i]))
                i += 1
            xs = xs[:groups]
            continue
        if mf == "33" and this == str(mt) and groups:
            subsections = int(fields(line)[5])
            i += 1
            for _ in range(subsections):
                head = fields(lines[i])
                mt1 = int(head[3])
                i += 1
                cov = np.zeros((groups, groups))
                rows_seen = 0
                while rows_seen < groups:
                    h = fields(lines[i])
                    count, first, row = int(h[2]), int(h[3]), int(h[5])
                    i += 1
                    vals: list[float] = []
                    while len(vals) < count:
                        vals.extend(fields(lines[i]))
                        i += 1
                    if count:
                        cov[row - 1, first - 1:first - 1 + count] = vals[:count]
                    rows_seen = row
                if mt1 == mt:
                    return np.asarray(xs), cov
            continue
        i += 1
    raise RuntimeError(f"no MT={mt} covariance in {tape}")


def njoy(evaluation: Path, mat: int, bounds: np.ndarray, work: Path, binary: str, timeout: float) -> Path:
    work.mkdir(parents=True)
    os.symlink(evaluation.resolve(), work / "tape20")
    (work / "input").write_text(deck(mat, bounds, [102]))
    with (work / "input").open() as stdin, (work / "log").open("w") as log:
        subprocess.run([binary], stdin=stdin, stdout=log, stderr=subprocess.STDOUT, cwd=work,
                       timeout=timeout, check=True)
    return work / "tape34"


def one(evaluation: Path, target: dict, out: Path, binary: str, timeout: float) -> dict:
    name = evaluation.name.removesuffix(".tendl")
    record = {"file": evaluation.name, "za": target["za"], "liso": target["liso"], "mat": target["mat"],
              "mf32_lines": target["mf32_lines"]}
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix=f"{name}-", dir=out) as tmp:
        tmp = Path(tmp)
        try:
            top = emax(evaluation)
            bounds = boundaries()
            bounds = bounds[bounds <= top * (1 + 1e-12)]
            if not math.isclose(bounds[-1], top, rel_tol=1e-9):
                raise RuntimeError(f"EMAX {top} eV is not a CCFE-709 boundary")
            hidden = tmp / "hidden.endf"
            hide_mf32(evaluation, hidden)
            with ThreadPoolExecutor(2) as pair:
                full_tape = pair.submit(njoy, evaluation, target["mat"], bounds, tmp / "full", binary, timeout)
                base_tape = pair.submit(njoy, hidden, target["mat"], bounds, tmp / "base", binary, timeout)
                xs, full = read_errorr(full_tape.result(), 102)
                xs0, base = read_errorr(base_tape.result(), 102)
            if not np.array_equal(xs, xs0):
                raise RuntimeError("the group cross sections differ without MF=32")
            if not (np.all(np.isfinite(full)) and np.all(np.isfinite(base))):
                raise RuntimeError("ERRORR wrote a non-finite covariance")
            delta = full - base
            safe = np.where(xs > 0, xs, 1.0)
            rel = delta / np.outer(safe, safe)
            rel[xs <= 0, :] = 0.0
            rel[:, xs <= 0] = 0.0
            rel = 0.5 * (rel + rel.T)
            live = np.flatnonzero(np.abs(rel).sum(axis=1) > 0)
            if live.size == 0:
                record.update(status="no_contribution", seconds=round(time.monotonic() - started, 1))
            else:
                lo, hi = int(live[0]), int(live[-1]) + 1
                w, v = np.linalg.eigh(rel[lo:hi, lo:hi])
                keep = w > EIGEN_FLOOR * w.max()
                factor = v[:, keep] * np.sqrt(w[keep])
                dropped_negative = float(-w[w < 0].sum() / w[keep].sum()) if np.any(w < 0) else 0.0
                np.savez_compressed(out / f"{name}.npz", first_group=np.int64(lo), factor=factor, xs=xs[lo:hi])
                g_thermal = int(np.searchsorted(bounds, 0.0253) - 1)
                sd = np.sqrt(np.clip(np.diag(rel), 0, None))
                record.update(status="ok", first_group=lo, groups=hi - lo, rank=int(keep.sum()),
                              thermal_relative_sd=float(sd[g_thermal]), max_relative_sd=float(sd.max()),
                              negative_eigen_share=dropped_negative,
                              seconds=round(time.monotonic() - started, 1))
        except subprocess.TimeoutExpired:
            record.update(status="timeout", seconds=round(time.monotonic() - started, 1))
        except Exception as error:  # one evaluation's failure is reported, not fatal to its shard
            tail = ""
            for log in sorted(tmp.glob("*/log")):
                tail = log.read_text()[-600:]
            record.update(status="error", error=str(error)[:400], log_tail=tail,
                          seconds=round(time.monotonic() - started, 1))
    (out / f"{name}.json").write_text(json.dumps(record) + "\n")
    return record


def run(shard: Path, out: Path, jobs: int, binary: str, timeout: float) -> None:
    targets = {t["file"]: t for t in json.loads(TARGETS.read_text())["targets"]}
    out.mkdir(parents=True, exist_ok=True)
    files = sorted(shard.glob("*.tendl"), key=lambda p: -cost(targets[p.name]))
    with ThreadPoolExecutor(jobs) as pool:
        for r in pool.map(lambda p: one(p, targets[p.name], out, binary, timeout), files):
            print(f"{r['status']:16} {r['file']:22} {r.get('seconds', 0):8.1f} s  rank {r.get('rank', '-')}",
                  flush=True)


# --- merge -----------------------------------------------------------------------------------------------------


def merge(parts: list[Path], out: Path) -> None:
    """One archive for `actinv build-covariance --mf32-capture`: each nuclide's `ZA_LISO/first_group` and
    `ZA_LISO/factor`, and `group_bounds`, the CCFE-709 boundaries the group numbers count (ascending eV). Each
    record names its evaluation's SHA-256, which the build checks against the covariance target's."""
    shas = {t["file"]: t["source_sha256"] for t in json.loads(TARGETS.read_text())["targets"]}
    records, arrays = [], {"group_bounds": boundaries()}
    for part in parts:
        for j in sorted(part.rglob("*.json")):
            r = json.loads(j.read_text())
            if "status" not in r:
                continue
            r["source_sha256"] = shas[r["file"]]
            records.append(r)
            if r["status"] == "ok":
                with np.load(j.with_suffix(".npz")) as z:
                    key = f"{r['za']}_{r['liso']}"
                    arrays[f"{key}/first_group"] = z["first_group"]
                    arrays[f"{key}/factor"] = np.ascontiguousarray(z["factor"])
    records.sort(key=lambda r: (r["za"], r["liso"]))
    np.savez_compressed(out, **arrays)
    counts: dict[str, int] = {}
    for r in records:
        counts[r["status"]] = counts.get(r["status"], 0) + 1
    report = {"nuclides": len(records), "status": counts, "npz_sha256": sha256(out), "records": records}
    out.with_suffix(".json").write_text(json.dumps(report, indent=1) + "\n")
    print(json.dumps({k: report[k] for k in ("nuclides", "status", "npz_sha256")}))
    if len(records) != len(json.loads(TARGETS.read_text())["targets"]):
        raise SystemExit("some evaluations have no record")


def catalog_factor(factor: np.ndarray) -> tuple[np.ndarray, int]:
    """The shipped factor: groups above GROUP_SD_LIMIT zeroed, then the fewest columns, largest first, that keep
    every remaining group's standard deviation within SD_TRUNCATION. Returns it with the number of groups removed."""
    sd = np.sqrt((factor**2).sum(axis=1))
    removed = sd > GROUP_SD_LIMIT
    kept = np.where(removed[:, None], 0.0, factor)
    kept = kept[:, np.argsort(-(kept**2).sum(axis=0), kind="stable")]
    variance = (kept**2).sum(axis=1)
    live = variance > 0
    if not live.any():
        return kept[:, :0], int(removed.sum())
    partial = np.cumsum(kept[live] ** 2, axis=1)
    enough = np.all(np.sqrt(partial / variance[live, None]) >= 1.0 - SD_TRUNCATION, axis=0)
    columns = int(np.argmax(enough)) + 1
    return np.ascontiguousarray(kept[:, :columns]), int(removed.sum())


def catalog(merged: Path, out: Path) -> None:
    """The shipped capture file from `merge`'s output, by the rules in the module docstring."""
    report = json.loads(merged.with_suffix(".json").read_text())
    if report["npz_sha256"] != sha256(merged):
        raise SystemExit(f"{merged} does not match its report")
    records, arrays = [], {}
    with np.load(merged) as z:
        arrays["group_bounds"] = z["group_bounds"]
        for r in report["records"]:
            r = dict(r)
            if r["status"] == "ok" and r["negative_eigen_share"] > NEGATIVE_SHARE_LIMIT:
                r.update(status="excluded_negative", merged_status="ok")
            elif r["status"] == "ok":
                key = f"{r['za']}_{r['liso']}"
                factor, removed = catalog_factor(z[f"{key}/factor"])
                r.update(groups_removed=removed, merged_rank=r["rank"], rank=int(factor.shape[1]))
                if factor.shape[1] == 0:
                    r.update(status="excluded_all_groups", merged_status="ok")
                else:
                    arrays[f"{key}/first_group"] = z[f"{key}/first_group"]
                    arrays[f"{key}/factor"] = factor
            records.append(r)
    np.savez_compressed(out, **arrays)
    counts: dict[str, int] = {}
    for r in records:
        counts[r["status"]] = counts.get(r["status"], 0) + 1
    result = {"nuclides": len(records), "status": counts, "npz_sha256": sha256(out), "merged_npz_sha256":
              report["npz_sha256"], "rules": {"negative_share_limit": NEGATIVE_SHARE_LIMIT, "group_sd_limit":
              GROUP_SD_LIMIT, "sd_truncation": SD_TRUNCATION}, "records": records}
    out.with_suffix(".json").write_text(json.dumps(result, indent=1) + "\n")
    print(json.dumps({k: result[k] for k in ("nuclides", "status", "npz_sha256")}))


def main(argv: list[str] | None = None) -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="action", required=True)
    a = sub.add_parser("plan")
    a.add_argument("--shards", type=int, required=True)
    a.add_argument("--out", type=Path, required=True)
    x = sub.add_parser("extract")
    x.add_argument("--archive", type=Path, required=True)
    x.add_argument("--plan", type=Path, required=True)
    x.add_argument("--shard", type=int, required=True)
    x.add_argument("--out", type=Path, required=True)
    b = sub.add_parser("run")
    b.add_argument("--shard", type=Path, required=True)
    b.add_argument("--out", type=Path, required=True)
    b.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    b.add_argument("--njoy", default=shutil.which("njoy") or "njoy")
    b.add_argument("--timeout", type=float, default=5 * 3600, help="seconds per NJOY run")
    c = sub.add_parser("merge")
    c.add_argument("--parts", type=Path, nargs="+", required=True)
    c.add_argument("--out", type=Path, required=True)
    k = sub.add_parser("catalog")
    k.add_argument("--merged", type=Path, required=True)
    k.add_argument("--out", type=Path, required=True)
    args = p.parse_args(argv)
    if args.action == "plan":
        plan(args.shards, args.out)
    elif args.action == "extract":
        extract(args.archive, args.plan, args.shard, args.out)
    elif args.action == "run":
        run(args.shard, args.out, args.jobs, args.njoy, args.timeout)
    elif args.action == "merge":
        merge(args.parts, args.out)
    else:
        catalog(args.merged, args.out)


if __name__ == "__main__":
    sys.exit(main())
