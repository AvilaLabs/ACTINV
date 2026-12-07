#!/usr/bin/env python3
"""Catch a change that makes actinv slower or makes it use more memory.

Runs a fixed set of problems with two builds, a base and a head, on the same
machine, alternating between them, and compares each problem's wall time and
peak memory:

    perf_gate.py compare --base BIN --head BIN [--repeats N] [--json OUT]

The golden-output check (golden_outputs.py) shows that a change leaves results
byte-identical; this check shows that it leaves them no slower and no larger.
Comparing two builds on one machine needs no stored baseline, so it holds on
any runner. Each build's best of N runs is kept: noise only ever adds time.

A case fails when the head takes more than TIME_RATIO times the base's time
and more than TIME_SLACK_S longer, or peaks more than MEMORY_RATIO times the
base's memory and more than MEMORY_SLACK_MIB higher. Memory barely varies from
run to run, so its limit is tighter.

On Linux this refuses to start outside a bounded cgroup (AGENTS.md):

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 \\
      -p TasksMax=128 -p CPUQuota=200% -- env RAYON_NUM_THREADS=2 \\
      python3 scripts/perf_gate.py compare --base A --head B
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from dataclasses import asdict, dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CASE_TIMEOUT_S = 900

TIME_RATIO = 1.15
TIME_SLACK_S = 1.0
MEMORY_RATIO = 1.05
MEMORY_SLACK_MIB = 32.0


@dataclass(frozen=True)
class Case:
    """One command, run from the repository root; `{out}` is an empty directory."""

    name: str
    argv: tuple[str, ...]
    what: str


CASES: tuple[Case, ...] = (
    Case("run-fns-fe", ("run", "examples/fns_fe_5min.json", "{out}/result.json"),
         "a small single-point run"),
    Case("run-bracket", ("run", "scripts/perf/bracket.json", "{out}/result.json"),
         "a run on TENDL-2025"),
    Case("run-bracket-bands", ("run", "scripts/perf/bracket_bands.json", "{out}/result.json"),
         "uncertainty bands: sensitivities, the band covariance and the streamed result"),
    Case("mesh-banded", ("mesh", "examples/export_r2s/mesh_banded.json", "{out}/mesh.ndjson"),
         "a mesh with photon groups"),
)


@dataclass(frozen=True)
class Sample:
    wall_s: float
    peak_mib: float


@dataclass(frozen=True)
class Verdict:
    case: str
    base_s: float
    head_s: float
    base_mib: float
    head_mib: float
    slower: bool
    larger: bool

    @property
    def failed(self) -> bool:
        return self.slower or self.larger


# ---------------------------------------------------------------- measuring

def measure(binary: Path, case: Case) -> Sample:
    """Run one case once; its wall time and the peak resident memory of it and its children."""
    with tempfile.TemporaryDirectory(prefix=f"perf-{case.name}-") as out, \
            tempfile.TemporaryFile() as log:
        argv = [str(binary), *(arg.replace("{out}", out) for arg in case.argv)]
        start = time.perf_counter()
        # A file, not a pipe: nothing reads stderr until the run ends, and a full pipe would stall it.
        child = subprocess.Popen(argv, cwd=ROOT, stdout=subprocess.DEVNULL, stderr=log)
        deadline = start + CASE_TIMEOUT_S
        while True:
            pid, status, usage = os.wait4(child.pid, os.WNOHANG)
            if pid:
                break
            if time.perf_counter() > deadline:
                child.kill()
                child.wait()
                raise SystemExit(f"{case.name}: {binary} took over {CASE_TIMEOUT_S} s")
            time.sleep(0.02)
        wall = time.perf_counter() - start
        # Reaped here, so tell Popen it has finished.
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode != 0:
            log.seek(0)
            stderr = log.read().decode(errors="replace")
            raise SystemExit(f"{case.name}: {binary} exited with {child.returncode}\n"
                             f"{stderr[-2000:]}")
        # Linux reports ru_maxrss in KiB.
        return Sample(wall, usage.ru_maxrss / 1024.0)


def best(samples: list[Sample]) -> Sample:
    return Sample(min(s.wall_s for s in samples), min(s.peak_mib for s in samples))


def judge(case: str, base: Sample, head: Sample) -> Verdict:
    slower = (head.wall_s > base.wall_s * TIME_RATIO
              and head.wall_s - base.wall_s > TIME_SLACK_S)
    larger = (head.peak_mib > base.peak_mib * MEMORY_RATIO
              and head.peak_mib - base.peak_mib > MEMORY_SLACK_MIB)
    return Verdict(case, base.wall_s, head.wall_s, base.peak_mib, head.peak_mib, slower, larger)


# ---------------------------------------------------------------- reporting

def change(base: float, head: float) -> str:
    return f"{(head / base - 1.0) * 100.0:+.0f}%" if base > 0 else "n/a"


def table(verdicts: list[Verdict]) -> str:
    lines = ["| Case | Base time | Head time | Change | Base peak | Head peak | Change | |",
             "|---|---:|---:|---:|---:|---:|---:|---|"]
    for v in verdicts:
        flags = [word for word, bad in (("slower", v.slower), ("more memory", v.larger)) if bad]
        lines.append(
            f"| {v.case} | {v.base_s:.2f} s | {v.head_s:.2f} s | {change(v.base_s, v.head_s)} "
            f"| {v.base_mib:.0f} MiB | {v.head_mib:.0f} MiB | {change(v.base_mib, v.head_mib)} "
            f"| {'**' + ', '.join(flags) + '**' if flags else 'ok'} |")
    return "\n".join(lines)


# ---------------------------------------------------------------- commands

def require_bounded_cgroup() -> None:
    """The workstation rule of AGENTS.md; a GitHub runner is disposable and needs no cgroup."""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return
    sys.path.insert(0, str(ROOT / "scripts"))
    from preflight import PreflightError, linux_safety_precheck

    try:
        linux_safety_precheck()
    except PreflightError as error:
        reason = error.__cause__ or error
        raise SystemExit(f"perf_gate.py must run in a bounded cgroup ({reason}); "
                         "see the usage at the top of this script") from None


def executable(text: str) -> Path:
    path = Path(text).resolve()
    if not path.is_file() or not os.access(path, os.X_OK):
        raise argparse.ArgumentTypeError(f"no executable at {path}")
    return path


def compare(args: argparse.Namespace) -> int:
    require_bounded_cgroup()
    cases = [c for c in CASES if not args.case or c.name in args.case]
    unknown = set(args.case or ()) - {c.name for c in CASES}
    if unknown:
        raise SystemExit(f"unknown case(s): {', '.join(sorted(unknown))}")

    verdicts = []
    for case in cases:
        runs: dict[str, list[Sample]] = {"base": [], "head": []}
        # Warm the page cache for both builds' data before anything is timed.
        measure(args.base, case)
        for _ in range(args.repeats):
            for side, binary in (("base", args.base), ("head", args.head)):
                runs[side].append(measure(binary, case))
        verdict = judge(case.name, best(runs["base"]), best(runs["head"]))
        verdicts.append(verdict)
        print(f"{case.name}: base {verdict.base_s:.2f} s {verdict.base_mib:.0f} MiB, "
              f"head {verdict.head_s:.2f} s {verdict.head_mib:.0f} MiB"
              f"{'  FAILED' if verdict.failed else ''}", flush=True)

    report = table(verdicts)
    print("\n" + report)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a") as handle:
            handle.write(f"## Speed and memory (best of {args.repeats})\n\n{report}\n")
    if args.json:
        Path(args.json).write_text(json.dumps(
            {"repeats": args.repeats,
             "limits": {"time_ratio": TIME_RATIO, "time_slack_s": TIME_SLACK_S,
                        "memory_ratio": MEMORY_RATIO, "memory_slack_mib": MEMORY_SLACK_MIB},
             "cases": [asdict(v) for v in verdicts]}, indent=2) + "\n")

    failed = [v.case for v in verdicts if v.failed]
    if failed:
        print(f"\nslower or larger than the base: {', '.join(failed)}", file=sys.stderr)
        return 1
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("compare", help="compare two builds on every case")
    run.add_argument("--base", type=executable, required=True, help="the build to compare against")
    run.add_argument("--head", type=executable, required=True, help="the build being checked")
    run.add_argument("--repeats", type=int, default=3, help="runs per build and case (default 3)")
    run.add_argument("--case", action="append", help="run only this case (repeatable)")
    run.add_argument("--json", help="also write the comparison here")
    run.set_defaults(func=compare)
    commands.add_parser("list", help="list the cases").set_defaults(
        func=lambda _: print("\n".join(f"{c.name}: {c.what}" for c in CASES)) or 0)
    args = parser.parse_args(argv)
    if getattr(args, "repeats", 1) < 1:
        parser.error("--repeats must be at least 1")
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
