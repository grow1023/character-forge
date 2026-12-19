//! Reading of operator and data files (Phase 2 contract section 3, lessons of the Phase 1
//! review): router.toml and the technique files in ULTRON_CRITICS_DIR, critics.toml and
//! projects.toml in ULTRON_HOME. Each file is a regular file, not a symbolic link, with one
//! link, at most max bytes, opened one time, and the real path of the open handle is inside
//! its allowed folder. Only that handle is read.
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::pathguard::{O_NOFOLLOW, O_NONBLOCK, handle_path};

/// Size limit of an operator or data file.
pub const MAX_TRUSTED_BYTES: u64 = 65_536;

/// Whether a file name in a folder is there, judged by the metadata of the link itself: a
/// dangling symbolic link counts as present, so that it is refused and not read as absent.
pub fn present(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Reads dir/name under the rules above. The error text names the file, never a full path.
pub fn read(dir: &Path, name: &str, max: u64) -> Result<String, String> {
    let allowed = dir
        .canonicalize()
        .map_err(|_| format!("{name}: its folder cannot be resolved"))?;
    read_in(dir, name, max, &allowed)
}

/// Reads sub/name below root: sub must not be a symbolic link, and the real path of the
/// open handle must be inside the canonical root/sub (technique files of ULTRON_CRITICS_DIR).
pub fn read_below(root: &Path, sub: &str, name: &str, max: u64) -> Result<String, String> {
    let dir = root.join(sub);
    if dir
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(format!("{sub}/: is a symbolic link"));
    }
    let allowed = root
        .canonicalize()
        .map_err(|_| format!("{name}: its folder cannot be resolved"))?
        .join(sub);
    read_in(&dir, name, max, &allowed)
}

fn read_in(dir: &Path, name: &str, max: u64, allowed: &Path) -> Result<String, String> {
    let path = dir.join(name);
    let meta = path
        .symlink_metadata()
        .map_err(|_| format!("{name}: missing"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{name}: is a symbolic link"));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(&path)
        .map_err(|_| format!("{name}: cannot be opened without following a link"))?;
    let real = handle_path(&file)
        .ok_or_else(|| format!("{name}: the real path of the open file is not available"))?;
    if !real.starts_with(allowed) {
        return Err(format!("{name}: the open file is outside its folder"));
    }
    let meta = file
        .metadata()
        .map_err(|_| format!("{name}: cannot be read"))?;
    if !meta.is_file() {
        return Err(format!("{name}: is not a regular file"));
    }
    if meta.nlink() != 1 {
        return Err(format!("{name}: has more than one hard link"));
    }
    if meta.len() > max {
        return Err(format!("{name}: is larger than {max} bytes"));
    }
    let mut text = String::new();
    file.take(max + 1)
        .read_to_string(&mut text)
        .map_err(|_| format!("{name}: is not UTF-8 text"))?;
    if text.len() as u64 > max {
        return Err(format!("{name}: is larger than {max} bytes"));
    }
    Ok(text)
}
