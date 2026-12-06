//! Part 61 class checks from table sums, and the per-class endpoint evaluation.

use super::*;

/// One normalized table sum and whether it is a mixture (more than one contributor), which makes
/// the boundary strict.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SumCheck {
    pub normalized_sum: f64,
    pub strict: bool,
}

impl SumCheck {
    /// True when the normalized sum is below 1 for a mixture, or at most 1 otherwise.
    pub fn passes(&self) -> bool {
        if self.strict {
            self.normalized_sum < 1.0
        } else {
            self.normalized_sum <= 1.0
        }
    }
}

pub(super) const CLASSES: [WasteClass; 3] = [WasteClass::A, WasteClass::B, WasteClass::C];

/// The class from the Table 1 and Table 2 checks of each of A, B and C: the smallest class whose
/// two sums pass, else above Class C. The class is non-decreasing in every sum.
pub fn class_of_checks(checks: &[[SumCheck; 2]; 3]) -> WasteClass {
    for (i, class) in CLASSES.iter().enumerate() {
        if checks[i].iter().all(SumCheck::passes) {
            return *class;
        }
    }
    WasteClass::AboveClassC
}

pub(super) fn class_name(class: WasteClass) -> &'static str {
    match class {
        WasteClass::A => "A",
        WasteClass::B => "B",
        WasteClass::C => "C",
        WasteClass::AboveClassC => "above_class_c",
        WasteClass::Unknown => "unknown",
    }
}

pub(super) fn class_rank(class: WasteClass) -> u8 {
    match class {
        WasteClass::A => 0,
        WasteClass::B => 1,
        WasteClass::C => 2,
        WasteClass::AboveClassC => 3,
        WasteClass::Unknown => 4,
    }
}

/// Table 1 and Table 2 (column 1, 2, 3) sums as the evaluator reports them before normalization.
pub(super) fn raw_sums(ev: &Evaluation) -> Result<[f64; 4], String> {
    let get = |target: WasteClass, table: u8, column: Option<u8>| -> Result<f64, String> {
        ev.constraints
            .iter()
            .find(|c| c.target_class == target && c.table == table && c.column == column)
            .map(|c| c.source_sum_fraction)
            .ok_or_else(|| "the evaluation lacks a class constraint".to_owned())
    };
    Ok([
        get(WasteClass::C, 1, None)?,
        get(WasteClass::A, 2, Some(1))?,
        get(WasteClass::B, 2, Some(2))?,
        get(WasteClass::C, 2, Some(3))?,
    ])
}

pub(super) fn constraint(
    ev: &Evaluation,
    target: WasteClass,
    table: u8,
    column: Option<u8>,
) -> Result<&ClassConstraint, String> {
    ev.constraints
        .iter()
        .find(|c| c.target_class == target && c.table == table && c.column == column)
        .ok_or_else(|| "the evaluation lacks a class constraint".to_owned())
}

pub(super) fn sum_check(c: &ClassConstraint) -> SumCheck {
    SumCheck {
        normalized_sum: c.normalized_sum,
        strict: c.strict,
    }
}

/// Table 1's normalization: the sum divided by 1 for Class C and by 0.1 for A and B.
pub(super) fn table1_threshold(target: WasteClass) -> f64 {
    if target == WasteClass::C {
        1.0
    } else {
        0.1
    }
}

/// Everything the Part 61 endpoints need besides the element runs: one `waste budget` setup per
/// `waste_class` endpoint, which carries the rule pack, geometry and nuclide properties.
pub(super) struct ClassContext {
    pub(super) endpoint: usize,
    pub(super) target: WasteClass,
    pub(super) setup: waste_budget::Setup,
    pub(super) basis: BTreeMap<String, waste_budget::Basis>,
    /// The fixed external-tritium offset of each class constraint.
    pub(super) external: BTreeMap<waste_budget::ConstraintKey, f64>,
    /// The `actinv-waste-budget-1` document the setup was built from, so a sampled screen can rebuild
    /// it with the properties of nuclides only a sample makes active.
    pub(super) doc: Value,
}

