//! Artifact input: an absolute path of a regular file, or diff text. The core only reads the
//! file; it never writes inside the critiqued project. Size is capped twice: by the file
//! length and by a capped read (crit.input-size-cap).
use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::input::InputError;

pub const MAX_ARTIFACT_BYTES: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactKind {
    Path,
    Diff,
}

impl ArtifactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Diff => "diff",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArtifactData {
    pub kind: ArtifactKind,
    pub path: Option<String>,
    pub content: String,
    pub sha256: String,
    pub bytes: usize,
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// True when one path part looks like a secret (see pathguard for the full rule).
pub fn secret_like(name: &str) -> bool {
    crate::pathguard::secret_part(name)
}

/// Reads artifact_path under the rules of pathguard: inside an allowed root, no secret-like
/// part, one open with no follow of links, one hard link, at most 200000 bytes.
pub fn from_path(raw: &str, roots: &[PathBuf]) -> Result<ArtifactData, InputError> {
    from_path_max(raw, roots, MAX_ARTIFACT_BYTES)
}

/// from_path with the artifact limit of the settings.
pub fn from_path_max(raw: &str, roots: &[PathBuf], max: usize) -> Result<ArtifactData, InputError> {
    let buf = crate::pathguard::read_artifact(raw, roots, max)?;
    let content =
        String::from_utf8(buf).map_err(|_| InputError::new("artifact is not UTF-8 text"))?;
    Ok(make(ArtifactKind::Path, Some(raw.to_owned()), content))
}

pub fn from_diff(diff: &str) -> Result<ArtifactData, InputError> {
    from_diff_max(diff, MAX_ARTIFACT_BYTES)
}

/// from_diff with the artifact limit of the settings.
pub fn from_diff_max(diff: &str, max: usize) -> Result<ArtifactData, InputError> {
    if diff.len() > max {
        return Err(InputError(format!("artifact is larger than {max} bytes")));
    }
    if diff.trim().is_empty() {
        return Err(InputError::new("diff is empty"));
    }
    Ok(make(ArtifactKind::Diff, None, diff.to_owned()))
}

fn make(kind: ArtifactKind, path: Option<String>, content: String) -> ArtifactData {
    let sha256 = sha256_hex(content.as_bytes());
    let bytes = content.len();
    ArtifactData {
        kind,
        path,
        content,
        sha256,
        bytes,
    }
}
