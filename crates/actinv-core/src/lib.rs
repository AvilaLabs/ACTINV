//! ACTINV core.
#![forbid(unsafe_code)]
// Lints this library passes beyond the workspace set (docs/maintainers/CODE_STYLE.md, "Lint ratchet").
// They are set here rather than in Cargo.toml so they do not reach the protocol probes under src/bin,
// whose sources are sealed by hash. The data crate's set, less single_match_else and
// match_wildcard_for_single_variants: here they flag commented match arms and guarded fallthroughs
// that read better as written. unused_qualifications and redundant_closure_for_method_calls wait
// on a clippy fix that rewrites paths into private modules.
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
pub mod chain;
pub mod clearance;
pub mod clock;
#[allow(
    clippy::explicit_iter_loop,
    clippy::use_self,
    clippy::if_not_else,
    clippy::uninlined_format_args,
    reason = "byte-identical to the solver source the fusion-isotope-001 receipt hashes (results/fusion-isotope-001); edit only with a re-seated receipt"
)]
pub mod cram;
pub(crate) mod cram_adjoint;
pub mod cram_coeffs;
pub mod damage;
pub mod depletion;
pub mod digest;
pub mod doppler;
pub mod finite;
pub mod fispact_import;
pub mod fission_count;
pub(crate) mod fission_mix;
pub mod flux;
pub mod gas;
pub mod maintenance;
pub mod mesh;
pub mod overrides;
pub mod pack;
pub mod pathways;
pub mod photon;
pub mod pointwise_build;
pub mod power;
pub mod presets;
pub mod prune;
pub mod quantity;
pub mod r2s;
pub mod radiological;
pub mod report;
pub mod report_page;
pub mod reverse;
pub mod run;
pub mod sample_stats;
pub(crate) mod shielding;
pub mod source_adapter;
#[allow(
    clippy::explicit_iter_loop,
    clippy::use_self,
    clippy::if_not_else,
    clippy::uninlined_format_args,
    reason = "byte-identical to the solver source the fusion-isotope-001 receipt hashes (results/fusion-isotope-001); edit only with a re-seated receipt"
)]
pub mod sparse;
#[cfg(test)]
mod sparse_tests;
mod sparse_transpose;
pub mod spec;
pub mod study;
pub mod summary;
pub mod uncertainty;
pub mod unfold;
pub mod waste;
pub mod waste_bounds;
pub mod waste_btp;
pub mod waste_composition;
pub mod waste_intrusion;

#[cfg(test)]
mod waste_verification_tests;

#[cfg(test)]
mod sparse_property_tests;