/// The class basis of every element of a set of element runs.
pub(super) fn class_basis(
    setup: &waste_budget::Setup,
    runs: &ElemRuns,
) -> Result<BTreeMap<String, waste_budget::Basis>, String> {
    let mut basis = BTreeMap::new();
    for (e, by_step) in runs {
        let steps: Vec<Value> = by_step
            .iter()
            .map(|(k, t)| json!({"step": k, "t_s": t.t_s, "activity_Bq_per_g": t.activity}))
            .collect();
        let run = json!({"mode": "coupled", "steps": steps});
        let (b, _record) = waste_budget::element_basis(setup, e, &run)?;
        basis.insert(e.clone(), b);
    }
    Ok(basis)
}

pub(super) fn eval_activities(
    cx: &waste_budget::Setup,
    activities_bq: &BTreeMap<String, f64>,
    h3_bq: f64,
) -> Result<Evaluation, String> {
    let mut activities = activities_bq.clone();
    if h3_bq > 0.0 {
        waste_budget::merge_activity(&mut activities, "H3", h3_bq)?;
    }
    evaluate_component(
        &cx.rules,
        cx.b.waste_type,
        cx.geometry,
        &activities,
        &cx.b.nuclide_properties,
    )
}

/// The class evaluation of a composition at a step from the element runs.
pub(super) fn eval_composition(
    cx: &waste_budget::Setup,
    runs: &ElemRuns,
    step: u64,
    comp: &Comp,
) -> Result<Evaluation, String> {
    let mut act: BTreeMap<String, f64> = BTreeMap::new();
    for (e, w) in comp {
        let t = runs
            .get(e)
            .and_then(|m| m.get(&step))
            .ok_or_else(|| format!("no elemental solve for {e} at step {step}"))?;
        for (n, a) in &t.activity {
            *act.entry(n.clone()).or_default() += w / 100.0 * a * cx.b.mass_g;
        }
    }
    let (h3, _) = waste_budget::external_at(&cx.b.external_tritium, step)?;
    eval_activities(cx, &act, h3)
}

/// The class evaluation of a solved run at a step. A full solve can hold a nuclide that no element
/// run has (one at round-off level, such as Pd115 a day after irradiation), so its properties are
/// derived from the decay data here rather than left unknown.
pub(super) fn eval_solved(
    cx: &waste_budget::Setup,
    t: &ElemTarget,
    step: u64,
    prepared: &actinv_core::run::PreparedRun,
) -> Result<Evaluation, String> {
    let mut act: BTreeMap<String, f64> = t
        .activity
        .iter()
        .map(|(n, a)| (n.clone(), a * cx.b.mass_g))
        .collect();
    let (h3, _) = waste_budget::external_at(&cx.b.external_tritium, step)?;
    let missing: BTreeSet<String> = act
        .keys()
        .filter(|n| !cx.b.nuclide_properties.contains_key(*n))
        .cloned()
        .collect();
    if missing.is_empty() {
        return eval_activities(cx, &act, h3);
    }
    let mut properties = cx.b.nuclide_properties.clone();
    properties.extend(crate::waste_composition_verify::derive_properties(
        prepared, &missing,
    )?);
    if h3 > 0.0 {
        waste_budget::merge_activity(&mut act, "H3", h3)?;
    }
    evaluate_component(&cx.rules, cx.b.waste_type, cx.geometry, &act, &properties)
}

pub(super) fn class_json(ev: &Evaluation, target: WasteClass) -> Result<Value, String> {
    let mut binding = Vec::new();
    for c in ev.constraints_for_class(target)? {
        binding.push(json!({
            "table": c.table, "column": c.column, "normalized_sum": c.normalized_sum,
            "strict": c.strict, "passes": c.passes, "nuclides": c.contributors,
        }));
    }
    Ok(json!({
        "class": class_name(ev.class),
        "meets_target": waste_budget::class_at_most(ev.class, target),
        "target_class_constraints": binding,
    }))
}

