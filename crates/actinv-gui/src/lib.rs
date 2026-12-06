//! Browser workbench. The native executable retains its own entry point.
//! Both surfaces use the same problem schema, result parser, plot helpers and page bodies.
#![cfg(target_arch = "wasm32")]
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

mod model;
mod nav;
mod views;
mod visuals;
mod web;
mod web_app;
