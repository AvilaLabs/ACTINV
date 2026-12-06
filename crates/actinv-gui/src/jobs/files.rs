//! File helpers of the handlers: bounded reads, writes, the summary headline and the file listing.

use actinv_cli::command::Failure;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The most files `JobResult::files` lists.
pub(super) const MAX_LISTED_FILES: usize = 1000;
/// A summary larger than this is cut down to its scalar fields.
const MAX_SUMMARY_BYTES: usize = 16 * 1024;

pub(super) fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
}

pub(super) fn failure_message((_, message): Failure) -> String {
    message
}

pub(super) fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

pub(super) fn write_file(path: &Path, contents: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub(super) fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_file(path, format!("{text}\n"))
}

/// The scalar fields of an object, and the length of each array as `n_<key>`: a headline that
/// stays small however large the result is.
pub(super) fn headline(doc: &Value) -> Value {
    let mut out = Map::new();
    for (key, value) in doc.as_object().into_iter().flatten() {
        match value {
            Value::String(text) if text.len() <= 200 => {
                out.insert(key.clone(), value.clone());
            }
            Value::Bool(_) | Value::Number(_) => {
                out.insert(key.clone(), value.clone());
            }
            Value::Array(items) => {
                out.insert(format!("n_{key}"), json!(items.len()));
            }
            _ => {}
        }
        if out.len() >= 32 {
            break;
        }
    }
    Value::Object(out)
}

/// A summary as given when it is small, else its headline.
pub(super) fn bounded(summary: Value) -> Value {
    if summary.to_string().len() > MAX_SUMMARY_BYTES {
        headline(&summary)
    } else {
        summary
    }
}

/// Every file under `dir`, relative to it, sorted; symbolic links are not followed.
pub(super) fn list_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if files.len() >= MAX_LISTED_FILES {
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_file() {
                if let Ok(relative) = path.strip_prefix(root) {
                    files.push(relative.to_path_buf());
                }
            } else if kind.is_dir() && depth < 4 {
                walk(root, &path, depth + 1, files);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, 0, &mut files);
    files.sort();
    files
}
