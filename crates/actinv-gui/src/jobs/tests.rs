//! Tests of the job envelope, the command handlers and progress.

use super::files::{bounded, headline};
use super::*;
use actinv_cli::optimize;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fresh directory under the system temporary directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "actinv-gui-jobs-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn envelope(command: &str, out_dir: &Path, document: Value, args: Value) -> String {
    json!({
        "schema": JOB_SCHEMA,
        "command": command,
        "document": document,
        "out_dir": out_dir,
        "args": args,
    })
    .to_string()
}

fn job(command: Command, out_dir: &Path, document: Value, args: Value) -> Job {
    Job {
        command,
        document,
        out_dir: out_dir.to_path_buf(),
        args,
    }
}

const BOUNDS: &str = r#"{
      "schema": "actinv-waste-bounds-spec-1",
      "rules": "us-nrc-10cfr61.55-v1",
      "components": [{
        "id": "example-component",
        "mass_g": 1000,
        "displaced_volume_cm3": 128.2,
        "waste_type": "general",
        "nuclide_properties": {
          "C14": {"z": 6, "half_life_s": 180808200000, "alpha_emitting": false}
        },
        "external_tritium": {"status": "not_applicable"},
        "targets": [{
          "step": 1,
          "t_s": 0,
          "activity_bounds_bq": {
            "C14": {"lower_bq": 100, "upper_bq": 200}
          },
          "inventory_coverage": "complete",
          "unbounded_inventory_reasons": [],
          "bounds_source": "illustrative declared enclosure",
          "bounds_assumptions": "artificial input; not measured or probability-based"
        }]
      }]
    }"#;

const R2S_SOURCE: &str = concat!(
    r#"{"record":"header","schema":"actinv-r2s-source-1","step":2}"#,
    "\n",
    r#"{"record":"cell","id":"a","bounds_cm":[[0.0,1.0],[0.0,1.0],[0.0,1.0]],"volume_cm3":1.0,"photons_s":3.0,"groups":[{"centroid_eV":1.0e5,"photons_s":1.0},{"centroid_eV":2.0e5,"photons_s":2.0}]}"#,
    "\n",
    r#"{"record":"footer","cell_count":1}"#,
    "\n"
);

const ALARA_SOURCE: &str = concat!(
    r#"{"record":"header","schema":"actinv-r2s-source-1","step":4}"#,
    "\n",
    r#"{"record":"cell","id":"cell-a","bounds_cm":[[0.0,1.0],[0.0,1.0],[0.0,1.0]],"volume_cm3":2.0,"photons_s":3.0,"step_t_s":5000.0,"groups":[{"centroid_eV":1.0e5,"photons_s":1.0},{"centroid_eV":2.0e5,"photons_s":2.0}]}"#,
    "\n",
    r#"{"record":"footer","cell_count":1}"#,
    "\n"
);

#[test]
fn envelope_parses_and_round_trips() {
    let dir = std::env::temp_dir().join("actinv-gui-jobs-envelope");
    let text = envelope("decide", &dir, json!({"a": 1}), json!({"resume": false}));
    let job = Job::from_json(&text).unwrap();
    assert_eq!(job.command, Command::Decide);
    assert_eq!(job.out_dir, dir);
    assert_eq!(job.document["a"], 1);
    assert_eq!(Job::from_json(&job.to_value().to_string()).unwrap(), job);
    // absent args are an empty object
    let bare = json!({"schema": JOB_SCHEMA, "command": "doctor", "out_dir": dir});
    assert_eq!(Job::from_json(&bare.to_string()).unwrap().args, json!({}));
}

