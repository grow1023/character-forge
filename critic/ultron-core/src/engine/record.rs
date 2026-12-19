//! The end of one loop: the state walk after the critic (and the verify run), the rows that
//! are stored, the outcome of contract section 5, and the tool result.
use serde_json::{Value, json};

use super::ToolError;
use super::plan::Plan;
use super::report;
use crate::critic::{FailReason, Finding, Reply, Severity};
use crate::state::{Event, LoopConfig, LoopState, Machine, Verdict, verdict, walk};
use crate::store::{
    CategoryRecord, LoopExtra, LoopRow, NewEpisode, ResultRecord, SavedCall, SavedSnapshot,
    Snapshot, Store,
};

/// The two files of a Recorded loop: the project export and the JSON-LD of the episode.
pub struct Files {
    pub project: Result<std::path::PathBuf, String>,
    pub jsonld: Result<std::path::PathBuf, String>,
}

#[derive(Debug, Clone)]
pub struct Finished {
    pub machine: Machine,
    pub outcome: LoopState,
    pub reason: Option<&'static str>,
    pub reply: Option<Reply>,
    pub path: Vec<LoopState>,
}

/// What Phase 2 records beside the state (contract sections 3 to 6).
#[derive(Debug, Clone)]
pub struct RecordInfo {
    pub critic_family: Option<String>,
    pub independent: bool,
    pub verify: &'static str,
    pub export_check: Option<&'static str>,
    pub known_dropped: usize,
    pub router: &'static str,
    /// Where the deciding values came from (contract section 4b).
    pub rules_source: super::rules::RulesSource,
}

impl RecordInfo {
    pub fn verified(&self) -> bool {
        self.verify == "passed"
    }
}

/// Walks the machine from the critic result. escalate: a reason outside the loop data that
/// turns a pass into Escalated (the export check with on_fail = "escalate").
pub fn finish(
    cfg: &LoopConfig,
    plan: &Plan,
    reply: Option<Result<Reply, FailReason>>,
    escalate: Option<&'static str>,
) -> Result<Finished, ToolError> {
    let mut path = plan.path.clone();
    let (mut m, reason, got) = match reply {
        None => (plan.machine, plan.pre_reason, None),
        Some(Err(fail)) => {
            let m = walk(cfg, plan.machine, &[Event::CriticFailed], &mut path)?;
            (m, Some(fail.as_str()), None)
        }
        Some(Ok(rep)) => {
            let (m, r) = replied(cfg, plan.machine, &rep, escalate, &mut path)?;
            (m, r, Some(rep))
        }
    };
    let outcome = m.state;
    if matches!(
        outcome,
        LoopState::Passed | LoopState::Escalated | LoopState::CriticFailed
    ) {
        m = walk(cfg, m, &[Event::Record], &mut path)?;
    }
    Ok(Finished {
        machine: m,
        outcome,
        reason,
        reply: got,
        path,
    })
}

/// The walk after a critic reply: Evaluate and Decide when the verdict is terminal; a
/// passing loop with an escalate reason goes Evaluate -> Escalated.
fn replied(
    cfg: &LoopConfig,
    m: Machine,
    rep: &Reply,
    escalate: Option<&'static str>,
    path: &mut Vec<LoopState>,
) -> Result<(Machine, Option<&'static str>), ToolError> {
    let critical = rep.count(Severity::Critical);
    let m = walk(
        cfg,
        m,
        &[Event::CriticReplied {
            score: rep.score,
            critical,
        }],
        path,
    )?;
    let v = verdict(cfg, &m);
    if v == Verdict::Pass && escalate.is_some() {
        return Ok((
            walk(cfg, m, &[Event::Evaluate, Event::Escalate], path)?,
            escalate,
        ));
    }
    if v != Verdict::Continue {
        return Ok((
            walk(cfg, m, &[Event::Evaluate, Event::Decide], path)?,
            v.reason(),
        ));
    }
    Ok((m, None))
}

/// The outcome value of contract section 5.
pub fn outcome_code(fin: &Finished, info: &RecordInfo) -> &'static str {
    match fin.outcome {
        LoopState::Passed => match (info.verified(), info.independent) {
            (true, true) => "passed_verified",
            (false, true) => "passed_unverified",
            (true, false) => "passed_not_independent",
            (false, false) => "passed_unverified_not_independent",
        },
        LoopState::Escalated => "escalated",
        LoopState::CriticFailed => "critic_failed",
        _ => "in_progress",
    }
}

