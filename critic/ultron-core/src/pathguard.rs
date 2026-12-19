//! Path rules for artifact_path (reviews M1, N1, N4, R1, R2): allowed roots, no part that
//! starts with a dot below the root, secret-like path parts,
//! and one open with no follow of the last link. After the open, the real path of the open
//! handle is checked again against the roots and the secret rule, so that a folder swapped
//! between the check and the open is caught. Only that handle is read. The core only reads;
//! it never writes roots.txt and never writes inside a critiqued project.
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

use crate::input::InputError;

const MAX_ROOTS_BYTES: u64 = 64 * 1024;

#[cfg(target_os = "macos")]
pub(crate) const O_NOFOLLOW: i32 = 0x0100;
#[cfg(target_os = "macos")]
pub(crate) const O_NONBLOCK: i32 = 0x0004;
#[cfg(target_os = "linux")]
pub(crate) const O_NOFOLLOW: i32 = 0o400_000;
#[cfg(target_os = "linux")]
pub(crate) const O_NONBLOCK: i32 = 0o4_000;

const SECRET_DIRS: [&str; 8] = [
    ".ssh", ".aws", ".gnupg", ".kube", "secrets", ".git", ".docker", "gh",
];
const SECRET_NAMES: [&str; 8] = [
    "auth.json",
    ".npmrc",
    ".netrc",
    ".pgpass",
    "kubeconfig",
    ".claude.json",
    "wallet.dat",
    "hosts.yml",
];
const SECRET_PREFIXES: [&str; 7] = [
    ".env",
    "env.",
    "id_",
    "cookies",
    "passw",
    "service-account",
    "serviceaccount",
];
const SECRET_SUFFIXES: [&str; 6] = [".pem", ".key", ".p12", ".pfx", ".jks", ".sqlite"];
const SECRET_WORDS: [&str; 8] = [
    "token",
    "secret",
    "credential",
    "creds",
    "apikey",
    "api_key",
    "api-key",
    ".tfstate",
];

/// True when one path part is a secret-like folder or file name. Case is ignored.
pub fn secret_part(part: &str) -> bool {
    let n = part.to_lowercase();
    SECRET_DIRS.contains(&n.as_str())
        || SECRET_NAMES.contains(&n.as_str())
        || SECRET_PREFIXES.iter().any(|p| n.starts_with(p))
        || SECRET_SUFFIXES.iter().any(|s| n.ends_with(s))
        || SECRET_WORDS.iter().any(|w| n.contains(w))
        || (n.starts_with('.') && n.ends_with("_history"))
        || n.find("private")
            .is_some_and(|i| n[i + "private".len()..].contains("key"))
}

/// The rule applies to every part of the path, folders included.
pub fn secret_path(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(part) => secret_part(&part.to_string_lossy()),
        _ => false,
    })
}

/// A root that would allow too much (review R1): the file system root, the home folder of
/// the user or a folder above it, or a path of fewer than 3 parts (for example /Volumes,
/// /Volumes/D: or /private). root and home are canonical.
pub fn root_refused(root: &Path, home: Option<&Path>) -> bool {
    let parts = root
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    root == Path::new("/") || parts < 3 || home.is_some_and(|h| h.starts_with(root))
}

fn refused_root(root: &Path) -> bool {
    let home = std::env::var_os("HOME").and_then(|h| Path::new(&h).canonicalize().ok());
    root_refused(root, home.as_deref())
}

/// Reads ULTRON_HOME/roots.txt: one absolute folder per line, '#' starts a comment line.
/// Each valid line is returned in canonical form; a line that root_refused refuses is dropped.
/// No valid line gives no_allowed_roots.
pub fn load_roots(home: &Path) -> Result<Vec<PathBuf>, InputError> {
    let none = || {
        InputError::new(
            "no_allowed_roots: ULTRON_HOME/roots.txt is missing or has no valid folder line",
        )
    };
    let file = File::open(home.join("roots.txt")).map_err(|_| none())?;
    let mut text = String::new();
    file.take(MAX_ROOTS_BYTES)
        .read_to_string(&mut text)
        .map_err(|_| none())?;
    let roots: Vec<PathBuf> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| p.is_dir() && !refused_root(p))
        .collect();
    if roots.is_empty() {
        Err(none())
    } else {
        Ok(roots)
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn handle_path(file: &File) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::AsRawFd;
    const F_GETPATH: i32 = 50;
    const MAXPATHLEN: usize = 1024;
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    let mut buf = [0u8; MAXPATHLEN];
    // SAFETY: F_GETPATH writes at most MAXPATHLEN bytes, a NUL-terminated path, into buf,
    // which is MAXPATHLEN bytes long; the descriptor belongs to file and stays open.
    let rc = unsafe { fcntl(file.as_raw_fd(), F_GETPATH, buf.as_mut_ptr()) };
    if rc == -1 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0)?;
    Some(PathBuf::from(OsStr::from_bytes(&buf[..end])))
}

