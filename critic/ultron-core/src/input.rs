//! Tool inputs and their checks (crit.tool-input-validation, crit.no-command-argument).
//! No tool takes a command: unknown fields are refused. Every check runs before any write.
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::artifact::{self, ArtifactData};

pub const MAX_INTENT_BYTES: usize = 20_000;
pub const MAX_REASON_BYTES: usize = 4_000;
pub const MAX_RESOLUTIONS: usize = 200;
pub const DOMAINS: [&str; 5] = ["architecture", "code", "uiux", "prompt-agent", "business"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError(pub String);

impl InputError {
    pub fn new(msg: &str) -> Self {
        Self(msg.to_owned())
    }
}

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InputError {}

/// Input of ultron_critique.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CritiqueInput {
    /// Project id: 2 to 63 characters of a-z, 0-9 and '-', starting with a letter or digit.
    pub project_id: String,
    /// Absolute path of one regular UTF-8 file of at most 200000 bytes. Give this or diff.
    pub artifact_path: Option<String>,
    /// Diff or text of at most 200000 bytes. Give this or artifact_path.
    pub diff: Option<String>,
    /// What the PRD asks this artifact to do (at most 20000 bytes).
    pub prd_intent: String,
    /// Name of the calling agent, for example claude-code, codex or antigravity.
    pub worker_agent: String,
    /// Optional domain: architecture, code, uiux, prompt-agent or business.
    pub domain: Option<String>,
    /// Episode id from an earlier call. Give it with resolutions to evaluate the next loop.
    pub episode_id: Option<String>,
    /// One decision for each CRITICAL and MAJOR finding of the previous loop.
    pub resolutions: Option<Vec<ResolutionInput>>,
    /// True at a milestone: adds the milestone technique of the router (ReversePrdAudit).
    pub milestone: Option<bool>,
    /// Detail of the domain (at most 200 characters): adds the domain_detail technique
    /// (DomainExpert) and goes into the PRD INTENT part of the request.
    pub domain_detail: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolutionInput {
    /// The id of a finding of the previous loop.
    pub finding_id: i64,
    /// accepted or rejected.
    pub decision: String,
    /// Why the finding was accepted or rejected.
    pub reason: String,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusInput {
    /// Optional project id to restrict the counts.
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromoteInput {
    /// Optional project id: list only the categories with a finding in this project.
    pub project_id: Option<String>,
    /// Default true: list only. false: promote the candidates that meet the threshold.
    #[serde(default = "default_true")]
    pub dry_run: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Accepted,
    Rejected,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub finding_id: i64,
    pub decision: Decision,
    pub reason: String,
}

/// The checked form of a critique call.
#[derive(Debug, Clone)]
pub struct CritiqueRequest {
    pub project_id: String,
    pub artifact: ArtifactData,
    pub prd_intent: String,
    pub worker_agent: String,
    pub domain: Option<String>,
    pub follow_up: Option<(String, Vec<Resolution>)>,
    pub milestone: bool,
    pub domain_detail: Option<String>,
}

/// ^[a-z0-9][a-z0-9-]{1,62}$
pub fn valid_project_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// ^ep-[0-9a-f]{16}$
pub fn valid_episode_id(id: &str) -> bool {
    id.len() == 19
        && id.starts_with("ep-")
        && id[3..]
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The project id of the global export (Phase 3 contract section 7).
pub const GLOBAL_PROJECT: &str = "ultron-global";

/// ultron_critique and ultron_promote refuse the reserved project id.
pub fn check_not_reserved(id: &str) -> Result<(), InputError> {
    if id == GLOBAL_PROJECT {
        Err(InputError::new(
            "project_id ultron-global is reserved for the global export",
        ))
    } else {
        Ok(())
    }
}

pub fn check_project(id: &str) -> Result<(), InputError> {
    if valid_project_id(id) {
        Ok(())
    } else {
        Err(InputError::new(
            "project_id must match ^[a-z0-9][a-z0-9-]{1,62}$",
        ))
    }
}

fn check_text(field: &str, text: &str, max: usize) -> Result<(), InputError> {
    if text.trim().is_empty() {
        return Err(InputError(format!("{field} is empty")));
    }
    if text.len() > max {
        return Err(InputError(format!("{field} is longer than {max} bytes")));
    }
    Ok(())
}

/// Checks a critique call. home is ULTRON_HOME: its roots.txt is read only for artifact_path.
/// max_artifact is max_artifact_bytes of the settings.
pub fn validate_critique(
    input: CritiqueInput,
    home: &Path,
    max_artifact: usize,
) -> Result<CritiqueRequest, InputError> {
    check_project(&input.project_id)?;
    check_not_reserved(&input.project_id)?;
    check_text("prd_intent", &input.prd_intent, MAX_INTENT_BYTES)?;
    check_text("worker_agent", &input.worker_agent, 64)?;
    if let Some(d) = &input.domain
        && !DOMAINS.contains(&d.as_str())
    {
        return Err(InputError::new(
            "domain must be architecture, code, uiux, prompt-agent or business",
        ));
    }
    let domain_detail = check_detail(input.domain_detail)?;
    let follow_up = check_follow_up(input.episode_id, input.resolutions)?;
    let artifact = match (input.artifact_path.as_deref(), input.diff.as_deref()) {
        (Some(p), None) => {
            artifact::from_path_max(p, &crate::pathguard::load_roots(home)?, max_artifact)?
        }
        (None, Some(d)) => artifact::from_diff_max(d, max_artifact)?,
        _ => {
            return Err(InputError::new(
                "give exactly one of artifact_path and diff",
            ));
        }
    };
    Ok(CritiqueRequest {
        project_id: input.project_id,
        artifact,
        prd_intent: input.prd_intent,
        worker_agent: input.worker_agent,
        domain: input.domain,
        follow_up,
        milestone: input.milestone.unwrap_or(false),
        domain_detail,
    })
}

/// domain_detail: empty text counts as not given; at most 200 characters.
fn check_detail(detail: Option<String>) -> Result<Option<String>, InputError> {
    match detail {
        Some(d) if d.chars().count() > 200 => Err(InputError::new(
            "domain_detail is longer than 200 characters",
        )),
        Some(d) if !d.trim().is_empty() => Ok(Some(d.trim().to_owned())),
        _ => Ok(None),
    }
}

fn check_follow_up(
    episode_id: Option<String>,
    resolutions: Option<Vec<ResolutionInput>>,
) -> Result<Option<(String, Vec<Resolution>)>, InputError> {
    match (episode_id, resolutions) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(InputError::new("resolutions need episode_id")),
        (Some(_), None) => Err(InputError::new(
            "episode_id needs resolutions (an empty list if no finding needs one)",
        )),
        (Some(id), Some(list)) => {
            if !valid_episode_id(&id) {
                return Err(InputError::new("episode_id must match ^ep-[0-9a-f]{16}$"));
            }
            if list.len() > MAX_RESOLUTIONS {
                return Err(InputError::new("too many resolutions"));
            }
            let checked = list
                .into_iter()
                .map(check_resolution)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some((id, checked)))
        }
    }
}

fn check_resolution(r: ResolutionInput) -> Result<Resolution, InputError> {
    let decision = match r.decision.as_str() {
        "accepted" => Decision::Accepted,
        "rejected" => Decision::Rejected,
        _ => return Err(InputError::new("decision must be accepted or rejected")),
    };
    check_text("reason", &r.reason, MAX_REASON_BYTES)?;
    Ok(Resolution {
        finding_id: r.finding_id,
        decision,
        reason: r.reason,
    })
}
