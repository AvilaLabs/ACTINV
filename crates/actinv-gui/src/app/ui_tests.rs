//! The desktop shell tests: every page renders, the dialogs are scripted, and a problem is opened and saved.

use super::chrome::step_ready;
use super::*;
#[test]
fn scientific_views_and_optional_editors_render_in_both_themes_without_mutating_inputs() {
    for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
        let ctx = egui::Context::default();
        let app = Desktop::from_context(&ctx);
        ctx.set_theme(theme);
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let mut doc = app.document.clone();
        let before = doc.clone();
        let result = model::tutorial_result();
        let mut selected = String::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            crate::options::show(ui, &mut doc);
            crate::visuals::spectrum(ui, &doc);
            crate::visuals::contributors(ui, &result.steps()[0], &mut selected);
        });
        output.textures_delta.clear();
        assert_eq!(
            doc, before,
            "Opening optional editors must not change scientific defaults"
        );
        assert!(selected.is_empty());
    }
}
#[test]
fn startup_with_a_restored_dark_preference_keeps_theme_styles_distinct() {
    let ctx = egui::Context::default();
    ctx.set_theme(egui::ThemePreference::Dark);
    let _app = Desktop::from_context(&ctx);
    assert!(ctx.style_of(egui::Theme::Dark).visuals.dark_mode);
    assert!(!ctx.style_of(egui::Theme::Light).visuals.dark_mode);
}
/// One frame of the whole window at the minimum size the application allows.
fn frame_at_minimum_size(ctx: &egui::Context, app: &mut Desktop) {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(900., 640.),
            )),
            // a clock that moves, so scrolling (the walkthrough reveals its target) finishes
            time: Some(ctx.input(|i| i.time) + 1.),
            ..Default::default()
        },
        |ui| app.render(ui),
    );
    assert!(!output.shapes.is_empty());
    output.textures_delta.clear();
}
#[test]
fn every_page_renders_in_both_themes_at_minimum_size_with_and_without_a_result() {
    assert_eq!(Page::ALL.len(), 24);
    for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
        for with_result in [false, true] {
            let ctx = egui::Context::default();
            let mut app = Desktop::from_context(&ctx);
            ctx.set_theme(theme);
            if with_result {
                app.result = Some(model::tutorial_result());
            }
            for page in Page::ALL {
                app.page = page;
                for _ in 0..2 {
                    frame_at_minimum_size(&ctx, &mut app);
                }
                assert_eq!(app.page, page, "rendering must not navigate away");
            }
        }
    }
}
#[test]
fn every_page_and_setup_walkthrough_renders_at_minimum_size() {
    for with_result in [false, true] {
        let ctx = egui::Context::default();
        let mut app = Desktop::from_context(&ctx);
        if with_result {
            app.result = Some(model::tutorial_result());
        }
        for page in Page::ALL {
            app.page = page;
            for _ in 0..2 {
                frame_at_minimum_size(&ctx, &mut app);
            }
        }
        for (results, steps) in [(false, crate::tour::SETUP), (true, crate::tour::RESULTS)] {
            for (index, step) in steps.iter().enumerate() {
                app.tour.active = Some((results, index));
                // one frame opens the page, one scrolls the target into view, one shows it
                for _ in 0..3 {
                    frame_at_minimum_size(&ctx, &mut app);
                }
                assert_eq!(app.page, step.page, "step {} opens its page", step.target);
                let rect = app.tour.anchors.get(step.target).unwrap_or_else(|| {
                    panic!(
                        "walkthrough target {} exists on {:?}",
                        step.target, step.page
                    )
                });
                assert!(
                    rect.intersects(ctx.content_rect()),
                    "target {} must be visible",
                    step.target
                );
            }
        }
        app.tour.active = None;
    }
}
#[test]
fn the_app_opens_on_start_and_the_sidebar_follows_the_flow() {
    let captions: Vec<_> = [
        Group::Start,
        Group::Setup,
        Group::Results,
        Group::Studies,
        Group::Tools,
    ]
    .into_iter()
    .map(|g| g.caption())
    .collect();
    assert_eq!(
        captions,
        [
            None,
            Some("SET UP"),
            Some("RESULTS"),
            Some("STUDIES"),
            Some("TOOLS")
        ]
    );
    let ctx = egui::Context::default();
    let mut app = Desktop::from_context(&ctx);
    frame_at_minimum_size(&ctx, &mut app);
    assert_eq!(app.page, Page::Start);
    // the bundled example is complete, so every setup step is ticked
    for page in Page::STEPS {
        assert!(step_ready(&app.document, page), "{page:?}");
    }
    assert!(!step_ready(&app.document, Page::Summary));
}
#[test]
fn a_result_opens_on_its_summary_at_shutdown() {
    let ctx = egui::Context::default();
    let mut app = Desktop::from_context(&ctx);
    let steps: Vec<Value> = [(300., 1.), (360., 0.), (3900., 0.)]
        .into_iter()
        .map(|(t, flux)| {
            serde_json::json!({"t_s": t, "flux": flux, "inventory": [],
                    "activity_Bq_per_g": {"Mn56": 1.0}, "heat_W_per_g": {"total": 0.0}})
        })
        .collect();
    let result =
        ResultDocument::parse(serde_json::json!({"steps": steps}), "r.json".into()).unwrap();
    app.install_result(Ok(result), false);
    assert_eq!(app.page, Page::Summary);
    assert_eq!(app.step, 0);
    frame_at_minimum_size(&ctx, &mut app);
}
#[test]
fn an_idle_import_dialog_stays_open_and_changes_nothing() {
    let ctx = egui::Context::default();
    let mut app = Desktop::from_context(&ctx);
    let before = app.document.clone();
    app.import = Some(ImportState::default());
    frame_at_minimum_size(&ctx, &mut app);
    assert!(app.import.is_some(), "an idle dialog stays open");
    assert_eq!(app.document, before);
    assert!(!app.dirty());
}
#[test]
fn an_imported_deck_replaces_the_problem_as_a_new_unsaved_one() {
    let ctx = egui::Context::default();
    let (mut app, _) = scripted_app(&ctx, None);
    let folder = std::env::temp_dir();
    app.path = Some(folder.join("old.json"));
    app.import = Some(ImportState::default());
    app.import_spec = Some(serde_json::from_str(model::EXAMPLE).unwrap());
    app.import_base = Some(folder.clone());
    app.undo.push(Value::Null);
    app.perform(Pending::ImportDeck);
    assert!(!app.error, "{}", app.status);
    assert_eq!(app.document, model::decode_problem(model::EXAMPLE).unwrap());
    assert_eq!(app.page, Page::CheckRun);
    assert!(app.path.is_none());
    assert_eq!(app.base, folder);
    assert!(app.import.is_none() && app.import_spec.is_none());
    assert!(app.undo.is_empty() && app.redo.is_empty());
    assert!(app.dirty(), "an imported deck is not saved yet");
}
#[test]
fn an_import_that_is_not_a_valid_problem_is_refused_and_changes_nothing() {
    let ctx = egui::Context::default();
    let (mut app, _) = scripted_app(&ctx, None);
    let before = app.document.clone();
    app.import_spec = Some(serde_json::json!({"not": "a problem"}));
    app.perform(Pending::ImportDeck);
    assert!(app.error);
    assert_eq!(app.document, before);
    assert_eq!(app.page, Page::Ledger);
}
#[test]
fn importing_asks_before_discarding_unsaved_edits() {
    let ctx = egui::Context::default();
    let (mut app, _) = scripted_app(&ctx, None);
    app.document["title"] = "edited".into();
    app.import_spec = Some(serde_json::from_str(model::EXAMPLE).unwrap());
    app.request(Pending::ImportDeck);
    assert!(matches!(app.pending, Some(Pending::ImportDeck)));
    assert_eq!(app.document["title"], "edited");
}
#[test]
fn saving_a_view_export_writes_the_chosen_file_and_a_cancel_writes_nothing() {
    let ctx = egui::Context::default();
    let path = std::env::temp_dir().join(format!("actinv-gui-export-{}.csv", std::process::id()));
    let (mut app, asked) = scripted_app(&ctx, Some(path.clone()));
    app.save_text("table.csv", "a,b\n1,2\n");
    assert_eq!(asked.get(), 1);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a,b\n1,2\n");
    std::fs::remove_file(&path).ok();
    let (mut app, asked) = scripted_app(&ctx, None);
    app.save_text("table.csv", "a,b\n");
    assert_eq!(asked.get(), 1);
    assert!(!app.error);
}
/// Answers every dialog with a fixed path and counts the requests.
struct Scripted {
    answer: Option<PathBuf>,
    asked: std::rc::Rc<std::cell::Cell<usize>>,
}
impl Scripted {
    fn answer(&self) -> Option<PathBuf> {
        self.asked.set(self.asked.get() + 1);
        self.answer.clone()
    }
}
impl Platform for Scripted {
    fn pick_file(&self, _: Dialog<'_>) -> Option<PathBuf> {
        self.answer()
    }
    fn pick_folder(&self, _: Dialog<'_>) -> Option<PathBuf> {
        self.answer()
    }
    fn save_file(&self, _: Dialog<'_>) -> Option<PathBuf> {
        self.answer()
    }
}
fn scripted_app(
    ctx: &egui::Context,
    answer: Option<PathBuf>,
) -> (Desktop, std::rc::Rc<std::cell::Cell<usize>>) {
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut app = Desktop::from_context(ctx);
    app.platform = Box::new(Scripted {
        answer,
        asked: asked.clone(),
    });
    app.page = Page::Ledger;
    (app, asked)
}
#[test]
fn a_cancelled_open_dialog_changes_nothing() {
    let ctx = egui::Context::default();
    let (mut app, asked) = scripted_app(&ctx, None);
    let before = app.document.clone();
    app.perform(Pending::Open);
    assert_eq!(asked.get(), 1, "Open must ask the platform exactly once");
    assert_eq!(app.page, Page::Ledger);
    assert_eq!(app.document, before);
    assert!(!app.error);
}
#[test]
fn an_unreadable_problem_file_is_reported_and_keeps_the_page() {
    let ctx = egui::Context::default();
    let missing = std::env::temp_dir()
        .join(format!("actinv-gui-missing-{}", std::process::id()))
        .join("problem.json");
    let (mut app, asked) = scripted_app(&ctx, Some(missing));
    let before = app.document.clone();
    app.perform(Pending::Open);
    assert_eq!(asked.get(), 1);
    assert!(app.error);
    assert_eq!(app.page, Page::Ledger);
    assert_eq!(app.document, before);
}
#[test]
fn opening_a_problem_through_the_platform_opens_check_and_run() {
    let ctx = egui::Context::default();
    let path = std::env::temp_dir().join(format!("actinv-gui-open-{}.json", std::process::id()));
    std::fs::write(&path, model::EXAMPLE).expect("write fixture");
    let (mut app, _) = scripted_app(&ctx, Some(path.clone()));
    app.perform(Pending::Open);
    std::fs::remove_file(&path).ok();
    assert!(!app.error, "{}", app.status);
    assert_eq!(app.page, Page::CheckRun);
    assert_eq!(app.path.as_deref(), Some(path.as_path()));
    assert!(!app.dirty());
}
