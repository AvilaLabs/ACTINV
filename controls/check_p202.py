#!/usr/bin/env python3
"""P202 checker (protocols/ACTINV-P202_PROTOCOL.md). It reads results/p202_record.json and the result and problem
files it names, with its own code. It reuses check_p201's comparison functions and check_p201a's band-by-band
reader, both sealed and imported unchanged; nothing from ACTINV or the harness.

A parameter's effect is its sensitivity times its own value: the collapsed cross section, decay constant or yield,
or 1 for a flux group (relative). It is the response's change for a 100% change of the parameter. The parameter
counts for a band when the effect is nonzero and |effect| > NEGLIGIBLE * |nominal|.

The rule (baseline forward against candidate forward):
  G1  Only the counts change. The results are equal outside the bands, every step's uncertainty block is equal
      apart from its bands, and every band is equal except COUNT_KEYS and, in its channels, CHANNEL_COUNT_KEYS.
  G2  The counts follow the rule. In every candidate result (forward, adjoint, auto), every band's counts and
      coverage labels equal this checker's recomputation from the band's own sensitivity lists.
  G3  The counts never grow. No candidate count exceeds the baseline's, and no complete baseline band or channel
      becomes partial.

The adjoint (candidate forward against candidate adjoint):
  G4  Nothing else moves: check_p201.gate_g2.
  G5  Sensitivities. Each plain list names the same parameters in the same order, and
      max |effect_adjoint - effect_forward| <= SENSITIVITY_EFFECT_TOL * |nominal|. The ranked tables (VOI, isomer,
      design) keep check_p201's rule. Below-floor activity responses are counted and listed, not compared, as in
      P201.
  G6  Band numbers: check_p201.compare_band with the count keys removed. The counts may differ only through
      parameters counted by one method and not the other, each with |effect| <= STRADDLE * NEGLIGIBLE * |nominal|
      in both methods.
  G7  auto: check_p201.gate_g5.
  G8  Speed on A: the median forward wall over the median adjoint wall is at least RATIO.
  G9  Memory on A: check_p201.gate_g7.
  G10 Every run of the plan is present and exited 0.

  python3 controls/check_p202.py              check results/p202_record.json, write results/p202_verdict.json
  python3 controls/check_p202.py --no-write   recompute and compare with the committed verdict
  python3 controls/check_p202.py --selftest
"""
import argparse
import copy
import json
import statistics
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_p201 as p201  # noqa: E402  (sealed; imported, never edited)
import check_p201a as p201a  # noqa: E402  (sealed; imported, never edited)

ROOT = p201.ROOT
RECORD = ROOT / "results" / "p202_record.json"
VERDICT = ROOT / "results" / "p202_verdict.json"
RECORD_SCHEMA = "actinv-p202-record-1"
SCHEMA = "actinv-p202-verdict-1"
PROBLEMS = p201.PROBLEMS
KINDS = ("base", "forward", "adjoint", "auto")
TIMING_REPEATS = 3
NEGLIGIBLE = 1e-12               # the rule
SENSITIVITY_EFFECT_TOL = 1e-10   # G5
STRADDLE = 10.0                  # G6
RATIO = 4.0                      # G8
UNCOVERED_RATE_FRACTION_LIMIT = 0.01

COUNT_KEYS = ("covered_parameters", "total_parameters", "parameters_from_reaction_total",
              "parameters_with_uncovered_energies", "largest_uncovered_rate_fraction", "coverage")
CHANNEL_COUNT_KEYS = ("covered_parameters", "total_parameters", "coverage", "note")
COUNTED_INTEGERS = ("covered_parameters", "total_parameters", "parameters_from_reaction_total",
                    "parameters_with_uncovered_energies")

