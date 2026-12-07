#!/usr/bin/env python3
"""P203 harness (protocols/ACTINV-P203_PROTOCOL.md): geometry self-shielding with and without the potential-scattering
background, on P178's four held-out models, against P178's recorded OpenMC continuous-energy rates. No transport runs.

Arms (fixed in ARMS):
  G  `self_shielding.geometry`: a foil as thick as the tallied shell, the region's material and density, profile
     endfb8, every material nuclide whose ENDF/B-VIII.1 tape has a resolved range. The published universal curve.
  P  G with `background: "potential"`. The scored arm.

Each region's rates come from P178's own fold (`p178_ce_rates.mixture_reaction`): the library's group cross sections,
each scaled by the factor the run's ledger applied to its channel, collapsed with OpenMC's tallied flux. The library is
the ENDF/B-VIII.1 709-group build of the models' 77 nuclides (LIBRARY); assemble checks that its unscaled fold
reproduces every P178 `R_actinv`.

Modes (each its own process, inside the bounded scope AGENTS.md prescribes; each refuses to start without one):
  run --model M      writes results/p203/geometry_<M>.json (two `actinv run`s per region)
  assemble           writes results/p203_record.json from P178's rows and the four documents

P203_REHEARSAL=1: the flux is a flat 1.0 per group (no OpenMC result enters), outputs go under target/p203-rehearsal,
and nothing is scored. It exists to find harness and parse defects before the scored run.
"""
import argparse
import copy
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "controls"))
import p178_ce_rates as p178  # noqa: E402  (installs P178's models into p173 at import)
import p173_ce_rates as p173  # noqa: E402

REHEARSAL = os.environ.get("P203_REHEARSAL") == "1"
OUT_DIR = ROOT / "target" / "p203-rehearsal" if REHEARSAL else ROOT / "results" / "p203"
RECORD = OUT_DIR / "record.json" if REHEARSAL else ROOT / "results" / "p203_record.json"
WORK = ROOT / "target" / ("p203-rehearsal-work" if REHEARSAL else "p203-work")
SCHEMA = "actinv-p203-geometry-1"
P178_DIR = ROOT / "results" / "p178"
P178_RECORD = ROOT / "results" / "p178_ce_rates.json"

DATA = Path.home() / "nuclear-data"
ARCHIVE = DATA / "endfb-viii.1-endf6" / "neutrons-version.VIII.1.tar.gz"
ARCHIVE_SHA256 = "decff90016bfb5c25c8d4c7fb8d81f94ff2f104853165f0fe6a21bf61c4164e4"
SOURCE = DATA / "endfb-viii.1-endf6" / "neutrons-version.VIII.1"
STAGE = DATA / "endfb-viii.1-p203" / "stage"
LIBRARY = DATA / "endfb-viii.1-p203" / "endfb81_models_709g.npz"
LIBRARY_INDEX = DATA / "endfb-viii.1-p203" / "endfb81_models_709g_index.json"
LIBRARY_SHA256 = "51087931f443cacc40a4a03fecfe32309ce034bfac67677edc55c3a923a9a001"
LIBRARY_BUILD = ("actinv build-library STAGE endfb81_models_709g.npz --profile endfb8 --temperature-K 293.6 "
                 "--groups fispact-709 --workers 2 --continue-on-error true")
DECAY = Path.home() / "actinv-ci-data" / "decay" / "endf-b-viii-0_decay.dat"
ACTINV_BIN = Path(os.environ.get("ACTINV_BIN", ROOT / "target" / "release" / "actinv"))
RUN_TIMEOUT_S = 1800

PROFILE = "endfb8"
ARMS = {"G": None, "P": "potential"}
SCORED_ARM = "P"


def constants_digest():
    """SHA-256 of the constants that define the arms, the inputs and the fold (recorded; G0 hashes this file)."""
    blob = {"arms": ARMS, "scored_arm": SCORED_ARM, "profile": PROFILE, "archive_sha256": ARCHIVE_SHA256,
            "library_sha256": LIBRARY_SHA256, "library_build": LIBRARY_BUILD, "shells": p178.SHELLS,
            "models": list(p178.MODEL_ORDER), "p178_harness_sha256": p173.sha256_file(Path(p178.__file__)),
            "rehearsal_flux": "flat 1.0 per group"}
    return hashlib.sha256(json.dumps(blob, sort_keys=True).encode()).hexdigest()


def tape_name(openmc_name):
    """OpenMC's 'Ta180_m1' -> NNDC's 'n-073_Ta_180m1.endf'."""
    match = p178._OPENMC_NUCLIDE.match(openmc_name)
    if match is None:
        raise ValueError(openmc_name)
    symbol, mass, meta = match.groups()
    z = p178.ELEMENT_Z[symbol]
    return f"n-{z:03d}_{symbol}_{int(mass):03d}" + (f"m{meta}" if meta else "") + ".endf"