#[cfg(target_os = "linux")]
pub(crate) fn handle_path(file: &File) -> Option<PathBuf> {
    use std::os::unix::io::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn handle_path(_file: &File) -> Option<PathBuf> {
    None
}

/// True when a part of path below root starts with a dot (review R2, owner decision). The
/// parts of the root itself are not looked at.
pub fn dot_below_root(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rest| {
        rest.components()
            .any(|c| matches!(c, Component::Normal(p) if p.to_string_lossy().starts_with('.')))
    })
}

/// The roots rule, the dot rule and the secret rule for one resolved path.
fn check_resolved(path: &Path, roots: &[PathBuf], what: &str) -> Result<(), InputError> {
    let Some(root) = roots.iter().find(|r| path.starts_with(r)) else {
        return Err(InputError(format!(
            "outside_allowed_roots: the {what} is not inside a folder of roots.txt"
        )));
    };
    if dot_below_root(path, root) {
        return Err(InputError(format!(
            "dot_path: a part of the {what} below its root starts with a dot"
        )));
    }
    if secret_path(path) {
        return Err(InputError(format!(
            "secret_like_path: a part of the {what} looks like a secret"
        )));
    }
    Ok(())
}

/// Opens the canonical path once with O_NOFOLLOW, checks the real path of the open handle
/// against the rules, then checks the handle: a regular file, one link, at most max bytes.
/// Reads from that handle only. A platform with no handle path refuses the file.
pub fn read_checked(
    canonical: &Path,
    roots: &[PathBuf],
    max: usize,
) -> Result<Vec<u8>, InputError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(canonical)
        .map_err(|_| InputError::new("artifact_path cannot be opened without following a link"))?;
    let real = handle_path(&file).ok_or_else(|| {
        InputError::new("no_handle_path: the real path of the open file is not available")
    })?;
    check_resolved(&real, roots, "opened file")?;
    let meta = file
        .metadata()
        .map_err(|_| InputError::new("artifact_path cannot be read"))?;
    if !meta.is_file() {
        return Err(InputError::new("artifact_path is not a regular file"));
    }
    if meta.nlink() != 1 {
        return Err(InputError::new(
            "multiple_links: artifact_path has more than one hard link",
        ));
    }
    if meta.len() > max as u64 {
        return Err(InputError(format!("artifact is larger than {max} bytes")));
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.take(max as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| InputError::new("artifact_path cannot be read"))?;
    if buf.len() > max {
        return Err(InputError(format!("artifact is larger than {max} bytes")));
    }
    Ok(buf)
}

/// Every check of artifact_path, in order; returns the bytes of the file.
pub fn read_artifact(raw: &str, roots: &[PathBuf], max: usize) -> Result<Vec<u8>, InputError> {
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(InputError::new("artifact_path must be an absolute path"));
    }
    if roots.is_empty() {
        return Err(InputError::new(
            "no_allowed_roots: ULTRON_HOME/roots.txt has no valid folder line",
        ));
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| InputError::new("artifact_path does not exist or cannot be resolved"))?;
    // Roots, then the dot rule (canonical path only, below the root), then the secret rule.
    check_resolved(&canonical, roots, "resolved path")?;
    // The secret rule on the given path is unchanged; the dot rule is not applied to it.
    if secret_path(path) {
        return Err(InputError::new(
            "secret_like_path: a part of artifact_path looks like a secret",
        ));
    }
    read_checked(&canonical, roots, max)
}