# Plain lists: (key, the parameter's own value, whether the parameter has uncertainty data)
PLAIN_LISTS = {
    "sensitivities": (lambda p: p["collapsed_cross_section_b"],
                      lambda p: p["covariance_covered"] and not p["covariance_excluded"]),
    "decay_sensitivities": (lambda p: p["lambda_s"], lambda p: p["covered"]),
    "yield_sensitivities": (lambda p: p["yield_value"], lambda p: p["covered"]),
    "flux_sensitivities": (lambda p: 1.0, lambda p: True),
}
CHANNEL_OF = {"decay_sensitivities": "decay_constants", "yield_sensitivities": "fission_yields",
              "flux_sensitivities": "flux"}
RANKED_KEYS = ("voi", "isomer", "design")


def plan():
    ids = [f"{name}_{kind}" for name in PROBLEMS for kind in KINDS]
    for repeat in range(1, TIMING_REPEATS + 1):
        ids += [f"A_timing{repeat}_forward", f"A_timing{repeat}_adjoint"]
    return ids


def counts(effect, nominal):
    return effect != 0.0 and abs(effect) > NEGLIGIBLE * abs(nominal)


def effect_of(key, entry):
    return entry["value"] * PLAIN_LISTS[key][0](entry["parameter"])


# ----------------------------------------------------------------------------------------------- the rule: counts
def expected_counts(band):
    """The count fields and coverage labels the rule gives for a band: {"band": {...}, "channels": {name: {...}}}."""
    nominal = band["nominal"]
    out = {"band": {}, "channels": {}}
    xs = [e for e in band.get("sensitivities", []) if counts(effect_of("sensitivities", e), nominal)]
    covered = [e for e in xs if PLAIN_LISTS["sensitivities"][1](e["parameter"])]
    from_total = sum(1 for e in covered if e["parameter"].get("LMF") == 10)
    fractions = [e["parameter"].get("uncovered_rate_fraction", 0.0) for e in covered]
    uncovered_energies = sum(1 for f in fractions if f >= UNCOVERED_RATE_FRACTION_LIMIT)
    xs_coverage = ("complete" if from_total == 0 and uncovered_energies == 0 and len(covered) == len(xs)
                   else "partial")
    out["band"] = {"covered_parameters": len(covered), "total_parameters": len(xs),
                   "parameters_from_reaction_total": from_total,
                   "parameters_with_uncovered_energies": uncovered_energies,
                   "largest_uncovered_rate_fraction": max(fractions, default=0.0)}
    out["channels"]["cross_section_mf33"] = {"covered_parameters": len(covered), "total_parameters": len(xs),
                                             "coverage": xs_coverage}
    labels = [xs_coverage]
    for key, channel in CHANNEL_OF.items():
        if key not in band:
            continue
        counted = [e for e in band[key] if counts(effect_of(key, e), nominal)]
        cov = sum(1 for e in counted if PLAIN_LISTS[key][1](e["parameter"]))
        label = "complete" if cov == len(counted) else "partial"
        out["channels"][channel] = {"covered_parameters": cov, "total_parameters": len(counted), "coverage": label}
        labels.append(label)
    out["band"]["coverage"] = "complete" if all(label == "complete" for label in labels) else "partial"
    return out


def reported_counts(band):
    """The same fields as reported; an absent optional field reads as 0."""
    out = {"band": {k: band.get(k, 0) for k in COUNT_KEYS if k != "coverage"}, "channels": {}}
    out["band"]["coverage"] = band.get("coverage")
    for channel in band.get("channels", []):
        if channel.get("channel") in ("cross_section_mf33", *CHANNEL_OF.values()) and "coverage" in channel:
            out["channels"][channel["channel"]] = {k: channel.get(k) for k in ("covered_parameters",
                                                                               "total_parameters", "coverage")}
    return out


def counts_mismatch(band):
    """None when the band's reported counts are the rule's, else the first differing field."""
    expected, reported = expected_counts(band), reported_counts(band)
    for key, value in expected["band"].items():
        if reported["band"].get(key) != value:
            return f"{key}: reported {reported['band'].get(key)!r}, rule {value!r}"
    if set(expected["channels"]) != set(reported["channels"]):
        return f"channels: reported {sorted(reported['channels'])}, rule {sorted(expected['channels'])}"
    for channel, fields in expected["channels"].items():
        for key, value in fields.items():
            if reported["channels"][channel].get(key) != value:
                return f"{channel}.{key}: reported {reported['channels'][channel].get(key)!r}, rule {value!r}"
    return None