def stage_manifest(nuclides):
    """{"<OpenMC name>.endf": {"sha256"}} for the staged tapes of `nuclides`, each byte-identical to the archive's."""
    files = {}
    for name in sorted(nuclides):
        staged, source = STAGE / f"{name}.endf", SOURCE / tape_name(name)
        if not staged.is_file() or not source.is_file():
            continue
        sha = p173.sha256_file(staged)
        if sha != p173.sha256_file(source):
            sys.exit(f"p203_geometry: {staged} differs from the archive's {source.name}")
        files[f"{name}.endf"] = {"sha256": sha}
    return files


def shell_thickness_cm(model, region):
    """The tallied shell's thickness: 'E:5-7' -> 2.0, checked against P178's SHELLS."""
    low, high = (float(v) for v in region.split(":", 1)[1].split("-"))
    if (low, high) not in {(float(a), float(b)) for a, b in p178.SHELLS[model]}:
        sys.exit(f"p203_geometry: {region} is not one of model {model}'s shells")
    return high - low


def build_spec(arm, model, region, flux, final, tapes, bounds):
    """One region's `actinv run` input: P178's mixture spec with the geometry section in place of the mixture."""
    library = {"path": str(LIBRARY), "sha256": LIBRARY_SHA256}
    spec = p178.build_mixture_spec(model, region, flux, final["atom_densities_atom_b_cm"], tapes, bounds, library,
                                   {"primary": str(DECAY)})
    spec["title"] = f"P203 {arm} {region}"
    geometry = {"shape": "foil", "length_cm": shell_thickness_cm(model, region),
                "density_g_cm3": float(final["density_g_cm3"]),
                "resonance_files": [{"path": t["path"], "sha256": t["sha256"]} for t in tapes], "profile": PROFILE}
    if ARMS[arm] is not None:
        geometry["background"] = ARMS[arm]
    spec["self_shielding"] = {"geometry": geometry}
    return spec


def run_model(model):
    import numpy as np
    cg = p173.require_bounded()
    if p173.sha256_file(LIBRARY) != LIBRARY_SHA256:
        sys.exit(f"p203_geometry: {LIBRARY} is not the pinned library")
    final = json.loads((P178_DIR / f"openmc_{model}.json").read_text())["final"]
    lib = np.load(LIBRARY)
    rows, sig, bounds = lib["rows"].tolist(), lib["sig"], [float(v) for v in lib["bounds"]]
    if bounds != p173.groups_ascending():
        sys.exit("p203_geometry: the library's group boundaries are not the fispact-709 boundaries")
    targets = json.loads(LIBRARY_INDEX.read_text())["targets"]
    selection = p173.library_selection(rows)
    atoms = final["atom_densities_atom_b_cm"]
    tapes, skipped = p178.select_tapes(atoms, STAGE, stage_manifest(atoms))
    if not tapes:
        sys.exit(f"p203_geometry: no tape with a resolved range for model {model}")
    work = WORK / model
    work.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, ACTINV_CACHE_DIR=str(WORK / "cache"), RAYON_NUM_THREADS="2")
    version = subprocess.run([str(ACTINV_BIN), "--version"], capture_output=True, text=True, timeout=60,
                             env=env).stdout.strip()
    regions = {}
    for region, tally in final["flux"].items():
        flux = [1.0] * len(tally["mean"]) if REHEARSAL else tally["mean"]
        flux_sd = [0.0] * len(tally["std_dev"]) if REHEARSAL else tally["std_dev"]
        regions[region] = {}
        for arm in ARMS:
            tag = f"{arm}_{region.replace(':', '_')}"
            spec_path, out_path = work / f"{tag}_spec.json", work / f"{tag}_result.json"
            p173.write_atomic(spec_path, build_spec(arm, model, region, flux, final, tapes, bounds))
            done = subprocess.run([str(ACTINV_BIN), "run", str(spec_path), str(out_path)], capture_output=True,
                                  text=True, timeout=RUN_TIMEOUT_S, env=env)
            (work / f"{tag}.stderr").write_text(done.stderr)
            if done.returncode != 0:
                sys.exit(f"p203_geometry: `actinv run` failed for {arm} {region}: {done.stderr[-600:]}")
            shielding = json.loads(out_path.read_text())["ledger"]["shielding"]
            geometry = shielding.get("geometry")
            if geometry is None or tuple(shielding.get("channels", ())) != p178.CHANNELS:
                sys.exit(f"p203_geometry: the ledger of {arm} {region} has no geometry self-shielding block")
            applied = shielding["applied_factors"]
            reactions = {p173.rate_key(t, mt): p178.mixture_reaction(rows, sig, targets, selection, t, mt, flux,
                                                                     flux_sd, applied.get(t))
                         for t, mt, _ in p173.model_spec(model)["reactions"]}
            regions[region][arm] = {
                "spec_sha256": p173.sha256_file(spec_path), "result_sha256": p173.sha256_file(out_path),
                "geometry": {k: geometry.get(k) for k in ("shape", "length_cm", "effective_length_cm",
                                                           "density_g_cm3", "background_per_cm",
                                                           "resonance_data_unused")},
                "shielded": sorted(geometry.get("factors", {})),
                "uncovered": shielding.get("shielding_uncovered"),
                "reactions": reactions}
            out_path.unlink()
    document = {"schema": SCHEMA + "-model", "model": model, "rehearsal": REHEARSAL, "regions": regions,
                "tapes": [{k: t[k] for k in ("nuclide", "path", "sha256")} for t in tapes],
                "nuclides_without_tape": skipped, "library_sha256": LIBRARY_SHA256,
                "library_index_sha256": p173.sha256_file(LIBRARY_INDEX), "archive_sha256": ARCHIVE_SHA256,
                "constants_sha256": constants_digest(), "actinv_bin_sha256": p173.sha256_file(ACTINV_BIN),
                "actinv_version": version, "git_head": p173.git("rev-parse", "HEAD"),
                "clean_tree": p173.git("status", "--porcelain", "--untracked-files=no") == "", "cgroup": cg}
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    p173.write_atomic(OUT_DIR / f"geometry_{model}.json", document)
    print(f"p203_geometry: model {model} -> {(OUT_DIR / f'geometry_{model}.json').relative_to(ROOT)}")