pub fn save_snapshot(s: &mut Store, plan: &Plan) -> Result<SavedSnapshot, ToolError> {
    let path: Vec<&str> = plan.path.iter().map(|st| st.as_str()).collect();
    let req = &plan.req;
    let snap = Snapshot {
        project_id: &req.project_id,
        episode_id: &plan.episode_id,
        new_episode: plan.new_episode.then(|| NewEpisode {
            prd_intent: &req.prd_intent,
            worker_agent: &req.worker_agent,
            domain: req.domain.as_deref(),
            rules: plan.rules_json.as_deref(),
        }),
        artifact: &req.artifact,
        resolutions: req.follow_up.as_ref().map_or(&[], |(_, r)| r.as_slice()),
        row: LoopRow {
            seq: plan.seq,
            loop_no: plan.machine.loop_no,
            state: plan.machine.state.as_str(),
            critical: plan.machine.critical,
            low_streak: plan.machine.low_streak,
            techniques: &plan.techniques,
            path: &path,
            ..LoopRow::default()
        },
    };
    Ok(s.record_snapshot(&snap)?)
}

pub fn save_result(
    s: &mut Store,
    plan: &Plan,
    fin: &Finished,
    artifact_id: i64,
    info: &RecordInfo,
) -> Result<SavedCall, ToolError> {
    let recorded = fin.machine.state == LoopState::Recorded;
    let path: Vec<&str> = fin.path.iter().map(|st| st.as_str()).collect();
    let findings: &[Finding] = fin.reply.as_ref().map_or(&[], |r| r.findings.as_slice());
    let extra = LoopExtra {
        outcome_code: Some(outcome_code(fin, info)),
        critic_family: info.critic_family.as_deref(),
        independent: Some(info.independent),
        known_patterns_dropped: info.known_dropped as u32,
        export_check: info.export_check,
        verified: info.verified(),
    };
    let res = ResultRecord {
        episode_id: &plan.episode_id,
        artifact_id,
        row: LoopRow {
            seq: plan.seq + 1,
            loop_no: fin.machine.loop_no,
            state: if recorded {
                "Recorded"
            } else {
                fin.machine.state.as_str()
            },
            outcome: recorded.then(|| fin.outcome.as_str()),
            reason: fin.reason,
            score: fin.reply.as_ref().map(|r| r.score),
            delta: fin.reply.as_ref().and(fin.machine.delta),
            critical: fin.machine.critical,
            low_streak: fin.machine.low_streak,
            techniques: &plan.techniques,
            path: &path,
            extra,
        },
        findings,
    };
    let categories = plan.taxonomy.as_ref().map(|t| CategoryRecord {
        taxonomy: &t.taxonomy,
        version: &t.version,
        categories: fin.reply.as_ref().map_or(&[], |r| r.categories.as_slice()),
    });
    Ok(s.record_result_with(&res, categories)?)
}

fn findings_json(fin: &Finished, saved: &SavedCall) -> Vec<Value> {
    let Some(reply) = &fin.reply else {
        return Vec::new();
    };
    reply
        .findings
        .iter()
        .zip(&saved.finding_ids)
        .enumerate()
        .map(|(i, (f, id))| {
            let category = reply.categories.get(i).cloned().flatten();
            json!({"id": id, "severity": f.severity.as_str(), "technique": f.technique, "flaw_pattern": f.flaw_pattern,
                   "category": category, "critique": f.critique, "proposal": f.proposal, "target": f.target})
        })
        .collect()
}

pub fn render(
    plan: &Plan,
    fin: &Finished,
    saved: &SavedCall,
    files: Option<Files>,
    info: &RecordInfo,
) -> Value {
    let code = outcome_code(fin, info);
    let mut out = json!({
        "episode_id": plan.episode_id,
        "project_id": plan.req.project_id,
        "loop": fin.machine.loop_no,
        "state": fin.outcome.as_str(),
        "final_state": fin.machine.state.as_str(),
        "outcome": code,
        "path": fin.path.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        "reason": fin.reason,
        "domain": plan.req.domain,
        "router": info.router,
        "techniques": plan.techniques,
        "findings": findings_json(fin, saved),
        "score": fin.reply.as_ref().map(|r| r.score),
        "score_parts": fin.reply.as_ref().map(|r| json!({"prd_alignment": r.score_parts[0], "robustness": r.score_parts[1], "completeness": r.score_parts[2]})),
        "delta": fin.reply.as_ref().and(fin.machine.delta),
        "critic_family": info.critic_family,
        "independent": info.independent,
        "verify": info.verify,
        "verified_by_exit_code": info.verified(),
        "export_check": info.export_check,
        "known_patterns_dropped": info.known_dropped,
        "rules": match info.rules_source {
            super::rules::RulesSource::New => "new",
            super::rules::RulesSource::Stored => "stored",
            super::rules::RulesSource::Legacy => "legacy_current_settings",
        },
        "next_action": report::next_action(fin.outcome.as_str(), fin.reason, code, info.verify),
        "recurring_categories": plan.recurring_ids(),
    });
    if let (Some(obj), Some(Files { project, jsonld })) = (out.as_object_mut(), files) {
        match project {
            Ok(p) => obj.insert("export_path".into(), json!(p.display().to_string())),
            Err(e) => obj.insert("export_error".into(), json!(e)),
        };
        match jsonld {
            Ok(p) => obj.insert("jsonld_path".into(), json!(p.display().to_string())),
            Err(e) => obj.insert("jsonld_error".into(), json!(e)),
        };
    }
    out
}
