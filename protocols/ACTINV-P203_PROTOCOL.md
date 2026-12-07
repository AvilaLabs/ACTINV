# ACTINV-P203 — geometry self-shielding with the potential-scattering background, on P178's held-out models

## Question

ACTINV's geometry self-shielding (the universal sigmoid curve, `self_shielding.geometry`) gives each resonance an
optical thickness from its own nuclide's density alone. In a mixture, the other nuclides scatter neutrons back into
the resonance, so a minor constituent is over-shielded. P177 found this in steel, where Mo-98 capture came out
up to 36% low (r = −0.453 at S:40-50).

The candidate, `background: "potential"`, divides each resonance's z by `1 + y·Σ_m`. Here Σ_m is the macroscopic
potential scattering of the material's other nuclides (`4π a² ((A+1)/A)²` per atom, with the ENDF channel radius) and
y is the effective length. For a pure absorber this is the published curve.

**Question:** on P178's four held-out fusion materials, how close does it bring geometry-mode resonance-capture
rates to OpenMC's continuous-energy rates on the same data?

## What was seen before registration

The choice was made on P173's four models (steel S, tungsten W, CuCrZr C, concrete K), with P177's foil
conventions. The run used the rebuilt library below and the binary of this commit, and was unregistered. Capture r
against P173's OpenMC rates:

| Arm | Description | Worst \|r\| in S | Worst \|r\| in C |
|---|---|---|---|
| A2 | P177's arm: foil as thick as the region, no background | 0.453 (Mo-98) | 0.045 |
| P2 | the same foil with `background: "potential"` | 0.115 (Mo-98, S:40-50) | 0.029 |
| P3 | P2 with the whole body's thickness | 0.135 | 0.033 |

- A2 reproduces P177's recorded values: Mo-98 at −0.121, −0.289 and −0.453, and Cu-63 within 0.003.
- P2's other steel capture rows: Mn-55, Co-59 and Cr-50 are within 0.033 of OpenMC, and Fe-58 within 0.042.
- W and K are within 0.032 under every arm, as in P177.

P2 is chosen. Nothing about P178's models has been looked at except a flat-flux rehearsal, which reads no OpenMC
result and scores nothing.

## Inputs (no transport)

- **OpenMC.** P178's committed record: `results/p178_ce_rates.json`, and `results/p178/openmc_{E,I,H,B}.json` for
  the flux, atom densities and densities. These are P178's 143 rows over four models:
  - E: Eurofer-97, 3 shells;
  - I: Inconel 718, 3 shells;
  - H: W-7Ni-3Fe, 3 shells;
  - B: copper, 2 shells.
- **Evaluations.** NNDC's ENDF/B-VIII.1 neutron archive (SHA-256 `decff900…`). Each material nuclide's tape is
  copied unchanged to `~/nuclear-data/endfb-viii.1-p203/stage/<OpenMC name>.endf`, and the harness checks it
  byte for byte against the archive's.
- **Library.** The same 77 tapes, built with `actinv build-library STAGE endfb81_models_709g.npz --profile endfb8
  --temperature-K 293.6 --groups fispact-709 --workers 2 --continue-on-error true` (SHA-256 `51087931…`). Its unscaled
  fold equals P178's `R_actinv` in all 143 rows (relative difference 0.0, checked before registration). It is the
  data of P178's library for these targets.
- **Binary.** The release build of this registration commit.

## Arms

Per region, two `actinv run`s, both built as P178's mixture run but with this section in place of the mixture:

```
"geometry": {"shape": "foil", "length_cm": <shell thickness>, "density_g_cm3": <the model's>,
             "resonance_files": <every material nuclide's tape whose first MF=2 range is resolved>,
             "profile": "endfb8"}
```

- **G** is the section as shown, the published curve. It is a reference and is not scored.
- **P** adds `"background": "potential"`. It is the scored arm.

Each reaction's rate is P178's fold (`p178_ce_rates.mixture_reaction`). The library's group cross sections are scaled
by the factors the run's ledger applied, then collapsed with OpenMC's tallied flux. r and its standard error follow
P178's `add_mixture_to_rows`, with arm P in place of the mixture.

## Gates (`controls/check_p203.py`)

- **G0.** The SHA-256s of this protocol, `controls/p203_geometry.py` and `controls/check_p203.py` are in
  `protocols/protocol_hash.txt`.
- **G1 (inputs).** The checker reads the record, which the sealed harness assembled from four model documents.
  - None of the four is a rehearsal.
  - Each comes from a clean tree at the registration commit.
  - All four use one binary, the pinned library and the harness's constants.
  - P178's record is the committed one.
  - Control: the library's unscaled fold equals P178's `R_actinv` to 1e-12 relative in every scored row.
- **G2 (runs).** Every region has both arms. Arm P's ledger reports the background (`background_per_cm`), and arm
  G's does not. Every row P178 scored is scored by both arms.
- **G3.** CI is green on the evidence commit.

P203-PASS when G0–G3 hold. The outcome below decides what may be said.

## Outcome (arm P, P178's used rows)

A row is used, and is material, by `check_p178`'s rules, unchanged:
- **used:** OpenMC's relative standard error is at most 0.5%, and both rates are scored;
- **material:** |x| > 0.05 and |x| > 3 se(x).

The controls hold when no used threshold-reaction row moves by more than 0.01, and none becomes material.

- **QUALIFIED:** the controls hold, and no used capture row is material in r_P, where at least one is material in r.
- **IMPROVES:** the controls hold, and fewer capture rows are material in r_P than in r. In every model, the largest
  |r_P| over capture rows is also at most the largest |r|.
- **NOT IMPROVED:** otherwise.

## Consequences

- **QUALIFIED or IMPROVES.** The handbook replaces "This option is not yet qualified against transport" with the
  allowed sentence. The default stays `"none"`: changing it would change every geometry result, and that is its own
  decision.
- **NOT IMPROVED.** The handbook says so, and the option stays as it is.

Either way, mixture self-shielding (P178, P190) remains the qualified method.

## Allowed sentences (from the verdict, verbatim)

QUALIFIED: "On four fusion materials held out from its development (Eurofer-97, Inconel 718, a W-Ni-Fe heavy alloy
and copper), ACTINV's geometry self-shielding with the potential-scattering background brought every listed
resonance-capture rate within {x}% of OpenMC's continuous-energy rate on the same ENDF/B-VIII.1 data, where the
unshielded rates differed by up to {y}%."

IMPROVES: "On four fusion materials held out from its development, ACTINV's geometry self-shielding with the
potential-scattering background cut the largest resonance-capture difference from OpenMC's continuous-energy rates on
the same ENDF/B-VIII.1 data from {y}% to {x}%."

With either, when some listed capture rows are not used, the checker adds: "{k} of {n} listed capture rows were not
scored or did not reach a 0.5% standard error and are not covered by that sentence."

## Commands (coordinator, each in the bounded scope)

```
python3 controls/p203_geometry.py run --model E    # then I, H, B
python3 controls/p203_geometry.py assemble
python3 controls/check_p203.py
```