def without_counts(band):
    band = copy.deepcopy(band)
    for key in COUNT_KEYS:
        band.pop(key, None)
    for channel in band.get("channels", []):
        for key in CHANNEL_COUNT_KEYS:
            channel.pop(key, None)
    return band


def grew(base_band, band):
    """None, or the first count of `band` above `base_band`'s, or a complete label that became partial."""
    b, c = reported_counts(base_band), reported_counts(band)
    for key in COUNTED_INTEGERS:
        if c["band"][key] > b["band"][key]:
            return f"{key} {b['band'][key]} -> {c['band'][key]}"
    if b["band"]["coverage"] == "complete" and c["band"]["coverage"] != "complete":
        return "coverage complete -> partial"
    for channel, fields in b["channels"].items():
        new = c["channels"].get(channel)
        if new is None:
            return f"{channel} disappeared"
        if new["covered_parameters"] > fields["covered_parameters"] or new["total_parameters"] > fields["total_parameters"]:
            return f"{channel} counts grew"
        if fields["coverage"] == "complete" and new["coverage"] != "complete":
            return f"{channel} coverage complete -> partial"
    return None


def gate_rule(base, forward):
    """G1 and G3 for one problem: (g1 part, g3 part, observation)."""
    g1 = {"pass": True, "first_failure": None}
    g3 = {"pass": True, "first_failure": None}
    obs = {"bands": 0, "complete_before": 0, "complete_after": 0, "total_parameters_before": 0,
           "total_parameters_after": 0}
    pointer = p201.first_difference(p201.strip_timing(base.skeleton), p201.strip_timing(forward.skeleton))
    if pointer is None:
        for index, (s_b, s_f) in enumerate(zip(base.skeleton["steps"], forward.skeleton["steps"])):
            pointer = p201.first_difference(s_b.get("uncertainty"), s_f.get("uncertainty"),
                                            f"/steps/{index}/uncertainty")
            if pointer is not None:
                break
    if pointer is not None:
        g1.update({"pass": False, "first_failure": pointer})
    if base.band_keys() != forward.band_keys():
        message = "the two results do not carry the same bands"
        g1.update({"pass": False, "first_failure": g1["first_failure"] or message})
        g3.update({"pass": False, "first_failure": message})
        return g1, g3, obs
    for key in sorted(base.band_keys()):
        label = f"step {key[0]} {key[1]}"
        b_band, f_band = base.band(key), forward.band(key)
        found = p201.first_difference(without_counts(b_band), without_counts(f_band))
        if found is not None and g1["pass"]:
            g1.update({"pass": False, "first_failure": f"{label}: {found}"})
        why = grew(b_band, f_band)
        if why is not None and g3["pass"]:
            g3.update({"pass": False, "first_failure": f"{label}: {why}"})
        obs["bands"] += 1
        obs["complete_before"] += b_band.get("coverage") == "complete"
        obs["complete_after"] += f_band.get("coverage") == "complete"
        obs["total_parameters_before"] += b_band.get("total_parameters", 0)
        obs["total_parameters_after"] += f_band.get("total_parameters", 0)
    return g1, g3, obs


def gate_counts(result):
    """G2 for one result: (pass, bands checked, first failure)."""
    checked = 0
    for key in sorted(result.band_keys()):
        why = counts_mismatch(result.band(key))
        checked += 1
        if why is not None:
            return False, checked, f"step {key[0]} {key[1]}: {why}"
    return True, checked, None


