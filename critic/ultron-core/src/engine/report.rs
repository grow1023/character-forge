//! JSON shapes of the tool results.
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::status::StoreCounts;
use crate::rss::rss_kb;

pub fn status(
    sc: &StoreCounts,
    critique: (usize, usize),
    paths: &(PathBuf, PathBuf),
    project: Option<&str>,
) -> Value {
    let (store, export) = paths;
    let (running, interrupted) = critique;
    let mut states: BTreeMap<String, i64> = BTreeMap::new();
    let mut outcomes: BTreeMap<String, i64> = BTreeMap::new();
    for c in &sc.states {
        *states.entry(c.state.clone()).or_default() += c.count;
        if let Some(o) = &c.outcome {
            *outcomes.entry(o.clone()).or_default() += c.count;
        }
    }
    let (g, nodes, truncated) = sc.graph;
    let codes: BTreeMap<String, i64> = sc.outcome_codes.iter().cloned().collect();
    json!({
        "version": crate::VERSION,
        "project_id": project,
        "states": states,
        "outcomes": outcomes,
        "outcome_codes": codes,
        "projects": sc.projects,
        "store": if sc.store_failed { "failed" } else { "ok" },
        "export_check_failed": sc.export_check_failed,
        "running": running,
        "interrupted": interrupted,
        "counts": {"episodes": g.episodes, "findings": g.findings, "flaw_patterns": g.flaw_patterns},
        "graph_nodes": nodes,
        "graph_truncated": truncated,
        "store_path": store.display().to_string(),
        "export_path": export.display().to_string(),
        "rss_kb": rss_kb()
    })
}

/// What was not checked for a pass that is not passed_verified (contract section 5). verify
/// is the state of the verify run of this loop, so the text names the real cause.
fn unchecked(code: &str, verify: &str) -> String {
    let mut gaps = Vec::new();
    if code.contains("unverified") {
        gaps.push(match verify {
            "not_registered" => {
                "no verify command ran (none is registered for this project in projects.toml)"
            }
            _ => "the registered verify command did not run in this loop",
        });
    }
    if code.contains("not_independent") {
        gaps.push("the critic is not independent of the worker (same family, or the worker family is unknown)");
    }
    gaps.join("; ")
}

pub fn next_action(state: &str, reason: Option<&str>, code: &str, verify: &str) -> String {
    match state {
        "AwaitRefine" => "Fix each CRITICAL and MAJOR finding. Then call ultron_critique again with this episode_id, \
             the refined artifact, and one resolution (accepted or rejected, with a reason) for each CRITICAL and MAJOR finding."
            .into(),
        "Passed" if code == "passed_verified" => {
            "Done: the episode passed, the registered verify command exited 0, and the critic is independent. The score is advisory.".into()
        }
        "Passed" => format!(
            "The episode passed ({code}), but not everything was checked: {}. Do not treat this as passed_verified. The score is advisory.",
            unchecked(code, verify)
        ),
        "Escalated" => format!("Stop and ask the user to decide ({}). The episode is recorded.", reason.unwrap_or("escalated")),
        _ => format!(
            "The critic failed ({}). This is not a pass. Check the critic setup, then start a new episode.",
            reason.unwrap_or("unknown")
        ),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn next_action_names_the_real_cause() {
        let none = super::next_action("Passed", None, "passed_unverified", "not_registered");
        assert!(none.contains("none is registered"));
        let not_run = super::next_action("Passed", None, "passed_unverified", "not_run");
        assert!(!not_run.contains("none is registered") && not_run.contains("did not run"));
    }
}
