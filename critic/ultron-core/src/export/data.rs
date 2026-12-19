//! Rows of one project, read for the ontology export. Each query has a row limit; a project
//! above it is exported in part and the changelog says so.
use rusqlite::{Connection, params};

use crate::store::{Store, StoreError};

pub const EXPORT_ROW_LIMIT: i64 = 20_000;

pub struct EpisodeRow {
    pub id: String,
    pub worker_agent: String,
    pub domain: Option<String>,
    pub state: String,
    pub outcome: Option<String>,
    pub reason: Option<String>,
    pub verified: bool,
    pub outcome_code: Option<String>,
}

pub struct ArtifactRow {
    pub id: i64,
    pub episode_id: String,
    pub kind: String,
    pub path: Option<String>,
    pub sha256: String,
    pub bytes: i64,
    pub techniques: String,
}

pub struct FindingRow {
    pub id: i64,
    pub episode_id: String,
    pub severity: String,
    pub technique: String,
    pub pattern: String,
    pub critique: String,
    pub proposal: String,
    pub target: Option<String>,
}

pub struct ResolutionRow {
    pub id: i64,
    pub finding_id: i64,
    pub decision: String,
    pub reason: String,
}

pub struct PatternRow {
    pub name: String,
    pub rule: String,
    pub aliases: Vec<String>,
}

pub struct ExportData {
    pub project_id: String,
    pub episodes: Vec<EpisodeRow>,
    pub artifacts: Vec<ArtifactRow>,
    pub findings: Vec<FindingRow>,
    pub resolutions: Vec<ResolutionRow>,
    pub patterns: Vec<PatternRow>,
    pub truncated: bool,
}

pub fn load(store: &Store, project: &str) -> Result<ExportData, StoreError> {
    let c = store.conn();
    let episodes = episodes(c, project)?;
    let artifacts = artifacts(c, project)?;
    let findings = findings(c, project)?;
    let resolutions = resolutions(c, project)?;
    let patterns = patterns(c, project)?;
    let limit = EXPORT_ROW_LIMIT as usize;
    let truncated = [
        episodes.len(),
        artifacts.len(),
        findings.len(),
        resolutions.len(),
        patterns.len(),
    ]
    .iter()
    .any(|&n| n >= limit);
    Ok(ExportData {
        project_id: project.to_owned(),
        episodes,
        artifacts,
        findings,
        resolutions,
        patterns,
        truncated,
    })
}

fn episodes(c: &Connection, project: &str) -> Result<Vec<EpisodeRow>, StoreError> {
    let mut stmt = c.prepare(
        "SELECT e.id, e.worker_agent, e.domain, l.state, l.outcome, l.reason, l.verified_by_exit_code,
                l.outcome_code FROM episodes e
         JOIN loops l ON l.episode_id = e.id
         WHERE e.project_id = ?1 AND l.seq = (SELECT MAX(seq) FROM loops WHERE episode_id = e.id)
         ORDER BY e.created_at, e.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project, EXPORT_ROW_LIMIT], |r| {
        Ok(EpisodeRow {
            id: r.get(0)?,
            worker_agent: r.get(1)?,
            domain: r.get(2)?,
            state: r.get(3)?,
            outcome: r.get(4)?,
            reason: r.get(5)?,
            verified: r.get::<_, i64>(6)? != 0,
            outcome_code: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn artifacts(c: &Connection, project: &str) -> Result<Vec<ArtifactRow>, StoreError> {
    let mut stmt = c.prepare(
        "SELECT DISTINCT a.id, l.episode_id, a.kind, a.path, a.sha256, a.bytes, l.techniques FROM loops l
         JOIN artifacts a ON a.id = l.artifact_id JOIN episodes e ON e.id = l.episode_id
         WHERE e.project_id = ?1 ORDER BY a.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project, EXPORT_ROW_LIMIT], |r| {
        Ok(ArtifactRow {
            id: r.get(0)?,
            episode_id: r.get(1)?,
            kind: r.get(2)?,
            path: r.get(3)?,
            sha256: r.get(4)?,
            bytes: r.get(5)?,
            techniques: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn findings(c: &Connection, project: &str) -> Result<Vec<FindingRow>, StoreError> {
    let mut stmt = c.prepare(
        "SELECT f.id, f.episode_id, f.severity, f.technique, f.flaw_pattern, f.critique, f.proposal, f.target
         FROM findings f JOIN episodes e ON e.id = f.episode_id WHERE e.project_id = ?1 ORDER BY f.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project, EXPORT_ROW_LIMIT], |r| {
        Ok(FindingRow {
            id: r.get(0)?,
            episode_id: r.get(1)?,
            severity: r.get(2)?,
            technique: r.get(3)?,
            pattern: r.get(4)?,
            critique: r.get(5)?,
            proposal: r.get(6)?,
            target: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn resolutions(c: &Connection, project: &str) -> Result<Vec<ResolutionRow>, StoreError> {
    let mut stmt = c.prepare(
        "SELECT r.id, r.finding_id, r.decision, r.reason FROM resolutions r
         JOIN episodes e ON e.id = r.episode_id WHERE e.project_id = ?1 ORDER BY r.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project, EXPORT_ROW_LIMIT], |r| {
        Ok(ResolutionRow {
            id: r.get(0)?,
            finding_id: r.get(1)?,
            decision: r.get(2)?,
            reason: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn patterns(c: &Connection, project: &str) -> Result<Vec<PatternRow>, StoreError> {
    let mut stmt = c.prepare(
        "SELECT p.name, p.rule,
                (SELECT group_concat(DISTINCT f2.flaw_name) FROM findings f2
                 WHERE f2.flaw_pattern = p.name AND f2.flaw_name <> p.name)
         FROM flaw_patterns p WHERE p.name IN (
             SELECT f.flaw_pattern FROM findings f JOIN episodes e ON e.id = f.episode_id WHERE e.project_id = ?1)
         ORDER BY p.name LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project, EXPORT_ROW_LIMIT], |r| {
        let aliases: Option<String> = r.get(2)?;
        Ok(PatternRow {
            name: r.get(0)?,
            rule: r.get(1)?,
            aliases: aliases
                .map(|a| a.split(',').map(str::to_owned).collect())
                .unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}