/// The result of a class endpoint at one target.
pub(super) struct ClassOutcome {
    pub(super) json: Value,
    pub(super) nominal: WasteClass,
    pub(super) worst: WasteClass,
    /// Binding (largest nominal normalized sum) constraint of the target class: contribution per impurity.
    pub(super) contributions: BTreeMap<String, f64>,
}

pub(super) fn class_target(
    cx: &ClassContext,
    frame: &Frame,
    runs: &ElemRuns,
    step: u64,
    requests: &mut Vec<Request>,
) -> Result<ClassOutcome, String> {
    let s = &cx.setup;
    // Pure-element raw table sums: the linear basis of every class constraint.
    let mut pure: BTreeMap<String, [f64; 4]> = BTreeMap::new();
    for (e, by_step) in runs {
        let t = &by_step[&step];
        // A pure element at 100 wt% is the 1 g run scaled by the component mass.
        let ev = eval_solved_without_external(s, t)?;
        if ev.coverage != actinv_core::waste::Coverage::Complete {
            return Err(format!(
                "basis {e} has incomplete property coverage at step {step}: {:?}",
                ev.unknown_nuclides
            ));
        }
        pure.insert(e.clone(), raw_sums(&ev)?);
    }
    let (h3, _) = waste_budget::external_at(&s.b.external_tritium, step)?;
    let offset = if h3 > 0.0 {
        raw_sums(&eval_activities(s, &BTreeMap::new(), h3)?)?
    } else {
        [0.0; 4]
    };
    let mut results = Vec::new();
    for (k, off) in offset.iter().enumerate() {
        let r: BTreeMap<String, f64> = pure.iter().map(|(e, v)| (e.clone(), v[k])).collect();
        let eval = Evaluator::Linear {
            r: &r,
            offset: *off,
        };
        results.push(analyse_scalar(frame, &eval, None)?);
    }

    let nominal_comp = frame.comp(&frame.nominal())?;
    let nominal_ev = eval_composition(s, runs, step, &nominal_comp)?;
    let matrix_ev = eval_composition(s, runs, step, &frame.comp(&BTreeMap::new())?)?;
    requests.push(Request {
        id: "nominal".into(),
        comp: nominal_comp,
        endpoint: cx.endpoint,
        step,
        role: "nominal".into(),
        expected: Expected::Class(snapshot(&nominal_ev)?),
    });

    // Worst case: each raw sum maximised over the box at its own corner, then classified.
    let mut corner_evs = Vec::new();
    let names = [
        "table_1",
        "table_2_column_1",
        "table_2_column_2",
        "table_2_column_3",
    ];
    for (k, res) in results.iter().enumerate() {
        let comp = frame.comp(&res.worst_weights)?;
        let ev = eval_composition(s, runs, step, &comp)?;
        requests.push(Request {
            id: format!("worst_{}", names[k]),
            comp,
            endpoint: cx.endpoint,
            step,
            role: format!("worst_case_{}", names[k]),
            expected: Expected::Class(snapshot(&ev)?),
        });
        corner_evs.push(ev);
    }
    let mut checks = [[SumCheck {
        normalized_sum: 0.0,
        strict: false,
    }; 2]; 3];
    let mut worst_rows = Vec::new();
    for (i, target) in CLASSES.iter().enumerate() {
        let t1 = constraint(&corner_evs[0], *target, 1, None)?;
        let t2 = constraint(&corner_evs[1 + i], *target, 2, Some(1 + i as u8))?;
        checks[i] = [sum_check(t1), sum_check(t2)];
    }
    let worst = class_of_checks(&checks);
    let ti = CLASSES
        .iter()
        .position(|c| *c == cx.target)
        .ok_or("class endpoint target must be A, B or C")?;
    for (j, name) in [(0usize, "table_1"), (1 + ti, names[1 + ti])] {
        let table_check = checks[ti][usize::from(j != 0)];
        let c = if j == 0 {
            constraint(&corner_evs[0], cx.target, 1, None)?
        } else {
            constraint(&corner_evs[j], cx.target, 2, Some(1 + ti as u8))?
        };
        let corner: Value = json!(results[j].worst_corner);
        worst_rows.push(json!({
            "constraint": name,
            "table": c.table, "column": c.column,
            "normalized_sum_max": table_check.normalized_sum,
            "strict": table_check.strict, "passes": table_check.passes(),
            "corner": corner, "nuclides": c.contributors,
        }));
    }

    let worst_binding = worst_rows
        .iter()
        .max_by(|a, b| {
            let x = a["normalized_sum_max"].as_f64().unwrap_or(0.0);
            let y = b["normalized_sum_max"].as_f64().unwrap_or(0.0);
            x.total_cmp(&y)
        })
        .cloned()
        .unwrap_or(Value::Null);

    // Attribution to the target class's binding constraint at nominal.
    let thr = table1_threshold(cx.target);
    let n_t1 = constraint(&nominal_ev, cx.target, 1, None)?.normalized_sum;
    let n_t2 = constraint(&nominal_ev, cx.target, 2, Some(1 + ti as u8))?.normalized_sum;
    let (bk, scale, bname) = if n_t1 >= n_t2 {
        (0usize, 1.0 / thr, "table_1")
    } else {
        (1 + ti, 1.0, names[1 + ti])
    };
    let mut contributions = BTreeMap::new();
    let mut imps = Map::new();
    let mut order: Vec<(String, f64)> = Vec::new();
    for (e, r) in &results[bk].impurities {
        let g = r.gradient.map(|x| x * scale);
        let cn = r.contribution_nominal.map(|x| x * scale);
        let cm = r.contribution_max.map(|x| x * scale);
        contributions.insert(e.clone(), cn.unwrap_or(0.0));
        order.push((e.clone(), cn.unwrap_or(0.0)));
        imps.insert(
            e.clone(),
            json!({
                "gradient_normalized_sum_per_wt_pct": opt_num(g),
                "contribution_nominal": opt_num(cn),
                "contribution_at_max": opt_num(cm),
            }),
        );
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));

    let json = json!({
        "response": format!("waste_class:{}", class_name(cx.target)),
        "target_class": class_name(cx.target),
        "nominal_class": class_name(nominal_ev.class),
        "matrix_only": class_json(&matrix_ev, cx.target)?,
        "nominal": class_json(&nominal_ev, cx.target)?,
        "worst_case": {
            "class": class_name(worst),
            "meets_target": waste_budget::class_at_most(worst, cx.target),
            "method": "each Part 61 table sum maximised over the range box at its own corner (exact, the sums are linear), then classified; a conservative bound, since the class is non-decreasing in every sum",
            "binding": worst_binding,
            "target_class_constraints": worst_rows,
        },
        "binding_constraint_at_nominal": bname,
        "impurities": imps,
        "ranking": order.iter().map(|(e, _)| e.clone()).collect::<Vec<_>>(),
    });
    Ok(ClassOutcome {
        json,
        nominal: nominal_ev.class,
        worst,
        contributions,
    })
}

