//! Planning of one critique call under the store lock: the machine start, the techniques,
//! the request (with the size rule of contract section 6). Nothing is written here.
use super::ToolError;
use super::guards::check_resolutions;
use crate::graph;
use crate::input::{CritiqueRequest, Resolution};
use crate::request::{self, CategoryParts};
use crate::router::Selection;
use crate::state::{Event, LoopConfig, LoopState, Machine, verdict, walk};
use crate::store::Store;
use crate::taxonomy::EpisodeTaxonomy;

const KNOWN_PATTERN_LIMIT: usize = 20;

/// Everything the call needs after validation.
#[derive(Debug, Clone)]
pub struct Plan {
    pub req: CritiqueRequest,
    pub episode_id: String,
    pub new_episode: bool,
    /// seq of the snapshot row; the result row takes seq + 1.
    pub seq: i64,
    pub machine: Machine,
    pub path: Vec<LoopState>,
    pub techniques: Vec<String>,
    pub request_text: String,
    pub known_dropped: usize,
    /// The reason when the follow-up ends at the loop limit before any critic runs.
    pub pre_reason: Option<&'static str>,
    /// The rules of a new episode as JSON, stored with the episode (contract section 4b).
    pub rules_json: Option<String>,
    /// Phase 3: the stored taxonomy of the episode (None: no categories).
    pub taxonomy: Option<EpisodeTaxonomy>,
}

impl Plan {
    /// The ids of the part RECURRING CATEGORIES of the request (empty when it is absent).
    pub fn recurring_ids(&self) -> Vec<String> {
        self.taxonomy
            .as_ref()
            .map(EpisodeTaxonomy::recurring_ids)
            .unwrap_or_default()
    }
}

pub struct PlanInput {
    pub cfg: LoopConfig,
    pub selection: Selection,
    pub episode_id: String,
    pub max_request: usize,
    pub rules_json: Option<String>,
    pub taxonomy: Option<EpisodeTaxonomy>,
}

/// The PRD intent of the request, with the milestone flag and the domain detail of the
/// worker (both worker text, never critic text).
fn intent(req: &CritiqueRequest) -> String {
    let mut text = req.prd_intent.trim().to_owned();
    if req.milestone {
        text.push_str("\n\nMilestone: yes. Check the artifact against the whole PRD.");
    }
    if let Some(d) = &req.domain_detail {
        text.push_str(&format!("\n\nDomain detail: {d}"));
    }
    text
}

pub fn prepare(s: &mut Store, mut req: CritiqueRequest, p: PlanInput) -> Result<Plan, ToolError> {
    let mut path = Vec::new();
    let (new_episode, seq, machine, pre_reason) = match &req.follow_up {
        None => {
            path.push(LoopState::Idle);
            let events = [Event::Begin, Event::Snapshotted];
            (
                true,
                1,
                walk(&p.cfg, Machine::idle(), &events, &mut path)?,
                None,
            )
        }
        Some((_, res)) => follow_up(s, &p.cfg, &req.project_id, &p.episode_id, res, &mut path)?,
    };
    if req.domain.is_none() {
        req.domain = p.selection.domain.clone();
    }
    let techniques: Vec<String> = p
        .selection
        .techniques
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    let known = graph::load(s, Some(&req.project_id))?.known_patterns(KNOWN_PATTERN_LIMIT);
    let cats = p
        .taxonomy
        .as_ref()
        .map(|taxonomy| CategoryParts { taxonomy });
    let (request_text, known_dropped) = request::fit_with(
        &p.selection.techniques,
        &intent(&req),
        &known,
        &req.artifact,
        cats,
        p.max_request,
    )
    .map_err(ToolError)?;
    Ok(Plan {
        req,
        episode_id: p.episode_id,
        new_episode,
        seq,
        machine,
        path,
        techniques,
        request_text,
        known_dropped,
        pre_reason,
        rules_json: p.rules_json,
        taxonomy: p.taxonomy,
    })
}

fn follow_up(
    s: &Store,
    cfg: &LoopConfig,
    project: &str,
    episode_id: &str,
    resolutions: &[Resolution],
    path: &mut Vec<LoopState>,
) -> Result<(bool, i64, Machine, Option<&'static str>), ToolError> {
    let head = s
        .episode_head(episode_id)?
        .ok_or_else(|| ToolError("unknown episode_id".into()))?;
    if head.project_id != project {
        return Err(ToolError("episode_id belongs to another project".into()));
    }
    if head.state == LoopState::Critique.as_str() {
        return Err(ToolError(
            "interrupted: the last critique of this episode has no result (the call was cut off \
             or the server stopped); start a new episode"
                .into(),
        ));
    }
    if head.state != LoopState::AwaitRefine.as_str() {
        return Err(ToolError(format!(
            "episode is not awaiting refinement (its state is {})",
            head.state
        )));
    }
    check_resolutions(&s.loop_findings(head.loop_id)?, resolutions)?;
    let start = Machine {
        state: LoopState::AwaitRefine,
        loop_no: head.loop_no,
        score: head.score,
        delta: head.delta,
        critical: head.critical,
        low_streak: head.low_streak,
    };
    path.push(start.state);
    // A follow-up never passes on a stored score (contract section 4b): before the critic
    // runs it can only go to the next Critique or end at the loop limit.
    let before = cfg.before_critic();
    let reason = verdict(&before, &start).reason();
    let m = walk(&before, start, &[Event::Evaluate, Event::Decide], path)?;
    Ok((false, head.seq + 1, m, reason))
}
