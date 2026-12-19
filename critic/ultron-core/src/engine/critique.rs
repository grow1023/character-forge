//! ultron_critique: read the settings and the router, validate, plan and store the snapshot
//! (review M3), run the critic and the verify run, walk the state machine, run the export
//! check on an image of the pending result, then append the result and export when Recorded.
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use super::guards::RunningMark;
use super::plan::{Plan, PlanInput, prepare};
use super::record::{Files, Finished, RecordInfo, finish, render, save_result, save_snapshot};
use super::rules::{Rules, RulesSource};
use super::{Engine, ToolError};
use crate::artifact::sha256_hex;
use crate::critic::{self, CriticRun, FailReason, Reply};
use crate::export::{export_episode, export_project};
use crate::input::{self, CritiqueInput};
use crate::promotion::PromotionSettings;
use crate::settings::{Choice, CriticSpec, ExportCheck, Settings, choose_critic};
use crate::state::{LoopConfig, LoopState, TransitionError};
use crate::timeutil::now_nanos;

/// What the call records beside the state, from the rules of the episode.
fn record_info(
    rules: &Rules,
    source: RulesSource,
    verify: &'static str,
    known_dropped: usize,
) -> RecordInfo {
    RecordInfo {
        critic_family: rules.critic.as_ref().map(|c| c.family.clone()),
        independent: rules.independent,
        verify,
        export_check: None,
        known_dropped,
        router: if rules.router == "file" {
            "file"
        } else {
            "builtin"
        },
        rules_source: source,
    }
}

static EPISODE_COUNTER: AtomicU64 = AtomicU64::new(0);

impl From<TransitionError> for ToolError {
    fn from(e: TransitionError) -> Self {
        Self(format!("internal state error: {e}"))
    }
}

fn new_episode_id(project: &str) -> String {
    let n = EPISODE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let seed = format!("{project}|{}|{}|{n}", now_nanos(), std::process::id());
    format!("ep-{}", &sha256_hex(seed.as_bytes())[..16])
}

impl Engine {
    /// The critic of one call: the ULTRON_CRITIC_CMD critic if it is set, else the list of
    /// critics.toml (contract section 3).
    pub(super) fn critic_choice(&self, settings: &Settings, worker_agent: &str) -> Option<Choice> {
        match &self.cfg.critic_cmd {
            Some(cmd) => {
                let spec = CriticSpec {
                    family: self.cfg.critic_family.clone(),
                    cmd: cmd.clone(),
                    timeout: self.cfg.critic_timeout,
                };
                choose_critic(&[spec], worker_agent)
            }
            None => choose_critic(&settings.critics, worker_agent),
        }
    }

    pub async fn critique(&self, input: CritiqueInput) -> Result<Value, ToolError> {
        let settings = Settings::load(&self.cfg.home).map_err(ToolError)?;
        let promo = PromotionSettings::load(&self.cfg.home).map_err(ToolError)?;
        let req = input::validate_critique(input, &self.cfg.home, settings.limits.artifact)?;
        let (mut rules, source) = self.rules_for(&req, &settings).await?;
        if source == RulesSource::New {
            rules.categories = self.new_categories(&promo, rules.domain.as_deref()).await?;
        }
        let cfg = rules.loop_config();
        let episode_id = req
            .follow_up
            .as_ref()
            .map_or_else(|| new_episode_id(&req.project_id), |(id, _)| id.clone());
        let _mark = RunningMark::take(&self.running, &episode_id)?;
        let pin = PlanInput {
            cfg,
            selection: rules.selection(),
            episode_id,
            max_request: settings.limits.request,
            rules_json: (source == RulesSource::New).then(|| rules.to_json()),
            taxonomy: rules.categories.clone(),
        };
        let (plan, snap) = self
            .with_store(move |s| {
                let plan = prepare(s, req, pin)?;
                let snap = save_snapshot(s, &plan)?;
                Ok((plan, snap))
            })
            .await?;
        let choice = rules.choice();
        let reply = match plan.machine.state {
            LoopState::Critique => Some(
                self.run_critic(&plan, choice.as_ref(), settings.limits.reply)
                    .await,
            ),
            _ => None,
        };
        let (reply, verify) = self
            .verify_step(reply, &plan, &settings, cfg.pass_score)
            .await;
        let info = record_info(&rules, source, verify, plan.known_dropped);
        let check = rules.export_check();
        let (fin, info) = self
            .export_check_and_finish(&cfg, &plan, reply, snap.artifact_id, info, check.as_ref())
            .await?;
        self.record(plan, fin, snap.artifact_id, info).await
    }

    /// Walks the machine; when Recorded, runs the export check and, with on_fail =
    /// "escalate", turns a failed check of a passing loop into Escalated.
    async fn export_check_and_finish(
        &self,
        cfg: &LoopConfig,
        plan: &Plan,
        reply: Option<Result<Reply, FailReason>>,
        artifact_id: i64,
        mut info: RecordInfo,
        check: Option<&ExportCheck>,
    ) -> Result<(Finished, RecordInfo), ToolError> {
        let fin = finish(cfg, plan, reply.clone(), None)?;
        if fin.machine.state != LoopState::Recorded {
            return Ok((fin, info));
        }
        let Some(check) = check else {
            info.export_check = Some("not_configured");
            return Ok((fin, info));
        };
        let result = self
            .export_check_step(plan, &fin, artifact_id, &info, check)
            .await;
        info.export_check = Some(result);
        if result == "failed" && check.escalate && fin.outcome == LoopState::Passed {
            return Ok((finish(cfg, plan, reply, Some("export_check_failed"))?, info));
        }
        Ok((fin, info))
    }

    async fn record(
        &self,
        plan: Plan,
        fin: Finished,
        artifact_id: i64,
        info: RecordInfo,
    ) -> Result<Value, ToolError> {
        let exports = self.cfg.exports_dir();
        let (plan, fin, saved, files, info) = self
            .with_store(move |s| {
                let saved = save_result(s, &plan, &fin, artifact_id, &info)?;
                let files = (fin.machine.state == LoopState::Recorded).then(|| {
                    let p = &plan.req.project_id;
                    let project = export_project(s, &exports, p).map_err(|e| e.to_string());
                    let jsonld =
                        export_episode(s, &exports, p, &plan.episode_id).map_err(|e| e.to_string());
                    Files { project, jsonld }
                });
                Ok((plan, fin, saved, files, info))
            })
            .await?;
        eprintln!(
            "ultron-core: episode {} loop {} -> {}",
            plan.episode_id,
            fin.machine.loop_no,
            fin.outcome.as_str()
        );
        Ok(render(&plan, &fin, &saved, files, &info))
    }

    async fn run_critic(
        &self,
        plan: &Plan,
        choice: Option<&Choice>,
        max_reply: usize,
    ) -> Result<Reply, FailReason> {
        let work_name = format!(
            "critic-{}-{}-{}",
            plan.episode_id,
            plan.machine.loop_no,
            now_nanos()
        );
        let tmp = self.cfg.tmp_dir();
        critic::run(CriticRun {
            cmd: choice.map(|c| c.critic.cmd.as_slice()),
            tmp_dir: &tmp,
            work_name: &work_name,
            request: &plan.request_text,
            limit: choice.map_or(self.cfg.critic_timeout, |c| c.critic.timeout),
            techniques: &plan.techniques,
            max_reply,
        })
        .await
        .and_then(|reply| critic::check_categories(reply, plan.taxonomy.as_ref()))
    }
}
