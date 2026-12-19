//! The JSON-LD file of one episode (Phase 3 contract section 7, the shape of
//! docs/PRD.v1.0.0.original.md with its changes): ULTRON_HOME/exports/<project_id>/episodes/
//! <episode_id>.jsonld. It has no abstracted_rule. The top-level marker "generator" lets the
//! guarded write of the project export refuse a file that the core did not make.
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::data::EXPORT_ROW_LIMIT;
use super::{ExportError, GENERATOR, write_guarded};
use crate::config::ensure_child_dir;
use crate::input::{valid_episode_id, valid_project_id};
use crate::store::{Store, StoreError};

pub fn jsonld_path(exports_dir: &Path, project_id: &str, episode_id: &str) -> PathBuf {
    exports_dir
        .join(project_id)
        .join("episodes")
        .join(format!("{episode_id}.jsonld"))
}

pub fn export_episode(
    store: &Store,
    exports_dir: &Path,
    project_id: &str,
    episode_id: &str,
) -> Result<PathBuf, ExportError> {
    if !valid_project_id(project_id) || !valid_episode_id(episode_id) {
        return Err(ExportError::BadProject);
    }
    let value = episode(store.conn(), episode_id).map_err(ExportError::Store)?;
    let dir = exports_dir.join(project_id);
    let episodes = dir.join("episodes");
    for d in [exports_dir, dir.as_path(), episodes.as_path()] {
        ensure_child_dir(d).map_err(|e| ExportError::Io(e.kind()))?;
    }
    let path = jsonld_path(exports_dir, project_id, episode_id);
    write_guarded(&path, &value)?;
    Ok(path)
}

/// outcome_code, outcome, state and artifact path of the newest loop row.
type Newest = (Option<String>, Option<String>, String, Option<String>);

struct LoopFacts {
    techniques: Vec<String>,
    target: Option<String>,
    status: Option<String>,
    before: Option<i64>,
    after: Option<i64>,
}

fn loop_facts(c: &Connection, ep: &str) -> Result<LoopFacts, StoreError> {
    let first: Option<String> = c
        .query_row(
            "SELECT techniques FROM loops WHERE episode_id = ?1 ORDER BY seq LIMIT 1",
            params![ep],
            |r| r.get(0),
        )
        .optional()?;
    let newest: Option<Newest> = c
        .query_row(
            "SELECT l.outcome_code, l.outcome, l.state, a.path FROM loops l JOIN artifacts a ON a.id = l.artifact_id
             WHERE l.episode_id = ?1 ORDER BY l.seq DESC LIMIT 1",
            params![ep],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let score = |order: &str| -> Result<Option<i64>, StoreError> {
        let sql = format!(
            "SELECT score FROM loops WHERE episode_id = ?1 AND score IS NOT NULL ORDER BY seq {order} LIMIT 1"
        );
        Ok(c.query_row(&sql, params![ep], |r| r.get(0)).optional()?)
    };
    let (code, outcome, state, target) = newest.unwrap_or((None, None, String::new(), None));
    Ok(LoopFacts {
        techniques: first
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
        target,
        status: code.or(outcome).or(Some(state).filter(|s| !s.is_empty())),
        before: score("ASC")?,
        after: score("DESC")?,
    })
}

/// Findings of the episode with their category, newest resolution and promotion state.
fn findings(c: &Connection, ep: &str) -> Result<(Vec<Value>, Vec<String>), StoreError> {
    let mut stmt = c.prepare(
        "SELECT f.severity, f.technique, f.flaw_pattern, fc.category, f.critique, f.proposal,
                (SELECT r.decision FROM resolutions r WHERE r.finding_id = f.id ORDER BY r.id DESC LIMIT 1),
                (SELECT p.status FROM category_promotions p WHERE p.taxonomy = fc.taxonomy
                   AND p.category = fc.category ORDER BY p.id DESC LIMIT 1)
         FROM findings f LEFT JOIN finding_categories fc ON fc.finding_id = f.id
         WHERE f.episode_id = ?1 ORDER BY f.id LIMIT ?2",
    )?;
    let mut promoted = Vec::new();
    let rows = stmt.query_map(params![ep, EXPORT_ROW_LIMIT], |r| {
        let category: Option<String> = r.get(3)?;
        let status: Option<String> = r.get(7)?;
        let item = json!({"severity": r.get::<_, String>(0)?, "technique": r.get::<_, String>(1)?,
                          "flaw_pattern": r.get::<_, String>(2)?, "category": category,
                          "critique": r.get::<_, String>(4)?, "domain_upgrade_proposal": r.get::<_, String>(5)?,
                          "resolution": r.get::<_, Option<String>>(6)?});
        Ok((item, category.filter(|_| status.as_deref() == Some("promoted"))))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (item, cat) = row?;
        list.push(item);
        promoted.extend(cat);
    }
    promoted.sort();
    promoted.dedup();
    Ok((list, promoted))
}

pub fn episode(c: &Connection, ep: &str) -> Result<Value, StoreError> {
    let (project, domain, worker): (String, Option<String>, String) = c.query_row(
        "SELECT project_id, domain, worker_agent FROM episodes WHERE id = ?1",
        params![ep],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let facts = loop_facts(c, ep)?;
    let (list, promoted) = findings(c, ep)?;
    let delta = facts.before.zip(facts.after).map(|(b, a)| a - b);
    Ok(json!({
        "@context": "https://voidlight.kr/ns/ultron#",
        "@type": "CritiqueEpisode",
        "id": format!("urn:ultron:critique:{ep}"),
        "generator": GENERATOR,
        "project_id": project,
        "domain": domain,
        "worker_agent": worker,
        "techniques_applied": facts.techniques,
        "target_artifact": facts.target,
        "findings": list,
        "resolution": {"status": facts.status, "quality_score_before": facts.before,
                       "quality_score_after": facts.after, "quality_delta": delta},
        "gemma_os_promotion": {"eligible": !promoted.is_empty(), "categories": promoted}
    }))
}