#[test]
fn envelope_refusals() {
    let dir = std::env::temp_dir().join("actinv-gui-jobs-refusals");
    let relative = envelope("decide", Path::new("out"), json!({}), json!({}));
    assert!(Job::from_json(&relative).unwrap_err().contains("absolute"));
    let unknown = envelope("frobnicate", &dir, json!({}), json!({}));
    assert!(Job::from_json(&unknown).unwrap_err().contains("frobnicate"));
    let wrong_schema = envelope("decide", &dir, json!({}), json!({})).replace("job-1", "job-9");
    assert!(Job::from_json(&wrong_schema)
        .unwrap_err()
        .contains(JOB_SCHEMA));
    let no_document = envelope("decide", &dir, Value::Null, json!({}));
    assert!(Job::from_json(&no_document)
        .unwrap_err()
        .contains("needs a document"));
    let bad_args = envelope("doctor", &dir, Value::Null, json!([1]));
    assert!(Job::from_json(&bad_args).unwrap_err().contains("args"));
    // a command with no document accepts none
    assert!(Job::from_json(&envelope("doctor", &dir, Value::Null, json!({}))).is_ok());
}

#[test]
fn command_names_round_trip() {
    for command in Command::ALL {
        let value = serde_json::to_value(command).unwrap();
        assert_eq!(value, json!(command.name()));
        assert_eq!(serde_json::from_value::<Command>(value).unwrap(), command);
    }
    let unique: std::collections::BTreeSet<_> = Command::ALL.iter().map(|c| c.name()).collect();
    assert_eq!(unique.len(), Command::ALL.len());
}

#[test]
fn out_dir_must_be_empty_unless_resuming() {
    let scratch = Scratch::new("outdir");
    let created = scratch.path("made/by/the/job");
    let fresh = job(Command::Doctor, &created, Value::Null, json!({}));
    fresh.prepare_out_dir().unwrap();
    assert!(created.is_dir());
    // an existing empty directory is accepted
    fresh.prepare_out_dir().unwrap();

    scratch.write("full/old.json", "{}");
    let full = scratch.path("full");
    let refused = job(Command::Decide, &full, json!({}), json!({}));
    assert!(refused.prepare_out_dir().unwrap_err().contains("not empty"));
    // resume does not open a command that cannot resume
    let decide = job(Command::Decide, &full, json!({}), json!({"resume": true}));
    assert!(decide.prepare_out_dir().is_err());
    let optimize = job(Command::Optimize, &full, json!({}), json!({}));
    assert!(optimize.prepare_out_dir().is_err());
    let resumed = job(Command::Optimize, &full, json!({}), json!({"resume": true}));
    resumed.prepare_out_dir().unwrap();
    // a file is not a directory
    let file = scratch.path("full/old.json");
    let on_file = job(Command::Doctor, &file, Value::Null, json!({}));
    assert!(on_file
        .prepare_out_dir()
        .unwrap_err()
        .contains("not a directory"));
}

#[test]
fn verification_maps_to_exit_three() {
    assert_eq!(
        verification_exit(&json!({"verification": {"verified": true}})),
        0
    );
    assert_eq!(
        verification_exit(&json!({"verification": {"skipped": true}})),
        0
    );
    assert_eq!(
        verification_exit(&json!({"verification": {"verified": false, "max_rel_dev": 1.0}})),
        3
    );
    assert_eq!(verification_exit(&json!({"verification": {}})), 3);
    // no verification object, no check: exit 0 (a decision that is not certified)
    assert_eq!(
        verification_exit(&json!({"verdict": {"certified": false}})),
        0
    );
    assert_eq!(verification_exit(&json!({"verification": "text"})), 0);
}

#[test]
fn result_serialises_with_schema() {
    let result = JobResult {
        command: Command::WasteBounds,
        exit: 3,
        primary: Some(PathBuf::from("/x/main.json")),
        summary: json!({"k": 1}),
        files: vec![PathBuf::from("main.json")],
        message: "m".into(),
    };
    let value = result.to_value();
    assert_eq!(value["schema"], RESULT_SCHEMA);
    assert_eq!(value["command"], "waste-bounds");
    assert_eq!(value["exit"], 3);
    assert_eq!(value["files"], json!(["main.json"]));
    assert_eq!(JobResult::from_value(&value).unwrap(), result);
    assert!(JobResult::from_value(&json!({"schema": "other"})).is_err());
}

