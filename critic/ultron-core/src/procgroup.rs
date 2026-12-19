//! The critic runs in its own process group (review M2, critic contract). The guard stops
//! the whole group and removes the work folder when the run ends, also when the future is
//! dropped because stdin closed or the server stopped (review M3).
use std::path::PathBuf;

use tokio::io::{AsyncRead, AsyncReadExt};

const SIGKILL: i32 = 9;

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// Sends SIGKILL to every process of the group. A group that no longer exists gives ESRCH,
/// which is ignored. pgid 0 or 1 is never signalled.
pub fn kill_group(pgid: u32) {
    let Ok(id) = i32::try_from(pgid) else { return };
    if id > 1 {
        // SAFETY: kill(2) with a negative pid signals the process group -pid; it takes no
        // pointer and has no effect on memory of this process.
        unsafe {
            kill(-id, SIGKILL);
        }
    }
}

/// Stops the group and removes the work folder on drop.
pub struct RunGuard {
    pub pgid: Option<u32>,
    pub work: PathBuf,
}

impl RunGuard {
    pub fn new(work: PathBuf) -> Self {
        Self { pgid: None, work }
    }

    pub fn stop_group(&self) {
        if let Some(pgid) = self.pgid {
            kill_group(pgid);
        }
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.stop_group();
        // The folder is ours (a new folder below ULTRON_HOME/tmp); std::fs::remove_dir_all
        // does not follow symbolic links inside it.
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

/// Reads into buf until end of file or until buf holds more than limit bytes. Returns true
/// when the limit was passed. Each completed read is kept in buf, so a caller that stops
/// waiting keeps what arrived.
pub async fn read_into<R: AsyncRead + Unpin>(
    src: &mut R,
    buf: &mut Vec<u8>,
    limit: usize,
) -> std::io::Result<bool> {
    let mut chunk = [0u8; 8192];
    loop {
        let n = src.read(&mut chunk).await?;
        if n == 0 {
            return Ok(false);
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > limit {
            return Ok(true);
        }
    }
}
