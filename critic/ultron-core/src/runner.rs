//! Runs a registered program (the verify command, the export check) with no shell, in its
//! own process group, with standard input, output and error on the null device and a
//! reduced environment (Phase 2 contract section 4). The guard stops the whole group and
//! removes the temporary folder on the time limit, after the exit, on a cancel (the future
//! is dropped) and when the server stops. No command comes from a tool input.
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::config::ensure_child_dir;
use crate::procgroup::RunGuard;

const PASS_ENV: [&str; 6] = ["PATH", "HOME", "LANG", "LC_ALL", "USER", "LOGNAME"];

/// How a registered program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// Exit code; None when a signal ended it.
    Exit(Option<i32>),
    Timeout,
    /// It could not start, or its temporary folder could not be made.
    Spawn,
}

impl RunEnd {
    pub fn success(self) -> bool {
        self == Self::Exit(Some(0))
    }
}

pub struct Job<'a> {
    pub cmd: &'a [String],
    pub extra_arg: Option<&'a Path>,
    pub cwd: &'a Path,
    pub tmp_parent: &'a Path,
    pub work_name: &'a str,
    pub limit: Duration,
}

fn command(job: &Job<'_>, program: &str, args: &[String], tmp: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(extra) = job.extra_arg {
        cmd.arg(extra);
    }
    cmd.current_dir(job.cwd).env_clear();
    for key in PASS_ENV {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("TMPDIR", tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    cmd
}

pub async fn run(job: Job<'_>) -> RunEnd {
    let Some((program, args)) = job.cmd.split_first() else {
        return RunEnd::Spawn;
    };
    if ensure_child_dir(job.tmp_parent).is_err() {
        return RunEnd::Spawn;
    }
    let tmp = job.tmp_parent.join(job.work_name);
    if std::fs::create_dir(&tmp).is_err() {
        return RunEnd::Spawn;
    }
    let mut guard = RunGuard::new(tmp.clone());
    let Ok(mut child) = command(&job, program, args, &tmp).spawn() else {
        return RunEnd::Spawn;
    };
    guard.pgid = child.id();
    let end = match tokio::time::timeout(job.limit, child.wait()).await {
        Ok(Ok(status)) => RunEnd::Exit(status.code()),
        Ok(Err(_)) => RunEnd::Spawn,
        Err(_) => {
            guard.stop_group();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            RunEnd::Timeout
        }
    };
    drop(guard); // stops what is left of the group and removes the temporary folder
    end
}
