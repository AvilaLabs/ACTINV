//! P52 — `actinv-r2s-source-1` banded decay-photon-source interchange.
//!
//! Pure transformation over an `actinv-mesh-result-1` ndjson stream: for one
//! step, each cell's per-nuclide photon strengths are combined with the
//! nuclide's propagated activity band (fractional standard uncertainty is
//! invariant under the constant photon-yield multiplier) into a banded
//! per-cell source, ledgered under declared combination rules. Nothing here
//! touches solver semantics; the emission is arithmetic on recorded results
//! only, so an independent checker can re-derive every number from the same
//! bytes.

use serde_json::Value;
use sha2::{Digest, Sha256};

mod cov;
mod joint;
mod source;

pub use self::cov::emit_r2s_cov;
pub use self::joint::emit_r2s_joint;
pub use self::source::emit_r2s_source;

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn f(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn num(v: &Value, key: &str) -> Value {
    f(v, key).map(Value::from).unwrap_or(Value::Null)
}

fn u64v(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn cell_id(rec: &Value) -> String {
    rec.get("id")
        .and_then(Value::as_str)
        .unwrap_or("<unknown>")
        .to_owned()
}

fn parse_mesh_spec(spec_bytes: &[u8]) -> Result<crate::mesh::MeshSpec, String> {
    serde_json::from_slice(spec_bytes)
        .map_err(|e| format!("mesh spec is not a valid actinv-mesh-1 spec: {e}"))
}