#[test]
fn headline_is_small() {
    let doc = json!({
        "schema": "s", "ok": true, "n": 3, "long": "x".repeat(500),
        "cells": [1, 2, 3], "nested": {"a": 1},
    });
    assert_eq!(
        headline(&doc),
        json!({"schema": "s", "ok": true, "n": 3, "n_cells": 3})
    );
    let big = json!({"schema": "s", "rows": vec![1; 20_000]});
    assert_eq!(bounded(big), json!({"schema": "s", "n_rows": 20000}));
}

#[test]
fn optimize_progress_reads_the_ledger_and_the_plan() {
    let scratch = Scratch::new("opt-progress");
    let dir = scratch.path("run");
    assert!(progress(&Command::Optimize, &dir).is_none());
    scratch.write(
        "run/optimize_ledger.jsonl",
        "{\"eval_id\":0}\n{\"eval_id\":1}\n{\"eval_id\":2}\n{\"eval",
    );
    // no spec yet: the count alone
    let p = progress(&Command::Optimize, &dir).unwrap();
    assert_eq!((p.done, p.total), (3, None));
    scratch.write(
        "run/input.json",
        r#"{"optimizer": {"init_points": 4, "refine_points": 6}}"#,
    );
    let p = progress(&Command::Optimize, &dir).unwrap();
    assert_eq!((p.done, p.total), (3, Some(10)));
    // the plan is capped at the optimizer's own limit
    scratch.write(
        "run/input.json",
        r#"{"optimizer": {"init_points": 500, "refine_points": 500}}"#,
    );
    let p = progress(&Command::Optimize, &dir).unwrap();
    assert_eq!(p.total, Some(optimize::MAX_EVALS));
}

#[test]
fn study_progress_reads_the_record_then_the_case_folders() {
    let scratch = Scratch::new("study-progress");
    let dir = scratch.path("run");
    assert_eq!(
        progress(&Command::StudyRun, &dir),
        Some(Progress {
            done: 0,
            total: None,
            note: "cases run".into()
        })
    );
    scratch.write("run/manifest.json", r#"{"n_cases": 5, "cases": []}"#);
    scratch.write("run/cases/a/out.json", "{}");
    scratch.write("run/cases/b/out.json", "{}");
    scratch.write("run/cases/c/spec.json", "{}");
    let p = progress(&Command::StudyRun, &dir).unwrap();
    assert_eq!((p.done, p.total), (2, Some(5)));
    scratch.write(
        "run/study_record.json",
        r#"{"status": "partial", "cases_completed": 3, "cases_declared": 5}"#,
    );
    let p = progress(&Command::StudyRun, &dir).unwrap();
    assert_eq!((p.done, p.total), (3, Some(5)));
    scratch.write(
        "run/study_record.json",
        r#"{"status": "complete", "population": {"declared": 5}}"#,
    );
    assert_eq!(progress(&Command::StudyRun, &dir).unwrap().done, 5);
    // a command that writes its result in one piece has no progress
    assert!(progress(&Command::Mesh, &dir).is_none());
}

#[test]
fn waste_bounds_runs_in_process() {
    let scratch = Scratch::new("bounds");
    let out = scratch.path("out");
    let document: Value = serde_json::from_str(BOUNDS).unwrap();
    let result = run(&job(Command::WasteBounds, &out, document, json!({}))).unwrap();
    assert_eq!(result.exit, 0);
    assert_eq!(result.primary, Some(out.join("waste_bounds.json")));
    assert_eq!(result.summary["schema"], "actinv-waste-bounds-result-1");
    assert_eq!(
        result.files,
        vec![
            PathBuf::from("input.json"),
            PathBuf::from("waste_bounds.json")
        ]
    );
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("waste_bounds.json")).unwrap())
            .unwrap();
    assert_eq!(written["schema"], "actinv-waste-bounds-result-1");
    // a second run into the same directory is refused
    let again = run(&job(
        Command::WasteBounds,
        &out,
        serde_json::from_str(BOUNDS).unwrap(),
        json!({}),
    ));
    assert!(again.unwrap_err().contains("not empty"));
}