# ---------------------------------------------------------------------------------------------- the adjoint: G5-G6
def compare_effects(f_band, a_band):
    """G5 on one pair of bands: (ok, worst |d effect| / |nominal|, message)."""
    nominal = abs(f_band["nominal"])
    worst = 0.0
    for key in PLAIN_LISTS:
        f, a = f_band.get(key), a_band.get(key)
        if (f is None) != (a is None):
            return False, float("inf"), f"{key} is present in only one of the two bands"
        if f is None:
            continue
        if len(f) != len(a):
            return False, float("inf"), f"{key} differs in length"
        for index, (x, y) in enumerate(zip(f, a)):
            if x["parameter"] != y["parameter"]:
                return False, float("inf"), f"{key}[{index}] names a different parameter"
            gap = abs(effect_of(key, y) - effect_of(key, x))
            if gap == 0.0:
                continue
            ratio = gap / nominal if nominal > 0.0 else float("inf")
            worst = max(worst, ratio)
            if ratio > SENSITIVITY_EFFECT_TOL:
                return False, worst, f"{key}[{index}]: effect differs by {ratio:.3e} of the nominal"
    ranked_f = {k: f_band[k] for k in RANKED_KEYS if k in f_band}
    ranked_a = {k: a_band[k] for k in RANKED_KEYS if k in a_band}
    ok, ratio, message = p201.compare_sensitivity_lists(ranked_f, ranked_a)
    if not ok:
        return False, worst, f"ranked: {message}"
    return True, worst, "ok"


def counted_sets(band):
    nominal = band["nominal"]
    return {key: {i for i, e in enumerate(band.get(key, [])) if counts(effect_of(key, e), nominal)}
            for key in PLAIN_LISTS}


def straddlers_explain(f_band, a_band):
    """None when every parameter counted by one method only has |effect| <= STRADDLE * NEGLIGIBLE * |nominal| in
    both; else the first that does not."""
    limit = STRADDLE * NEGLIGIBLE * abs(f_band["nominal"])
    f_sets, a_sets = counted_sets(f_band), counted_sets(a_band)
    for key in PLAIN_LISTS:
        for index in sorted(f_sets[key] ^ a_sets[key]):
            effects = (effect_of(key, f_band[key][index]), effect_of(key, a_band[key][index]))
            if max(abs(e) for e in effects) > limit:
                return f"{key}[{index}] counted by one method only, effects {effects[0]!r} and {effects[1]!r}"
    return None


def gate_adjoint(forward, adjoint):
    """G5 and G6 over one problem's forward and adjoint Results."""
    g5 = {"pass": True, "worst_effect_ratio": 0.0, "bands": 0, "below_floor": [], "first_failure": None,
          "p201_list_ratio_worst": 0.0}
    g6 = {"pass": True, "worst_excess": 0.0, "bands": 0, "count_differences": 0, "first_failure": None}
    keys, f_steps = forward.band_keys(), forward.skeleton["steps"]
    if not keys or keys != adjoint.band_keys() or len(f_steps) != len(adjoint.skeleton["steps"]):
        message = "no bands" if not keys else "the two results do not carry the same bands"
        g5.update({"pass": False, "first_failure": message})
        g6.update({"pass": False, "first_failure": message})
        return g5, g6
    for key in sorted(keys):
        label = f"step {key[0]} {key[1]}"
        g5["bands"] += 1
        g6["bands"] += 1
        f_band, a_band = forward.band(key), adjoint.band(key)
        if p201.below_floor(f_steps[key[0]], key[1]):
            g5["below_floor"].append(label)
        else:
            ok, ratio, message = compare_effects(f_band, a_band)
            g5["worst_effect_ratio"] = max(g5["worst_effect_ratio"], ratio)
            if not ok and g5["pass"]:
                g5.update({"pass": False, "first_failure": f"{label}: {message}"})
            g5["p201_list_ratio_worst"] = max(g5["p201_list_ratio_worst"],
                                              p201.compare_sensitivity_lists(f_band, a_band)[1])
        ok, excess, message = p201.compare_band(without_counts(f_band), without_counts(a_band))
        g6["worst_excess"] = max(g6["worst_excess"], excess)
        if not ok and g6["pass"]:
            g6.update({"pass": False, "first_failure": f"{label}: {message}"})
        if reported_counts(f_band) != reported_counts(a_band):
            g6["count_differences"] += 1
            why = straddlers_explain(f_band, a_band)
            if why is not None and g6["pass"]:
                g6.update({"pass": False, "first_failure": f"{label}: {why}"})
    return g5, g6


