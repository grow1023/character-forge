//! Export of one project to ULTRON_HOME/exports/<project_id>/ontology.json.
//! The file carries the top-level marker "generator": "ultron-core" (onto_check.py accepts an
//! added top-level field). An existing file without the marker is never overwritten.
//! Writes go to a temporary file in the same folder, then one rename.
pub mod build;
pub mod data;
pub mod global;
pub mod jsonld;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::config::ensure_child_dir;
use crate::input::valid_project_id;
use crate::store::{Store, StoreError};
use crate::timeutil::now_nanos;

pub use build::GENERATOR;
pub use jsonld::export_episode;

const MAX_EXISTING_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug)]
pub enum ExportError {
    BadProject,
    Refused,
    Io(std::io::ErrorKind),
    Store(StoreError),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadProject => write!(f, "project_id is not valid for an export"),
            Self::Refused => write!(
                f,
                "export refused: the existing ontology.json was not made by {GENERATOR}"
            ),
            Self::Io(kind) => write!(f, "export write failed: {kind}"),
            Self::Store(e) => write!(f, "export read failed: {e}"),
        }
    }
}

impl std::error::Error for ExportError {}

pub fn export_path(exports_dir: &Path, project_id: &str) -> PathBuf {
    exports_dir.join(project_id).join("ontology.json")
}

pub fn export_project(
    store: &Store,
    exports_dir: &Path,
    project_id: &str,
) -> Result<PathBuf, ExportError> {
    if !valid_project_id(project_id) {
        return Err(ExportError::BadProject);
    }
    let data = data::load(store, project_id).map_err(ExportError::Store)?;
    let value = build::ontology(&data);
    ensure_child_dir(exports_dir).map_err(|e| ExportError::Io(e.kind()))?;
    let dir = exports_dir.join(project_id);
    ensure_child_dir(&dir).map_err(|e| ExportError::Io(e.kind()))?;
    let path = dir.join("ontology.json");
    write_guarded(&path, &value)?;
    Ok(path)
}

/// Writes the export of project to a new temporary file in its export folder, for the
/// export check (contract section 3). The caller removes it.
pub fn write_check_file(
    store: &Store,
    exports_dir: &Path,
    project_id: &str,
) -> Result<PathBuf, ExportError> {
    if !valid_project_id(project_id) {
        return Err(ExportError::BadProject);
    }
    let data = data::load(store, project_id).map_err(ExportError::Store)?;
    let value = build::ontology(&data);
    ensure_child_dir(exports_dir).map_err(|e| ExportError::Io(e.kind()))?;
    let dir = exports_dir.join(project_id);
    ensure_child_dir(&dir).map_err(|e| ExportError::Io(e.kind()))?;
    let path = dir.join(format!(
        ".ontology.check-{}-{}.json",
        std::process::id(),
        now_nanos()
    ));
    let mut text = serde_json::to_string_pretty(&value)
        .map_err(|_| ExportError::Io(std::io::ErrorKind::InvalidData))?;
    text.push('\n');
    File::create_new(&path)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()))
        .map_err(|e| ExportError::Io(e.kind()))?;
    Ok(path)
}

/// True when the file at path exists and was made by this generator.
fn has_marker(path: &Path) -> Result<bool, ExportError> {
    let file = File::open(path).map_err(|e| ExportError::Io(e.kind()))?;
    let mut text = String::new();
    if file
        .take(MAX_EXISTING_BYTES)
        .read_to_string(&mut text)
        .is_err()
    {
        return Ok(false);
    }
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Ok(false),
    };
    Ok(value.get("generator").and_then(|g| g.as_str()) == Some(GENERATOR))
}

pub fn write_guarded(path: &Path, value: &serde_json::Value) -> Result<(), ExportError> {
    if path.symlink_metadata().is_ok() && !has_marker(path)? {
        return Err(ExportError::Refused);
    }
    let dir = path
        .parent()
        .ok_or(ExportError::Io(std::io::ErrorKind::NotFound))?;
    let tmp = dir.join(format!(
        ".ontology.json.tmp-{}-{}",
        std::process::id(),
        now_nanos()
    ));
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|_| ExportError::Io(std::io::ErrorKind::InvalidData))?;
    text.push('\n');
    let written = File::create_new(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&tmp, path));
    if let Err(e) = written {
        // Only our own temporary file is removed; the target is untouched.
        let _ = fs::remove_file(&tmp);
        return Err(ExportError::Io(e.kind()));
    }
    Ok(())
}