/// One sample's class at a target: at nominal and over the ranges, and each impurity's nominal
/// contribution to the target class's binding constraint.
pub(super) struct ClassLevel {
    pub(super) nominal: WasteClass,
    pub(super) worst: WasteClass,
    pub(super) contributions: Comp,
}

/// The class arithmetic of `class_target` on any set of element runs, without the JSON or the
/// verification requests.
pub(super) fn class_levels(
    cx: &ClassContext,
    frame: &Frame,
    runs: &ElemRuns,
    step: u64,
) -> Result<ClassLevel, String> {
    let s = &cx.setup;
    let mut pure: BTreeMap<String, [f64; 4]> = BTreeMap::new();
    for (e, by_step) in runs {
        let ev = eval_solved_without_external(s, &by_step[&step])?;
        if ev.coverage != actinv_core::waste::Coverage::Complete {
            return Err(format!(
                "basis {e} has incomplete property coverage at step {step}: {:?}",
                ev.unknown_nuclides
            ));
        }
        pure.insert(e.clone(), raw_sums(&ev)?);
    }
    let (h3, _) = waste_budget::external_at(&s.b.external_tritium, step)?;
    let offset = if h3 > 0.0 {
        raw_sums(&eval_activities(s, &BTreeMap::new(), h3)?)?
    } else {
        [0.0; 4]
    };
    let mut results = Vec::new();
    for (k, off) in offset.iter().enumerate() {
        let r: BTreeMap<String, f64> = pure.iter().map(|(e, v)| (e.clone(), v[k])).collect();
        let eval = Evaluator::Linear {
            r: &r,
            offset: *off,
        };
        results.push(analyse_scalar(frame, &eval, None)?);
    }
    let nominal_ev = eval_composition(s, runs, step, &frame.comp(&frame.nominal())?)?;
    let mut corner_evs = Vec::new();
    for res in &results {
        let comp = frame.comp(&res.worst_weights)?;
        corner_evs.push(eval_composition(s, runs, step, &comp)?);
    }
    let mut checks = [[SumCheck {
        normalized_sum: 0.0,
        strict: false,
    }; 2]; 3];
    for (i, target) in CLASSES.iter().enumerate() {
        let t1 = constraint(&corner_evs[0], *target, 1, None)?;
        let t2 = constraint(&corner_evs[1 + i], *target, 2, Some(1 + i as u8))?;
        checks[i] = [sum_check(t1), sum_check(t2)];
    }
    let worst = class_of_checks(&checks);
    let ti = CLASSES
        .iter()
        .position(|c| *c == cx.target)
        .ok_or("class endpoint target must be A, B or C")?;
    let thr = table1_threshold(cx.target);
    let n_t1 = constraint(&nominal_ev, cx.target, 1, None)?.normalized_sum;
    let n_t2 = constraint(&nominal_ev, cx.target, 2, Some(1 + ti as u8))?.normalized_sum;
    let (bk, scale) = if n_t1 >= n_t2 {
        (0usize, 1.0 / thr)
    } else {
        (1 + ti, 1.0)
    };
    let mut contributions = BTreeMap::new();
    for (e, r) in &results[bk].impurities {
        let cn = r.contribution_nominal.map(|x| x * scale);
        contributions.insert(e.clone(), cn.unwrap_or(0.0));
    }
    Ok(ClassLevel {
        nominal: nominal_ev.class,
        worst,
        contributions,
    })
}

/// A solved run's class evaluation without the external tritium: the linear basis of the sums.
pub(super) fn eval_solved_without_external(
    cx: &waste_budget::Setup,
    t: &ElemTarget,
) -> Result<Evaluation, String> {
    let act: BTreeMap<String, f64> = t
        .activity
        .iter()
        .map(|(n, a)| (n.clone(), a * cx.b.mass_g))
        .collect();
    eval_activities(cx, &act, 0.0)
}

pub(super) fn interval_json(i: &waste_budget::Interval) -> Value {
    json!({
        "status": i.status,
        "feasible": i.feasible,
        "no_response": i.no_response,
        "lower": i.lower.value,
        "upper_supremum": i.upper.value,
        "supremum_attained": !i.upper.open,
        "binding_constraint": i.upper.binding.as_ref().map(|k| json!({
            "step": k.step, "table": k.table, "column": k.column,
            "nuclides": i.upper.contributors,
        })),
    })
}
