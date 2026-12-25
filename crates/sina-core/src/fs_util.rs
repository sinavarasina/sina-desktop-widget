//! Atomic filesystem write helper for configuration and state persistence.

use std::fs;
use std::io;
use std::path::Path;

/// Atomically writes `bytes` to `path` by creating parent directories, writing a sibling
/// `.tmp` file, and renaming it into place.
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => path.with_extension(format!("{ext}.tmp")),
        None => path.with_extension("tmp"),
    };
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}
