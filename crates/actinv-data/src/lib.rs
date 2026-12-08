//! ACTINV data readers. I/O only — every numerical quantity these produce is checked against the Python
//! implementation by the P5 G1 control.
#![forbid(unsafe_code)]
// Lints this library passes beyond the workspace set (docs/maintainers/CODE_STYLE.md, "Lint ratchet").
// They are set here rather than in Cargo.toml so they do not reach the protocol probes under src/bin,
// whose sources are sealed by hash.
#![warn(
    unused_qualifications,
    clippy::cast_lossless,
    clippy::derive_partial_eq_without_eq,
    clippy::elidable_lifetime_names,
    clippy::explicit_iter_loop,
    clippy::if_not_else,
    clippy::iter_on_single_items,
    clippy::manual_let_else,
    clippy::match_wildcard_for_single_variants,
    clippy::redundant_clone,
    clippy::redundant_closure_for_method_calls,
    clippy::semicolon_if_nothing_returned,
    clippy::single_match_else,
    clippy::stable_sort_primitive,
    clippy::str_to_string,
    clippy::uninlined_format_args,
    clippy::use_self
)]
pub mod activation;
pub mod builder;
pub mod catalog;
pub mod composition;
pub mod covariance;
pub mod damage_kinematic;
pub mod decay;
pub mod displacement;
pub mod doppler;
pub mod endf;
pub mod endf_distributions;
pub mod fission;
pub mod groups;
pub mod kerma;
pub mod library;
pub mod normalize;
pub mod pointwise;
pub mod pointwise_index;
pub mod prepared;
pub mod processing;
pub mod resonance;
pub(crate) mod shielding;
pub mod spallation;
pub mod tables;
