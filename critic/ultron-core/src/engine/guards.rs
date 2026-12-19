//! Checks and marks of a critique call: the running mark of an episode (review M3) and the
//! check of the resolutions of a follow-up call.
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::ToolError;
use crate::critic::Severity;
use crate::input::Resolution;
use crate::store::FindingRow;

/// Marks an episode as running in this process; the mark goes away on drop, also when the
/// call is cut off. A Critique head row of an episode with no mark is "interrupted".
pub struct RunningMark {
    set: Arc<Mutex<HashSet<String>>>,
    id: String,
}

impl RunningMark {
    pub fn take(set: &Arc<Mutex<HashSet<String>>>, id: &str) -> Result<Self, ToolError> {
        let mut guard = set
            .lock()
            .map_err(|_| ToolError("running set poisoned".into()))?;
        if !guard.insert(id.to_owned()) {
            return Err(ToolError(
                "a critique of this episode is running now".into(),
            ));
        }
        Ok(Self {
            set: Arc::clone(set),
            id: id.to_owned(),
        })
    }
}

impl Drop for RunningMark {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.set.lock() {
            guard.remove(&self.id);
        }
    }
}

/// Each resolution names a finding of the previous loop once, and each CRITICAL and MAJOR
/// finding of that loop has a resolution.
pub fn check_resolutions(
    findings: &[FindingRow],
    resolutions: &[Resolution],
) -> Result<(), ToolError> {
    let ids: HashSet<i64> = findings.iter().map(|f| f.id).collect();
    let mut seen = HashSet::new();
    for r in resolutions {
        if !ids.contains(&r.finding_id) {
            return Err(ToolError(format!(
                "finding {} is not a finding of the previous loop",
                r.finding_id
            )));
        }
        if !seen.insert(r.finding_id) {
            return Err(ToolError(format!(
                "finding {} has two resolutions",
                r.finding_id
            )));
        }
    }
    let missing: Vec<String> = findings
        .iter()
        .filter(|f| f.severity != Severity::Minor.as_str() && !seen.contains(&f.id))
        .map(|f| f.id.to_string())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(ToolError(format!(
            "resolutions missing for CRITICAL or MAJOR findings: {}",
            missing.join(", ")
        )))
    }
}
