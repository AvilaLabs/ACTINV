//! Reading and hashing the files a run names: the process-wide SHA-256 cache, the
//! verified readers, and the in-memory inputs that stand in for the file system (browser hosts).
use super::*;

pub(super) type ShaCacheKey = (String, u64, u128);

/// Process-wide SHA-256 cache keyed by (path, length, modification time).
pub(super) fn sha_cache() -> &'static Mutex<HashMap<ShaCacheKey, String>> {
    static CACHE: OnceLock<Mutex<HashMap<ShaCacheKey, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn modified_nanos(metadata: &std::fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// A run's inputs held in memory, keyed by the path the spec names.
pub(super) type MemoryInputs = std::sync::Arc<HashMap<String, Vec<u8>>>;

thread_local! {
    /// The inputs of a [`run_with_inputs`] call on this thread, keyed by the path the spec names.
    /// While they are installed a run reads nothing from the file system.
    static MEMORY_INPUTS: std::cell::RefCell<Option<MemoryInputs>> =
        const { std::cell::RefCell::new(None) };
}

/// Installs a run's in-memory inputs for the life of the guard, restoring what was there before.
pub(super) struct MemoryInputsGuard(Option<MemoryInputs>);

impl MemoryInputsGuard {
    pub(super) fn install(inputs: HashMap<String, Vec<u8>>) -> Self {
        let previous =
            MEMORY_INPUTS.with(|slot| slot.borrow_mut().replace(std::sync::Arc::new(inputs)));
        Self(previous)
    }
}

impl Drop for MemoryInputsGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        MEMORY_INPUTS.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// `Some` while a run's inputs are held in memory: the bytes `path` names, or an error when the
/// caller did not supply them (a file is never read in their place).
pub(super) fn memory_input(path: &str) -> Option<Result<MemoryInputs, String>> {
    MEMORY_INPUTS.with(|slot| {
        slot.borrow().as_ref().map(|inputs| {
            if inputs.contains_key(path) {
                Ok(inputs.clone())
            } else {
                Err(format!("{path} was not supplied with the run's inputs"))
            }
        })
    })
}

pub(super) fn memory_inputs_installed() -> bool {
    MEMORY_INPUTS.with(|slot| slot.borrow().is_some())
}

/// Read an input once and hash exactly those bytes, so the certified SHA-256 always
/// names the bytes that are parsed: hashing and then re-opening the file for parsing
/// left a window in which it could be replaced. The digest also primes the cache.
pub(super) fn read_verified(
    path: &str,
    declared: Option<&str>,
) -> Result<(Vec<u8>, String), String> {
    if let Some(inputs) = memory_input(path) {
        let bytes = inputs?[path].clone();
        let computed = format!("{:x}", Sha256::digest(&bytes));
        if let Some(expected) = declared {
            if !computed.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "SHA-256 mismatch for {path}: declared {expected}, computed {computed}"
                ));
            }
        }
        return Ok((bytes, computed));
    }
    let before = std::fs::metadata(path).map_err(|e| format!("cannot stat {path}: {e}"))?;
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let after = std::fs::metadata(path).map_err(|e| format!("cannot restat {path}: {e}"))?;
    if after.len() != before.len()
        || modified_nanos(&after) != modified_nanos(&before)
        || bytes.len() as u64 != after.len()
    {
        return Err(format!("input changed while reading: {path}"));
    }
    let computed = format!("{:x}", Sha256::digest(&bytes));
    if let Some(expected) = declared {
        if !computed.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "SHA-256 mismatch for {path}: declared {expected}, computed {computed}"
            ));
        }
    }
    sha_cache()
        .lock()
        .map_err(|_| "SHA-256 cache lock poisoned")?
        .insert(
            (path.to_string(), after.len(), modified_nanos(&after)),
            computed.clone(),
        );
    Ok((bytes, computed))
}

/// `read_verified` for UTF-8 text inputs (ENDF, JSON).
pub(super) fn read_verified_text(
    path: &str,
    declared: Option<&str>,
) -> Result<(String, String), String> {
    let (bytes, sha) = read_verified(path, declared)?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
    Ok((text, sha))
}

pub(super) fn file_sha256(path: &str) -> Result<String, String> {
    if let Some(inputs) = memory_input(path) {
        return Ok(format!("{:x}", Sha256::digest(&inputs?[path])));
    }
    let metadata = std::fs::metadata(path).map_err(|e| format!("cannot stat {path}: {e}"))?;
    let key = (path.to_string(), metadata.len(), modified_nanos(&metadata));
    let cache = sha_cache();
    if let Some(value) = cache
        .lock()
        .map_err(|_| "SHA-256 cache lock poisoned")?
        .get(&key)
        .cloned()
    {
        return Ok(value);
    }
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot hash {path}: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| format!("cannot hash {path}: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let value = format!("{:x}", hasher.finalize());
    let after = std::fs::metadata(path).map_err(|e| format!("cannot restat {path}: {e}"))?;
    if after.len() != key.1 || modified_nanos(&after) != key.2 {
        return Err(format!("input changed while hashing: {path}"));
    }
    cache
        .lock()
        .map_err(|_| "SHA-256 cache lock poisoned")?
        .insert(key, value.clone());
    Ok(value)
}

pub(super) fn verify_hash(path: &str, declared: Option<&str>) -> Result<String, String> {
    let computed = file_sha256(path)?;
    if let Some(expected) = declared {
        if !computed.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "SHA-256 mismatch for {path}: declared {expected}, computed {computed}"
            ));
        }
    }
    Ok(computed)
}