# ------------------------------------------------------------------------------------------------- evaluation
def gate_g10(runs):
    missing = [i for i in plan() if i not in runs]
    failed = [i for i in plan() if i in runs and runs[i].get("exit") != 0]
    return {"pass": not missing and not failed, "runs": len(plan()), "missing": missing, "nonzero_exit": failed,
            "first_failure": (f"missing {missing[0]}" if missing else f"{failed[0]} exited nonzero" if failed else None)}


def merge(gate, name, part, worst_fields=()):
    gate["problems"][name] = part
    for field in worst_fields:
        gate[field] = max(gate[field], part[field])
    if not part["pass"] and gate["pass"]:
        gate.update({"pass": False, "first_failure": f"{name}: {part.get('first_failure')}"})


def evaluate(record, open_result, load_spec, ratio=RATIO):
    runs = record["observe"]["runs"]
    gates = {"G10": gate_g10(runs)}
    observations = {}
    if gates["G10"]["missing"]:
        return finish(gates, observations)
    new = lambda **extra: dict({"pass": True, "problems": {}, "first_failure": None}, **extra)  # noqa: E731
    g1, g2, g3, g4 = new(), new(), new(), new()
    g5, g6, g7 = new(worst_effect_ratio=0.0), new(worst_excess=0.0), new()
    for name in PROBLEMS:
        by_kind = {k: runs[f"{name}_{k}"] for k in KINDS}
        if any(r.get("exit") != 0 or not r.get("result") for r in by_kind.values()):
            continue
        spec = load_spec(by_kind["auto"])
        results = {k: open_result(r) for k, r in by_kind.items()}
        part1, part3, obs = gate_rule(results["base"], results["forward"])
        merge(g1, name, part1)
        merge(g3, name, part3)
        part2 = {"pass": True, "bands": 0, "first_failure": None}
        for kind in ("forward", "adjoint", "auto"):
            ok, checked, why = gate_counts(results[kind])
            part2["bands"] += checked
            if not ok and part2["pass"]:
                part2.update({"pass": False, "first_failure": f"{kind}: {why}"})
        merge(g2, name, part2)
        ok, pointer = p201.gate_g2(results["forward"].skeleton, results["adjoint"].skeleton)
        merge(g4, name, {"pass": ok, "first_failure": pointer})
        part5, part6 = gate_adjoint(results["forward"], results["adjoint"])
        merge(g5, name, part5, ("worst_effect_ratio",))
        merge(g6, name, part6, ("worst_excess",))
        by_method = {"forward": by_kind["forward"], "adjoint": by_kind["adjoint"], "auto": by_kind["auto"]}
        skeletons = {m: results[m].skeleton for m in ("forward", "adjoint", "auto")}
        merge(g7, name, p201.gate_g5(name, spec, by_method, skeletons))
        observations[name] = dict(obs, chosen=g7["problems"][name].get("chosen"),
                                  expected=g7["problems"][name].get("expected"),
                                  wall_s={k: r["wall_s"] for k, r in by_kind.items()},
                                  peak_rss_kb={k: r["peak_rss_kb"] for k, r in by_kind.items()})
        del results, skeletons
    for gate in (g1, g2, g3, g4, g5, g6, g7):
        if len(gate["problems"]) != len(PROBLEMS):
            gate.update({"pass": False, "first_failure": gate["first_failure"] or "a problem was not checked"})
    gates.update({"G1": g1, "G2": g2, "G3": g3, "G4": g4, "G5": g5, "G6": g6, "G7": g7})
    timing = {m: [runs[f"A_timing{r}_{m}"] for r in range(1, TIMING_REPEATS + 1)] for m in ("forward", "adjoint")}
    observations["A_timing"] = {m: {"wall_s": [r["wall_s"] for r in rs], "peak_rss_kb": [r["peak_rss_kb"] for r in rs]}
                                for m, rs in timing.items()}
    gates["G8"], gates["G9"] = p201.gate_g6(timing, ratio), p201.gate_g7(timing)
    return finish(gates, observations)


