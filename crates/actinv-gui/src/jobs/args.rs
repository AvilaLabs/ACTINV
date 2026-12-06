//! Typed readers for the `args` object of a job.

use serde_json::Value;

pub(super) fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

pub(super) fn arg_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub(super) fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    arg_str(args, key).ok_or_else(|| format!("args.{key} is required (a string)"))
}

pub(super) fn required_f64(args: &Value, key: &str) -> Result<f64, String> {
    arg_opt_f64(args, key)?.ok_or_else(|| format!("args.{key} is required (a number)"))
}

pub(super) fn required_i64(args: &Value, key: &str) -> Result<i64, String> {
    args.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("args.{key} is required (an integer)"))
}

pub(super) fn required_u64(args: &Value, key: &str) -> Result<u64, String> {
    arg_opt_u64(args, key)?.ok_or_else(|| format!("args.{key} is required (a positive integer)"))
}

pub(super) fn arg_opt_f64(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("args.{key} must be a number")),
    }
}

pub(super) fn arg_opt_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("args.{key} must be a positive integer")),
    }
}

/// The one-based `args.step`, a number or a numeric string.
pub(super) fn step_arg(args: &Value) -> Result<usize, String> {
    let step = match args.get("step") {
        Some(Value::Number(n)) => n.as_u64().ok_or("args.step must be a positive integer")?,
        Some(Value::String(text)) => text
            .parse::<u64>()
            .map_err(|_| format!("STEP must be a positive integer, got '{text}'"))?,
        _ => return Err("args.step is required (a one-based step)".into()),
    };
    if step == 0 {
        return Err("STEP is one-based and must be positive".into());
    }
    Ok(step as usize)
}