#[test]
fn export_source_runs_in_process() {
    let scratch = Scratch::new("export-source");
    let input = scratch.write("r2s.ndjson", R2S_SOURCE);
    let out = scratch.path("out");
    let args = json!({"format": "mcnp", "input": input});
    let result = run(&job(Command::ExportSource, &out, Value::Null, args)).unwrap();
    assert_eq!(result.exit, 0);
    assert_eq!(result.summary["step"], 2);
    let text = std::fs::read_to_string(out.join("source_mcnp.txt")).unwrap();
    assert!(text.contains("SI4 L 0.1 0.2"), "{text}");
    // the command line's own wording, which prints the format as a JSON string
    assert!(
        result.message.contains("step 2 \"mcnp\" source"),
        "{}",
        result.message
    );

    let alara_input = scratch.write("alara.ndjson", ALARA_SOURCE);
    let alara = scratch.path("alara");
    let args = json!({"format": "alara", "input": alara_input, "shutdown_t_s": 0.0});
    let result = run(&job(Command::ExportSource, &alara, Value::Null, args)).unwrap();
    assert_eq!(result.primary, Some(alara.join("actinv-alara-index.json")));
    assert_eq!(result.summary["step"], 4);
    assert!(result
        .files
        .contains(&PathBuf::from("actinv-alara-index.json")));
    assert_eq!(result.files.len(), 2, "{:?}", result.files);

    let missing = json!({"format": "mcnp", "input": scratch.path("none.ndjson")});
    let refused = run(&job(
        Command::ExportSource,
        &scratch.path("out2"),
        Value::Null,
        missing,
    ));
    assert!(refused.unwrap_err().contains("cannot read"));
    let no_format = run(&job(
        Command::ExportSource,
        &scratch.path("out3"),
        Value::Null,
        json!({}),
    ));
    assert!(no_format.unwrap_err().contains("args.format"));
}

#[test]
fn export_mcnp_runs_in_process() {
    let scratch = Scratch::new("export-mcnp");
    let result_doc = json!({"steps": [
        {"step": 1},
        {"step": 2, "photon_source": {
            "group_structure": "test",
            "boundaries_eV": [1.0e4, 1.0e6],
            "lines": [],
            "groups": [{
                "low_eV": 1.0e4, "high_eV": 1.0e6, "centroid_eV": 2.0e5,
                "photons_s_g": 1.0, "photons_s": 1.0, "power_W_g": 0.0, "power_W": 0.0
            }],
            "by_nuclide": [],
            "grouped_photons_s_g": 1.0, "grouped_photons_s": 1.0,
            "total_photons_s_g": 1.0, "total_photons_s": 1.0,
            "source_power_W_g": 0.0, "source_power_W": 0.0,
            "ungrouped_power_W_g": 0.0,
            "unrepresented_gamma_power_W_g": 0.0,
            "represented_gamma_power_fraction": 1.0
        }}
    ]});
    let input = scratch.write("result.json", &result_doc.to_string());
    let run_step = |step: Value, tag: &str| {
        run(&job(
            Command::ExportMcnp,
            &scratch.path(tag),
            Value::Null,
            json!({"input": input, "step": step}),
        ))
    };
    let result = run_step(json!(2), "ok").unwrap();
    assert_eq!(
        result.primary,
        Some(scratch.path("ok/photon_source_mcnp.txt"))
    );
    assert!(
        !std::fs::read_to_string(scratch.path("ok/photon_source_mcnp.txt"))
            .unwrap()
            .is_empty()
    );
    // the step may be given as text, as on the command line
    assert!(run_step(json!("2"), "text").is_ok());
    // the refusals are the command line's
    assert!(run_step(json!(0), "zero")
        .unwrap_err()
        .contains("one-based"));
    assert!(run_step(json!(3), "absent")
        .unwrap_err()
        .contains("has no step 3"));
    assert!(run_step(json!(1), "bare")
        .unwrap_err()
        .contains("has no photon_source"));
}