def finish(gates, observations):
    required = ("G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8", "G9", "G10")
    passed = all(gates.get(g, {}).get("pass") for g in required)
    return {"schema": SCHEMA, "verdict": "P202-PASS" if passed else "P202-FAIL",
            "gates": dict(sorted(gates.items())), "observations": observations}


# ----------------------------------------------------------------------------------------------------- driver
def load_record():
    if not RECORD.is_file():
        sys.exit(f"check_p202: no {RECORD.relative_to(ROOT)}: run the harness first")
    record = json.loads(RECORD.read_text())
    if record.get("schema") != RECORD_SCHEMA:
        sys.exit(f"check_p202: {RECORD.relative_to(ROOT)} is not {RECORD_SCHEMA}")
    return record


def check():
    record = load_record()
    verdict = evaluate(record,
                       lambda run: p201a.open_checked(run["result"], run["result_sha256"], "result"),
                       lambda run: p201.read_file(run["spec"], run["spec_sha256"], "problem"))
    verdict["record_sha256"] = p201.sha256(RECORD)
    return verdict


# --------------------------------------------------------------------------------------------------- selftest
def xs(row, value, sigma=0.1, covered=True, lmf=-1, outside=0.0):
    parameter = {"library_row": row, "collapsed_cross_section_b": sigma, "covariance_covered": covered,
                 "covariance_excluded": False, "LMF": lmf}
    if outside:
        parameter["uncovered_rate_fraction"] = outside
    return {"parameter": parameter, "value": value, "unit": "Bq g^-1 barn^-1"}


def decay(nuclide, value, lam=1e-3, covered=True):
    return {"parameter": {"nuclide": nuclide, "lambda_s": lam, "covered": covered}, "value": value, "unit": "x"}


def band_with_counts(sensitivities, decays=None, nominal=10.0):
    """A band whose count fields are the rule's (its numbers are synthetic)."""
    band = {"nominal": nominal, "unit": "Bq g^-1", "mf33_standard_uncertainty": 0.5, "sensitivities": sensitivities,
            "channels": [{"channel": "cross_section_mf33", "status": "propagated", "standard_uncertainty": 0.5}]}
    if decays is not None:
        band["decay_sensitivities"] = decays
        band["channels"].append({"channel": "decay_constants", "status": "propagated", "standard_uncertainty": 0.1})
    expected = expected_counts(band)
    for key, value in expected["band"].items():
        if key in ("parameters_from_reaction_total", "parameters_with_uncovered_energies",
                   "largest_uncovered_rate_fraction") and value == 0:
            continue
        band[key] = value
    for channel in band["channels"]:
        channel.update(expected["channels"][channel["channel"]])
    return band


def result_of(bands, t_s=1.0):
    return {"spec_title": "t", "ms": 1.0, "ledger": {"uncertainty": {"covered": 3}},
            "steps": [{"step": 0, "t_s": t_s, "inventory": [{"nuclide": "Mn56", "atoms_per_g": 5.0}],
                       "numerical_floor_atoms_per_g": 1e-20,
                       "uncertainty": {"method": "first-order", "responses": bands}}]}


