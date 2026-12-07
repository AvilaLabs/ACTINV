#!/usr/bin/env python3
"""Compute the numbers for the course chapter "How sure are we?".

Chapter 1's bracket (20 kg SS316 with 0.1 wt% cobalt, two years in its moderated D-T field) asks ACTINV for
uncertainty bands at shutdown, one day later and on day 136, the day chapter 4's crew goes in. The band covers three
channels: the MF=33 cross-section covariance (data catalog 1.4.0's default: TENDL-2025 with IRDFF-II, and
TENDL-2025's resonance-range capture covariances), the half-lives'
uncertainties, and a statistical error of 1% on every group of the neutron flux. Because the flux channel is linear in
that error, and the gamma power linear in the cobalt content, the page scales both exactly. A second run with
0.12 wt% cobalt gives the cobalt gradient.

Writes:
  uncertainty/files/bracket-band.json        the problem the learner downloads and runs
  uncertainty/data/uncertainty-data.json     what the page shows, with the terminal's recorded output

Usage, from the repository root, with actinv-data/ present and a release actinv (about 3 minutes):

  python3 web/learn/build/make_uncertainty.py --actinv target/release/actinv --work target/learn-work/uncertainty
"""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SRC = ROOT / "web/learn/first-irradiation/files/bracket.json"
CHAPTER = ROOT / "web/learn/uncertainty"
DAY = 86400.0
YEAR = 365.25 * DAY
CREW_DAY = 136  # chapter 4's first allowed day for the cobalt bracket
COVARIANCE = {"path": "catalog:tendl-2025-irdff-ii-mf32-neutron-709g-covariance",
              "sha256": "1c107043f147eacf983bf56db1494b77af2181d37b2ce61cb3aa66d1fb38a318"}
NUCLIDES = ["Co60", "Mn54", "Co58", "Fe55"]
TALLY = 0.01
COBALT, COBALT_UP = 0.1, 0.12
REACTION = {16: "n,2n", 22: "n,nα", 28: "n,np", 102: "n,γ", 103: "n,p", 104: "n,d", 105: "n,t", 106: "n,³He",
            107: "n,α", 4: "n,n′", 32: "n,nd", 33: "n,nt"}
ELEMENTS = ["n", "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl", "Ar",
            "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As", "Se", "Br", "Kr",
            "Rb", "Sr", "Y", "Zr", "Nb", "Mo"]


def nice(name):
    """Co59 -> Co-59, Co58m1 -> Co-58m."""
    head = name.rstrip("0123456789m")
    rest = name[len(head):].replace("m1", "m")
    return f"{head}-{rest}"


def product(zap, lfs):
    if zap < 0:
        return None
    z, a = divmod(zap, 1000)
    return f"{ELEMENTS[z]}-{a}" + ("m" if lfs and lfs > 0 else "")


def reaction(p):
    """A parameter as a reaction a reader can name: 'Co-59 (n,γ) Co-60m'."""
    r = REACTION.get(p["MT"], f"MT{p['MT']}")
    out = product(p["ZAP"], p["LFS"])
    return f"{nice(p['target_nuclide'])} ({r})" + (f" {out}" if out else "")


def problem(cobalt, bands):
    b = json.loads(SRC.read_text())
    b["title"] = ("Steel bracket near a fusion machine with uncertainty bands: 20 kg SS316 with 0.1 wt% cobalt, two "
                  "years in a moderated D-T neutron field, then 136 days' cooling (illustrative course example)")
    comp = b["material"]["composition"]
    comp["Fe"] = round(comp["Fe"] - cobalt, 6)
    comp["Co"] = cobalt
    b.pop("photon", None)
    b["schedule"] = [{"dt": f"{2 * YEAR:.10g} s", "flux": 1.0}, {"dt": f"{DAY:.10g} s", "flux": 0.0},
                     {"dt": f"{(CREW_DAY - 1) * DAY:.10g} s", "flux": 0.0}]
    if bands:
        b["spectrum"]["relative_error"] = [TALLY] * len(b["spectrum"]["flux_per_group"])
        b["uncertainty"] = {"covariance": COVARIANCE,
                            "channels": ["cross_section_mf33", "decay_constants", "flux"],
                            "responses": ["heat.gamma"] + [f"activity:{n}" for n in NUCLIDES],
                            "confidence_level": 0.95, "voi": {"top": 8}, "design": {"top": 8}}
    return b


