//! One episode, one set of rules (Phase 2 contract section 4b, review F1). At the first call
//! the deciding values are stored with the episode; each later call uses them. A change of
//! critics.toml, router.toml or the environment does not change an open episode. An episode
//! of an older store has no stored values: it uses the current settings (see rules_for).
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Engine, ToolError};
use crate::input::CritiqueRequest;
use crate::router::{RouterMode, Selection};
use crate::settings::{Choice, CriticSpec, ExportCheck, Settings};
use crate::state::LoopConfig;
use crate::taxonomy::EpisodeTaxonomy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCritic {
    pub family: String,
    pub cmd: Vec<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCheck {
    pub cmd: Vec<String>,
    pub timeout_ms: u64,
    pub escalate: bool,
}

/// The deciding values of an episode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub version: u32,
    pub worker_agent: String,
    pub pass_score: u8,
    pub independent: bool,
    pub critic: Option<StoredCritic>,
    pub max_loops: u32,
    pub min_delta: i32,
    pub low_delta_streak: u32,
    pub domain: Option<String>,
    pub techniques: Vec<(String, String)>,
    pub export_check: Option<StoredCheck>,
    pub router: String,
    /// Phase 3. None: no categories (another domain, categories off, or an episode of an
    /// older store, whose stored rules have no such field).
    #[serde(default)]
    pub categories: Option<EpisodeTaxonomy>,
}

/// Where the rules of a call came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesSource {
    /// A new episode: made now, stored with the episode.
    New,
    /// A follow-up: read from the episode.
    Stored,
    /// A follow-up of an episode with no stored values (older store): made from the current
    /// settings, the current critic choice and the current router; not stored.
    Legacy,
}

impl Rules {
    pub fn loop_config(&self) -> LoopConfig {
        LoopConfig {
            max_loops: self.max_loops,
            pass_score: self.pass_score,
            min_delta: self.min_delta,
            low_delta_limit: self.low_delta_streak,
        }
    }

    pub fn choice(&self) -> Option<Choice> {
        self.critic.as_ref().map(|c| Choice {
            critic: CriticSpec {
                family: c.family.clone(),
                cmd: c.cmd.clone(),
                timeout: Duration::from_millis(c.timeout_ms),
            },
            independent: self.independent,
        })
    }

    pub fn export_check(&self) -> Option<ExportCheck> {
        self.export_check.as_ref().map(|c| ExportCheck {
            cmd: c.cmd.clone(),
            timeout: Duration::from_millis(c.timeout_ms),
            escalate: c.escalate,
        })
    }

    pub fn selection(&self) -> Selection {
        Selection {
            domain: self.domain.clone(),
            techniques: self.techniques.clone(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Reads the stored rules of an episode. The stored list and promoted categories are checked
/// with the text rules of the taxonomy (contract section 3); a break gives the same error as
/// rules that do not parse.
fn read_stored(json: &str) -> Result<Rules, ToolError> {
    let unreadable = || ToolError("the stored rules of the episode cannot be read".into());
    let rules: Rules = serde_json::from_str(json).map_err(|_| unreadable())?;
    if let Some(c) = &rules.categories {
        c.check().map_err(|_| unreadable())?;
    }
    Ok(rules)
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl Engine {
    /// Makes the rules of a call from the current settings, the critic choice and the router.
    fn fresh_rules(&self, req: &CritiqueRequest, settings: &Settings) -> Result<Rules, ToolError> {
        let router = RouterMode::load(self.cfg.critics_dir.as_deref()).map_err(ToolError)?;
        let a = &req.artifact;
        let flags = (req.milestone, req.domain_detail.is_some());
        let selection = router
            .choose(
                req.domain.as_deref(),
                a.path.as_deref(),
                &a.content,
                flags.0,
                flags.1,
            )
            .map_err(ToolError)?;
        let choice = self.critic_choice(settings, &req.worker_agent);
        let independent = choice.as_ref().is_some_and(|c| c.independent);
        let check = settings.export_check.as_ref();
        Ok(Rules {
            version: 1,
            worker_agent: req.worker_agent.clone(),
            pass_score: settings.loop_config(independent).pass_score,
            independent,
            critic: choice.map(|c| StoredCritic {
                family: c.critic.family,
                cmd: c.critic.cmd,
                timeout_ms: millis(c.critic.timeout),
            }),
            max_loops: settings.max_loops,
            min_delta: settings.min_delta,
            low_delta_streak: settings.low_delta_streak,
            domain: selection.domain,
            techniques: selection.techniques,
            export_check: check.map(|c| StoredCheck {
                cmd: c.cmd.clone(),
                timeout_ms: millis(c.timeout),
                escalate: c.escalate,
            }),
            router: router.name().to_owned(),
            categories: None,
        })
    }

    /// The rules of a call (contract section 4b). A follow-up with another worker_agent is
    /// refused with worker_changed before anything is written.
    pub(super) async fn rules_for(
        &self,
        req: &CritiqueRequest,
        settings: &Settings,
    ) -> Result<(Rules, RulesSource), ToolError> {
        let Some((episode_id, _)) = &req.follow_up else {
            return Ok((self.fresh_rules(req, settings)?, RulesSource::New));
        };
        let id = episode_id.clone();
        let stored = self.with_store(move |s| Ok(s.episode_rules(&id)?)).await?;
        let Some((worker, rules)) = stored else {
            return Err(ToolError("unknown episode_id".into()));
        };
        if worker != req.worker_agent {
            return Err(ToolError(
                "worker_changed: a follow-up must give the worker_agent of the first call".into(),
            ));
        }
        match rules {
            Some(json) => read_stored(&json).map(|r| (r, RulesSource::Stored)),
            None => Ok((self.fresh_rules(req, settings)?, RulesSource::Legacy)),
        }
    }
}