def synthetic_case():
    """(record, results by run id, specs by run id): a passing set. The baseline counts the roundoff parameter."""
    base_band = band_with_counts([xs(0, 50.0), xs(1, 1e-12, covered=False)], [decay("Mn56", 2.0)])
    base_band.update(total_parameters=2, coverage="partial")
    base_band["channels"][0].update(total_parameters=2, coverage="partial")
    new_band = band_with_counts([xs(0, 50.0), xs(1, 1e-12, covered=False)], [decay("Mn56", 2.0)])
    runs, results, specs = {}, {}, {}
    for run_id in plan():
        name, kind = run_id.split("_", 1)[0], run_id.rsplit("_", 1)[1]
        method = "forward" if kind == "base" else kind
        actual = "adjoint" if method == "auto" else method
        runs[run_id] = {"exit": 0, "result": run_id, "spec": run_id, "kind": kind,
                        "wall_s": 10.0 if actual == "forward" else 2.0, "peak_rss_kb": 1000,
                        "tangents": 100, "tracked_states": 10}
        result = result_of({"activity:Mn56": copy.deepcopy(base_band if kind == "base" else new_band)})
        if actual == "adjoint":
            result["ledger"]["uncertainty"]["sensitivity_method"] = "adjoint"
        results[run_id] = result
        specs[run_id] = {"schedule": [{}] * 3, "uncertainty": {"responses": ["a"] * 5}}
    return {"observe": {"runs": runs}}, results, specs


def run_case(directory, record, results, specs, ratio=2.0):
    sub = Path(tempfile.mkdtemp(dir=directory))
    files = p201a.written(sub, results)
    return evaluate(record, lambda run: files[run["result"]], lambda run: specs[run["spec"]], ratio)