def made_outside(x):
    """[(share of the response, parameter)] made through reaction rate the covariance does not reach: each
    parameter's relative sensitivity (its share of the response) times its share of rate outside, largest first."""
    out = []
    for s in x["sensitivities"]:
        p = s["parameter"]
        frac = p.get("uncovered_rate_fraction", 0.0)
        if frac:
            out.append((abs(s["value"]) * p["collapsed_cross_section_b"] / x["nominal"] * frac, p))
    return sorted(out, key=lambda t: -t[0])


def band(x):
    ch = {c["channel"]: c for c in x["channels"]}
    rel = lambda name: ch[name]["standard_uncertainty"] / x["nominal"]  # noqa: E731
    return {"nominal": x["nominal"], "unit": x["unit"], "relative": x["relative_standard_uncertainty"],
            "cross_sections": rel("cross_section_mf33"), "half_lives": rel("decay_constants"),
            "flux_per_percent": rel("flux") / (100 * TALLY),
            "flux_correlated_per_percent": x["flux_fully_correlated_bound"] / x["nominal"] / (100 * TALLY),
            "interval": x["normal_interval"], "coverage": x["coverage"],
            "parameters_outside": x.get("parameters_with_uncovered_energies", 0),
            "made_outside": sum(share for share, _ in made_outside(x))}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--actinv", required=True)
    ap.add_argument("--work", required=True)
    a = ap.parse_args()
    actinv = str(Path(a.actinv).resolve())
    work = Path(a.work).resolve()
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    files = CHAPTER / "files"
    files.mkdir(parents=True, exist_ok=True)
    (CHAPTER / "data").mkdir(exist_ok=True)
    env = {**os.environ, "ACTINV_DATA_DIR": str(ROOT / "actinv-data")}

    main_problem = problem(COBALT, True)
    (files / "bracket-band.json").write_text(json.dumps(main_problem, indent=1) + "\n")
    shutil.copy(files / "bracket-band.json", work / "bracket-band.json")
    (work / "cobalt-up.json").write_text(json.dumps(problem(COBALT_UP, False), indent=1) + "\n")
    printed = {}
    for name in ("bracket-band", "cobalt-up"):
        p = subprocess.run([actinv, "run", f"{name}.json", f"{name}-result.json"], cwd=work, env=env,
                           capture_output=True, text=True, timeout=3600)
        if p.returncode:
            raise SystemExit(f"{name}: {p.stderr}")
        printed[name] = (p.stdout + p.stderr).strip()

    result = json.loads((work / "bracket-band-result.json").read_text())
    up = json.loads((work / "cobalt-up-result.json").read_text())
    steps = result["steps"]
    when = ["at shutdown", "one day later", f"on day {CREW_DAY}"]
    out = {"steps": []}
    for label, s in zip(when, steps):
        r = s["uncertainty"]["responses"]
        out["steps"].append({"when": label, "t_s": s["t_s"],
                             "gamma": band(r["heat.gamma"]),
                             "nuclides": {n: band(r[f"activity:{n}"]) for n in NUCLIDES}})
    for n in NUCLIDES:
        top = steps[-1]["uncertainty"]["responses"][f"activity:{n}"]["voi"]["top"]
        nuclide = out["steps"][-1]["nuclides"][n]
        nuclide["voi"] = [{"reaction": reaction(t["parameter"]), "share": t["share_fraction"]}
                          for t in top[:3] if t["channel"] == "cross_section_mf33"]
        made = made_outside(steps[-1]["uncertainty"]["responses"][f"activity:{n}"])
        nuclide["largest_outside"] = [{"reaction": reaction(p), "share_of_response": x} for x, p in made[:2]]

    gamma = steps[-1]["uncertainty"]["responses"]["heat.gamma"]
    total_var = gamma["voi"]["total_propagated_variance"]
    voi = [{"reaction": reaction(t["parameter"]), "share": t["share_fraction"]} for t in gamma["voi"]["top"]
           if t["channel"] == "cross_section_mf33"]
    # A measurement of one target nuclide's cross sections conditions its whole correlated block (ACTINV's
    # `design.top_reactions`, the variance a perfect measurement of that block removes).
    design = [{"target": product(t["target_za"], t["target_liso"]), "reactions": len(t["mts"]),
               "removed": t["share_of_total"]}
              for t in gamma["design"]["top_reactions"] if t["status"] == "emitted"]
    outside = made_outside(gamma)

    gamma_nom = steps[-1]["heat_W_per_g"]["gamma"]
    gamma_up = up["steps"][-1]["heat_W_per_g"]["gamma"]
    if gamma_nom != gamma["nominal"]:
        raise SystemExit(f"gamma heat {gamma_nom} is not the band's nominal {gamma['nominal']}")
    # Activation is linear in the starting atoms, so the gamma power is linear in the cobalt content.
    cobalt = {"from_wt_percent": COBALT, "to_wt_percent": COBALT_UP, "relative_change": gamma_up / gamma_nom - 1.0}

    def jq(expr, path="bracket-band-result.json"):
        p = subprocess.run(["jq", "-r", expr, path], cwd=work, capture_output=True, text=True, timeout=600)
        if p.returncode:
            raise SystemExit(p.stderr)
        return p.stdout.rstrip("\n").split("\n")

    jq_band = ('.steps[2].uncertainty.responses["heat.gamma"] | "\\(.nominal * 2e7 | . * 1000 | round / 1000) mW ± '
               '\\(.relative_standard_uncertainty * 100 | . * 100 | round / 100)%, coverage \\(.coverage)"')
    jq_voi = ('.steps[2].uncertainty.responses["heat.gamma"].voi.top[:4][] | "\\(.share_fraction * 100 | round)%  '
              '\\(.parameter.target_nuclide) MT\\(.parameter.MT) to \\(.parameter.ZAP) state \\(.parameter.LFS)"')
    recorded = {"run": printed["bracket-band"], "jq_band": {"cmd": jq_band, "out": jq(jq_band)},
                "jq_voi": {"cmd": jq_voi, "out": jq(jq_voi)}}

    data = {
        "about": "Learn ACTINV chapter 6; written by web/learn/build/make_uncertainty.py",
        "actinv_version": subprocess.run([actinv, "--version"], capture_output=True, text=True).stdout.strip(),
        "files_sha256": {"bracket-band.json": hashlib.sha256((files / "bracket-band.json").read_bytes()).hexdigest()},
        "mass_g": main_problem["material"]["mass_g"], "crew_day": CREW_DAY, "tally": TALLY,
        "confidence_level": 0.95, "normal_multiplier": gamma["normal_multiplier"],
        **out, "voi": voi, "design": design,
        "outside": {"parameters": gamma.get("parameters_with_uncovered_energies", 0),
                    "share_of_response": sum(x for x, _ in outside),
                    "largest": [{"reaction": reaction(p), "share_of_response": x} for x, p in outside[:3]]},
        "cobalt": cobalt, "recorded": recorded,
    }
    (CHAPTER / "data" / "uncertainty-data.json").write_text(json.dumps(data, indent=1) + "\n")
    print(json.dumps({k: data[k] for k in ("voi", "design", "outside", "cobalt")}, indent=1))
    print(json.dumps(data["steps"][-1], indent=1))
    print(json.dumps(recorded, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
