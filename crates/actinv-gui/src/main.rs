#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Lints the desktop and browser roots pass beyond the workspace set: actinv-core's ratchet
// (docs/maintainers/CODE_STYLE.md, "Lint ratchet").
#![warn(
    clippy::cast_lossless,
    clippy::derive_partial_eq_without_eq,
    clippy::elidable_lifetime_names,
    clippy::explicit_iter_loop,
    clippy::if_not_else,
    clippy::iter_on_single_items,
    clippy::manual_let_else,
    clippy::redundant_clone,
    clippy::semicolon_if_nothing_returned,
    clippy::stable_sort_primitive,
    clippy::str_to_string,
    clippy::uninlined_format_args,
    clippy::use_self
)]

mod app;
mod capture;
mod jobs;
mod model;
mod nav;
mod options;
mod platform;
mod smoke;
mod sweep;
mod tour;
mod transport;
mod views;
mod visuals;
mod worker;
#[cfg(not(test))]
mod worker_wait;

fn main() -> eframe::Result {
    if std::env::var_os("ACTINV_GUI_CALCULATION_WORKER").is_some() {
        if let Err(error) = calculation_worker() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    smoke::from_env().expect("opt-in packaged desktop model smoke test");
    if std::env::var_os("ACTINV_GUI_SMOKE_SPEC").is_some()
        && std::env::var_os("ACTINV_GUI_SMOKE_MODEL_ONLY").is_some()
    {
        return Ok(());
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/actinv-icon.png"))
        .expect("embedded Avila Labs icon");
    eframe::run_native(
        "ACTINV · Avila Labs",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_icon(icon)
                .with_inner_size([1320.0, 860.0])
                .with_min_inner_size([900.0, 640.0]),
            // Screenshot runs leave the window you use alone: eframe saves the window's size even
            // when the app saves nothing else.
            persist_window: std::env::var_os("ACTINV_GUI_CAPTURE_DIR").is_none(),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::Desktop::new(cc)))),
    )
}

fn calculation_worker() -> Result<(), String> {
    use std::io::{Read, Write};
    // Worker mode is deliberately a narrow stdin/stdout protocol.  In
    // particular, it must not enter capture/smoke modes inherited from the
    // launching desktop process.
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let schema = serde_json::from_str::<serde_json::Value>(&input)
        .ok()
        .and_then(|v| v["schema"].as_str().map(str::to_owned));
    let result = if schema.as_deref() == Some(worker::IMPURITIES_SCHEMA) {
        worker::screen_in_solver_thread(input)?
    } else if schema.as_deref() == Some(jobs::JOB_SCHEMA) {
        jobs::run_on_solver_stack(jobs::Job::from_json(&input)?)?.to_value()
    } else {
        let spec = actinv_core::spec::Spec::from_json(&input)?;
        worker::run_in_solver_thread(spec)?
    };
    serde_json::to_writer(std::io::stdout(), &result).map_err(|e| e.to_string())?;
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    Ok(())
}
