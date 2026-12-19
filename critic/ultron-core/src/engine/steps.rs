//! The two registered programs of Phase 2: the verify run (contract section 4) and the
//! export check (contract section 3). Both run through runner::run, in their own process
//! group; dropping the future (cancel, server stop) stops the group.
use std::path::PathBuf;

use super::Engine;
use super::plan::Plan;
use super::record::{Finished, RecordInfo, save_result};
use crate::critic::{FailReason, Finding, Reply, Severity};
use crate::export::write_check_file;
use crate::router::SYSTEM_TECHNIQUE;
use crate::runner::{self, Job, RunEnd};
use crate::settings::{ExportCheck, Settings};
use crate::timeutil::now_nanos;

/// Removes a temporary file when dropped, also on a cancel.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn system_finding(end: RunEnd) -> Finding {
    let (pattern, critique) = match end {
        RunEnd::Timeout => (
            "VerifyTimeout",
            "The registered verify command did not end within its time limit.".to_owned(),
        ),
        RunEnd::Exit(Some(code)) => (
            "VerifyFailed",
            format!("The registered verify command ended with exit code {code}."),
        ),
        RunEnd::Exit(None) => (
            "VerifyFailed",
            "The registered verify command was ended by a signal.".to_owned(),
        ),
        RunEnd::Spawn => (
            "VerifyFailed",
            "The registered verify command could not start.".to_owned(),
        ),
    };
    Finding {
        severity: Severity::Critical,
        technique: SYSTEM_TECHNIQUE.to_owned(),
        flaw_pattern: pattern.to_owned(),
        critique,
        proposal: "Correct the artifact or the project so that the registered verify command ends with exit code 0 within its time limit."
            .to_owned(),
        target: None,
    }
}

impl Engine {
    /// Runs the verify command when the project registers one and the critic result would
    /// pass. A failure adds one CRITICAL System finding, so the loop cannot pass.
    pub(super) async fn verify_step(
        &self,
        reply: Option<Result<Reply, FailReason>>,
        plan: &Plan,
        settings: &Settings,
        pass_score: u8,
    ) -> (Option<Result<Reply, FailReason>>, &'static str) {
        let Some(Ok(mut rep)) = reply else {
            return (reply, "not_run");
        };
        let project = settings.projects.get(&plan.req.project_id);
        let Some((root, verify)) = project.and_then(|p| p.verify.as_ref().map(|v| (&p.root, v)))
        else {
            return (Some(Ok(rep)), "not_registered");
        };
        if rep.count(Severity::Critical) > 0 || rep.score < pass_score {
            return (Some(Ok(rep)), "not_run");
        }
        let tmp = self.cfg.tmp_dir();
        let work = format!(
            "verify-{}-{}-{}",
            plan.episode_id,
            plan.machine.loop_no,
            now_nanos()
        );
        let job = Job {
            cmd: &verify.cmd,
            extra_arg: None,
            cwd: root,
            tmp_parent: &tmp,
            work_name: &work,
            limit: verify.timeout,
        };
        let end = runner::run(job).await;
        if end.success() {
            return (Some(Ok(rep)), "passed");
        }
        let state = if end == RunEnd::Timeout {
            "timeout"
        } else {
            "failed"
        };
        rep.findings.push(system_finding(end));
        (Some(Ok(rep)), state)
    }

    /// Writes an image of the export with the pending result (rolled back in the store),
    /// runs the export check on it, and removes it. Returns "passed" or "failed".
    pub(super) async fn export_check_step(
        &self,
        plan: &Plan,
        fin: &Finished,
        artifact_id: i64,
        info: &RecordInfo,
        check: &ExportCheck,
    ) -> &'static str {
        let (p, f, i, exports) = (
            plan.clone(),
            fin.clone(),
            info.clone(),
            self.cfg.exports_dir(),
        );
        let image = self
            .with_store(move |s| {
                let made = s.precheck(|s| {
                    save_result(s, &p, &f, artifact_id, &i).map_err(|e| e.0)?;
                    write_check_file(s, &exports, &p.req.project_id).map_err(|e| e.to_string())
                })?;
                Ok(made)
            })
            .await;
        let Ok(Ok(path)) = image else {
            return "failed";
        };
        let file = RemoveOnDrop(path);
        let tmp = self.cfg.tmp_dir();
        let work = format!("export-check-{}-{}", plan.episode_id, now_nanos());
        let cwd = self.cfg.tmp_dir();
        let job = Job {
            cmd: &check.cmd,
            extra_arg: Some(&file.0),
            cwd: &cwd,
            tmp_parent: &tmp,
            work_name: &work,
            limit: check.timeout,
        };
        let end = runner::run(job).await;
        drop(file);
        if end.success() { "passed" } else { "failed" }
    }
}
