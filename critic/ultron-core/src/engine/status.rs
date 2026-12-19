//! ultron_status (PRD section 8, Phase 2 contract section 7).
use serde_json::{Value, json};

use super::{Engine, ToolError, report};
use crate::export::export_path;
use crate::graph;
use crate::input::{self, StatusInput};
use crate::router::RouterMode;
use crate::settings::Settings;

/// Store counts that ultron_status reports.
pub struct StoreCounts {
    pub states: Vec<crate::store::StateCount>,
    pub heads: Vec<String>,
    pub graph: (graph::Counts, usize, bool),
    pub projects: i64,
    pub export_check_failed: i64,
    pub outcome_codes: Vec<(String, i64)>,
    pub store_failed: bool,
}

impl Engine {
    pub async fn status(&self, input: StatusInput) -> Result<Value, ToolError> {
        if let Some(p) = &input.project_id {
            input::check_project(p)?;
        }
        let project = input.project_id.clone();
        let counts = self
            .with_store(move |s| {
                let p = project.as_deref();
                let g = graph::load(s, p)?;
                Ok(StoreCounts {
                    states: s.state_counts(p)?,
                    heads: s.critique_heads(p)?,
                    graph: (g.counts(), g.graph.node_count(), g.truncated),
                    projects: s.count_projects(p)?,
                    export_check_failed: s.count_export_check_failed(p)?,
                    outcome_codes: s.outcome_code_counts(p)?,
                    store_failed: s.is_failed(),
                })
            })
            .await?;
        let promotion = self.promotion_status().await;
        let running = self
            .running
            .lock()
            .map_err(|_| ToolError("running set poisoned".into()))?;
        let live = counts
            .heads
            .iter()
            .filter(|id| running.contains(*id))
            .count();
        drop(running);
        let export = match &input.project_id {
            Some(p) => export_path(&self.cfg.exports_dir(), p),
            None => self.cfg.exports_dir(),
        };
        let paths = (self.cfg.store_path(), export);
        let mut out = report::status(
            &counts,
            (live, counts.heads.len() - live),
            &paths,
            input.project_id.as_deref(),
        );
        if let Some(obj) = out.as_object_mut() {
            obj.extend(self.phase2_status());
            obj.insert("promotion".into(), promotion);
        }
        Ok(out)
    }

    /// router, critics (families only), registered projects, low_delta_rule and config.
    fn phase2_status(&self) -> serde_json::Map<String, Value> {
        let settings = Settings::load(&self.cfg.home);
        let router = RouterMode::load(self.cfg.critics_dir.as_deref());
        let shown = settings.clone().unwrap_or_else(|_| Settings::defaults());
        let families: Vec<String> = match &self.cfg.critic_cmd {
            Some(_) => vec![self.cfg.critic_family.clone()],
            None => shown.critics.iter().map(|c| c.family.clone()).collect(),
        };
        let mut m = serde_json::Map::new();
        m.insert(
            "router".into(),
            json!(router.as_ref().map_or("invalid", RouterMode::name)),
        );
        m.insert("router_error".into(), json!(router.err()));
        m.insert("critics".into(), json!(families));
        m.insert("registered_projects".into(), json!(shown.projects.len()));
        let verify_ids: Vec<&String> = shown
            .projects
            .iter()
            .filter(|(_, p)| p.verify.is_some())
            .map(|(id, _)| id)
            .collect();
        m.insert("verify_projects".into(), json!(verify_ids));
        m.insert("low_delta_rule".into(), json!(shown.low_delta_rule()));
        m.insert(
            "config".into(),
            json!(settings.err().unwrap_or_else(|| "ok".to_owned())),
        );
        m
    }
}