def selftest():
    # the rule
    assert not counts(0.0, 0.0) and counts(1e-300, 0.0)
    assert not counts(1e-11, 100.0) and not counts(-1e-10, 100.0) and counts(1.1e-10, 100.0)
    band = band_with_counts([xs(0, 50.0), xs(1, 1e-12, covered=False), xs(2, -1e-12, outside=0.9)])
    assert band["coverage"] == "complete" and band["total_parameters"] == 1, band
    assert counts_mismatch(band) is None
    real = band_with_counts([xs(0, 50.0), xs(1, 1e-4, covered=False), xs(2, -1e-4, outside=0.9),
                             xs(3, 1.0, lmf=10)])
    assert (real["covered_parameters"], real["total_parameters"]) == (3, 4)
    assert real["parameters_with_uncovered_energies"] == 1 and real["parameters_from_reaction_total"] == 1
    assert real["coverage"] == "partial" and counts_mismatch(real) is None
    wrong = copy.deepcopy(real)
    wrong["total_parameters"] = 5
    assert counts_mismatch(wrong).startswith("total_parameters")
    wrong = copy.deepcopy(band)
    wrong["channels"][0]["coverage"] = "partial"
    assert "cross_section_mf33.coverage" in counts_mismatch(wrong)
    with_decay = band_with_counts([xs(0, 50.0)], [decay("Mn56", 2.0), decay("X", 1e-20, covered=False)])
    assert with_decay["coverage"] == "complete" and counts_mismatch(with_decay) is None
    uncovered_decay = band_with_counts([xs(0, 50.0)], [decay("Mn56", 2.0), decay("X", 1.0, covered=False)])
    assert uncovered_decay["coverage"] == "partial"
    # grew
    assert grew(real, band) is None and grew(band, real) is not None
    # straddlers and effects
    f = band_with_counts([xs(0, 50.0), xs(1, 1.05e-10)])          # effect 1.05e-11 > 1e-11: counted
    a = band_with_counts([xs(0, 50.0), xs(1, 0.95e-10)])          # 0.95e-11 <= 1e-11: not counted
    assert reported_counts(f) != reported_counts(a)
    assert straddlers_explain(f, a) is None                        # both within 10x the threshold (1e-10)
    far = band_with_counts([xs(0, 50.0), xs(1, 1e-6)])
    near0 = band_with_counts([xs(0, 50.0), xs(1, 0.0)])
    assert straddlers_explain(far, near0) is not None
    assert compare_effects(f, f)[:2] == (True, 0.0)
    ok, ratio, _ = compare_effects(f, a)                             # d effect 1e-12 / 10 = 1e-13
    assert ok and 0.0 < ratio < SENSITIVITY_EFFECT_TOL
    assert not compare_effects(far, near0)[0]                      # d effect 1e-7 / 10
    swapped = copy.deepcopy(f)
    swapped["sensitivities"].reverse()
    assert "different parameter" in compare_effects(f, swapped)[2]
    # the whole verdict
    with tempfile.TemporaryDirectory() as directory:
        record, results, specs = synthetic_case()
        verdict = run_case(directory, record, results, specs)
        assert verdict["verdict"] == "P202-PASS", json.dumps(verdict["gates"], indent=1)[:3000]
        assert verdict["observations"]["A"]["total_parameters_before"] == 2
        assert verdict["observations"]["A"]["total_parameters_after"] == 1
        assert verdict["observations"]["A"]["complete_after"] == 1

        def broken(edit, ratio=2.0):
            r, res, sp = synthetic_case()
            edit(r, res, sp)
            return run_case(directory, r, res, sp, ratio)

        band_of = lambda res, run_id: res[run_id]["steps"][0]["uncertainty"]["responses"]["activity:Mn56"]  # noqa
        v = broken(lambda r, res, sp: band_of(res, "C_forward").update(mf33_standard_uncertainty=0.6))
        assert not v["gates"]["G1"]["pass"] and not v["gates"]["G6"]["pass"]
        v = broken(lambda r, res, sp: res["D_forward"]["steps"][0].update(t_s=2.0))
        assert not v["gates"]["G1"]["pass"] and "/steps/0/t_s" in v["gates"]["G1"]["first_failure"]
        v = broken(lambda r, res, sp: res["D_forward"]["steps"][0]["uncertainty"].update(method="other"))
        assert not v["gates"]["G1"]["pass"]
        v = broken(lambda r, res, sp: band_of(res, "E_adjoint").update(total_parameters=7))
        assert not v["gates"]["G2"]["pass"] and v["gates"]["G2"]["first_failure"].startswith("E: adjoint")
        v = broken(lambda r, res, sp: band_of(res, "F_base").update(total_parameters=0))
        assert not v["gates"]["G3"]["pass"]
        v = broken(lambda r, res, sp: band_of(res, "G_adjoint")["sensitivities"][0].update(value=50.001))
        assert not v["gates"]["G5"]["pass"]
        v = broken(lambda r, res, sp: band_of(res, "G_adjoint")["decay_sensitivities"][0].update(value=2.0 + 1e-9))
        assert v["gates"]["G5"]["pass"], "a decay effect of 1e-12 of the nominal is within G5"
        v = broken(lambda r, res, sp: r["observe"]["runs"]["B_auto"].update(exit=2))
        assert not v["gates"]["G10"]["pass"] and v["verdict"] == "P202-FAIL"
        v = broken(lambda r, res, sp: r["observe"]["runs"].pop("A_timing1_adjoint"))
        assert v["gates"]["G10"]["missing"] == ["A_timing1_adjoint"]
        v = broken(lambda r, res, sp: res["A_auto"]["ledger"]["uncertainty"].pop("sensitivity_method"))
        assert not v["gates"]["G7"]["pass"]
        assert run_case(directory, record, results, specs, ratio=6.0)["gates"]["G8"]["pass"] is False
        v = broken(lambda r, res, sp: r["observe"]["runs"]["A_timing2_adjoint"].update(peak_rss_kb=1100))
        assert not v["gates"]["G9"]["pass"]
    print("check_p202 selftest: PASS")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-write", action="store_true", help="do not write the verdict; compare with the committed one")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        selftest()
        return 0
    verdict = check()
    for gate, part in verdict["gates"].items():
        print(f"{gate}: {'pass' if part['pass'] else 'FAIL'}"
              + (f" ({part['first_failure']})" if part.get("first_failure") else ""))
    print(verdict["verdict"])
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.no_write:
        if VERDICT.is_file() and VERDICT.read_text() != text:
            print(f"check_p202: {VERDICT.relative_to(ROOT)} differs from the recomputed verdict", file=sys.stderr)
            return 1
    else:
        VERDICT.write_text(text)
        print(f"verdict -> {VERDICT.relative_to(ROOT)}")
    return 0 if verdict["verdict"] == "P202-PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