def arm_documents(documents, arm):
    """P178's mixture-document shape for one arm: {model: {"regions": {region: {"reactions": ...}}}}."""
    return {m: {"regions": {r: {"reactions": by_arm[arm]["reactions"]} for r, by_arm in d["regions"].items()}}
            for m, d in documents.items()}


def assemble():
    if REHEARSAL:
        sys.exit("p203_geometry: a rehearsal is not assembled")
    documents = {m: json.loads((OUT_DIR / f"geometry_{m}.json").read_text()) for m in p178.MODEL_ORDER}
    p178_rows = json.loads(P178_RECORD.read_text())["rows"]
    arms = {}
    for arm in ARMS:
        rows = copy.deepcopy(p178_rows)
        p178.add_mixture_to_rows(rows, arm_documents(documents, arm))
        arms[arm] = [{**{k: row[k] for k in ("model", "region", "target", "mt", "reaction", "status", "R_openmc",
                                             "R_openmc_se", "R_actinv", "r", "se_r")},
                      "R_arm": row["R_mixture"], "r_arm": row["r_mix"], "se_r_arm": row["se_r_mix"],
                      "arm_status": row["mixture_status"], "arm_reason": row["mixture_reason"],
                      "scale_effective": row["scale_effective"], "target_covered": row["mixture_target_covered"]}
                     for row in rows]
    control = []
    for row in p178_rows:
        if row["status"] != "scored":
            continue
        res = documents[row["model"]]["regions"][row["region"]]["G"]["reactions"][p173.rate_key(row["target"],
                                                                                                  row["mt"])]
        control.append({"region": row["region"], "reaction": row["reaction"], "R_actinv_p178": row["R_actinv"],
                        "R_infinite_dilution": res.get("R_infinite_dilution")})
    record = {"schema": SCHEMA, "arms": arms, "control": control,
              "models": {m: {k: v for k, v in d.items() if k != "regions"} for m, d in documents.items()},
              "geometry": {m: {r: {a: x["geometry"] for a, x in by_arm.items()} for r, by_arm in d["regions"].items()}
                           for m, d in documents.items()},
              "p178_record_sha256": p173.sha256_file(P178_RECORD), "harness_sha256": p173.sha256_file(Path(__file__))}
    p173.write_atomic(RECORD, record)
    print(f"p203_geometry: record -> {RECORD.relative_to(ROOT)}")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="mode", required=True)
    run = sub.add_parser("run")
    run.add_argument("--model", required=True, choices=list(p178.MODEL_ORDER))
    sub.add_parser("assemble")
    args = ap.parse_args(argv)
    if args.mode == "run":
        run_model(args.model)
    else:
        assemble()
    return 0


if __name__ == "__main__":
    sys.exit(main())
