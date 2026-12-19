//! The write path (review M3). Before the critic starts, one transaction stores the snapshot:
//! project, episode, artifact with its hash, resolutions, and a loop row in the state
//! Critique. After the critic returns, a second transaction appends the result as a new
//! loop row (next seq) with its findings. A loop row in the state Critique that is the
//! newest row of its episode has no result: the call is running or was interrupted.
//! A validation error writes nothing.
use rusqlite::{OptionalExtension, params};

use super::{Store, StoreError};
use crate::artifact::ArtifactData;
use crate::critic::Finding;
use crate::input::Resolution;
use crate::timeutil::now_ms;

pub struct NewEpisode<'a> {
    pub prd_intent: &'a str,
    pub worker_agent: &'a str,
    pub domain: Option<&'a str>,
    /// The deciding values of contract section 4b as JSON (None: not stored).
    pub rules: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LoopRow<'a> {
    pub seq: i64,
    pub loop_no: u32,
    pub state: &'a str,
    pub outcome: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub score: Option<u8>,
    pub delta: Option<i32>,
    pub critical: u32,
    pub low_streak: u32,
    pub techniques: &'a [String],
    pub path: &'a [&'a str],
    /// Phase 2 columns (schema::PHASE2_COLUMNS). None and 0 for a snapshot row.
    pub extra: LoopExtra<'a>,
}

/// The Phase 2 record of a loop result (contract sections 3 to 6).
#[derive(Debug, Clone, Copy, Default)]
pub struct LoopExtra<'a> {
    pub outcome_code: Option<&'a str>,
    pub critic_family: Option<&'a str>,
    pub independent: Option<bool>,
    pub known_patterns_dropped: u32,
    pub export_check: Option<&'a str>,
    pub verified: bool,
}

pub struct Snapshot<'a> {
    pub project_id: &'a str,
    pub episode_id: &'a str,
    pub new_episode: Option<NewEpisode<'a>>,
    pub artifact: &'a ArtifactData,
    pub resolutions: &'a [Resolution],
    pub row: LoopRow<'a>,
}

#[derive(Debug, Clone, Copy)]
pub struct SavedSnapshot {
    pub artifact_id: i64,
    pub loop_id: i64,
}

pub struct ResultRecord<'a> {
    pub episode_id: &'a str,
    pub artifact_id: i64,
    pub row: LoopRow<'a>,
    pub findings: &'a [Finding],
}

/// The categories of the findings of one result (Phase 3 contract section 4): one entry per
/// finding in order; None (or a missing entry) writes no row for that finding.
#[derive(Debug, Clone, Copy)]
pub struct CategoryRecord<'a> {
    pub taxonomy: &'a str,
    pub version: &'a str,
    pub categories: &'a [Option<String>],
}

#[derive(Debug, Clone)]
pub struct SavedCall {
    pub loop_id: i64,
    pub finding_ids: Vec<i64>,
}

/// A savepoint: at the top level it acts as a transaction; inside Store::precheck it is
/// nested, so the outer rollback removes its rows again.
type Tx<'c> = rusqlite::Savepoint<'c>;

impl Store {
    /// Runs f inside a savepoint that is always rolled back: f can write the pending result
    /// and export an image of it, and nothing stays in the store (contract section 3 check).
    /// A failed rollback marks the store failed (contract section 4c).
    pub fn precheck<T>(&mut self, f: impl FnOnce(&mut Store) -> T) -> Result<T, StoreError> {
        self.writable()?;
        self.conn.execute_batch("SAVEPOINT ultron_precheck")?;
        self.precheck_depth += 1;
        let out = f(self);
        self.precheck_depth -= 1;
        let rolled = self
            .conn
            .execute_batch("ROLLBACK TO ultron_precheck; RELEASE ultron_precheck");
        if rolled.is_err() || !self.conn.is_autocommit() {
            self.failed = true;
            return Err(StoreError::Failed);
        }
        Ok(out)
    }

    pub fn record_snapshot(&mut self, snap: &Snapshot<'_>) -> Result<SavedSnapshot, StoreError> {
        self.writable()?;
        let result = snapshot_tx(&mut self.conn, snap);
        self.settle(result)
    }

    pub fn record_result(&mut self, res: &ResultRecord<'_>) -> Result<SavedCall, StoreError> {
        self.record_result_with(res, None)
    }

    /// record_result with the category rows, written in the same transaction as the findings.
    pub fn record_result_with(
        &mut self,
        res: &ResultRecord<'_>,
        categories: Option<CategoryRecord<'_>>,
    ) -> Result<SavedCall, StoreError> {
        self.writable()?;
        let result = result_tx(&mut self.conn, res, categories);
        self.settle(result)
    }
}

fn snapshot_tx(
    conn: &mut rusqlite::Connection,
    snap: &Snapshot<'_>,
) -> Result<SavedSnapshot, StoreError> {
    let now = now_ms();
    let tx = conn.savepoint()?;
    insert_episode(&tx, snap, now)?;
    let artifact_id = insert_artifact(&tx, snap, now)?;
    insert_resolutions(&tx, snap, now)?;
    let loop_id = insert_loop(&tx, snap.episode_id, &snap.row, artifact_id, now)?;
    tx.commit()?;
    Ok(SavedSnapshot {
        artifact_id,
        loop_id,
    })
}

fn result_tx(
    conn: &mut rusqlite::Connection,
    res: &ResultRecord<'_>,
    categories: Option<CategoryRecord<'_>>,
) -> Result<SavedCall, StoreError> {
    let now = now_ms();
    let tx = conn.savepoint()?;
    let loop_id = insert_loop(&tx, res.episode_id, &res.row, res.artifact_id, now)?;
    let finding_ids = insert_findings(&tx, res.episode_id, res.findings, loop_id, now)?;
    if let Some(c) = categories {
        insert_categories(&tx, &finding_ids, c, now)?;
    }
    tx.commit()?;
    Ok(SavedCall {
        loop_id,
        finding_ids,
    })
}

fn insert_episode(tx: &Tx<'_>, rec: &Snapshot<'_>, now: i64) -> Result<(), StoreError> {
    tx.execute(
        "INSERT OR IGNORE INTO projects (id, created_at) VALUES (?1, ?2)",
        params![rec.project_id, now],
    )?;
    if let Some(ep) = &rec.new_episode {
        tx.execute(
            "INSERT INTO episodes (id, project_id, prd_intent, worker_agent, domain, created_at, rules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                rec.episode_id,
                rec.project_id,
                ep.prd_intent,
                ep.worker_agent,
                ep.domain,
                now,
                ep.rules
            ],
        )?;
    }
    Ok(())
}

fn insert_artifact(tx: &Tx<'_>, rec: &Snapshot<'_>, now: i64) -> Result<i64, StoreError> {
    let a = rec.artifact;
    tx.execute(
        "INSERT INTO artifacts (project_id, kind, path, sha256, bytes, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            rec.project_id,
            a.kind.as_str(),
            a.path,
            a.sha256,
            a.bytes as i64,
            a.content,
            now
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

fn insert_resolutions(tx: &Tx<'_>, rec: &Snapshot<'_>, now: i64) -> Result<(), StoreError> {
    for r in rec.resolutions {
        tx.execute(
            "INSERT INTO resolutions (finding_id, episode_id, decision, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                r.finding_id,
                rec.episode_id,
                r.decision.as_str(),
                r.reason,
                now
            ],
        )?;
    }
    Ok(())
}

fn insert_findings(
    tx: &Tx<'_>,
    episode_id: &str,
    findings: &[Finding],
    loop_id: i64,
    now: i64,
) -> Result<Vec<i64>, StoreError> {
    let mut ids = Vec::with_capacity(findings.len());
    for f in findings {
        let canonical = ensure_pattern(tx, &f.flaw_pattern, &f.proposal, now)?;
        tx.execute(
            "INSERT INTO findings (loop_id, episode_id, severity, technique, flaw_pattern, flaw_name,
             critique, proposal, target, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![loop_id, episode_id, f.severity.as_str(), f.technique, canonical,
                    f.flaw_pattern, f.critique, f.proposal, f.target, now],
        )?;
        ids.push(tx.last_insert_rowid());
    }
    Ok(ids)
}

fn insert_categories(
    tx: &Tx<'_>,
    finding_ids: &[i64],
    c: CategoryRecord<'_>,
    now: i64,
) -> Result<(), StoreError> {
    for (id, category) in finding_ids.iter().zip(c.categories) {
        if let Some(category) = category {
            tx.execute(
                "INSERT INTO finding_categories (finding_id, taxonomy, version, category, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, c.taxonomy, c.version, category, now],
            )?;
        }
    }
    Ok(())
}

fn insert_loop(
    tx: &Tx<'_>,
    episode_id: &str,
    r: &LoopRow<'_>,
    artifact_id: i64,
    now: i64,
) -> Result<i64, StoreError> {
    let techniques = serde_json::to_string(r.techniques).unwrap_or_else(|_| "[]".into());
    let path = serde_json::to_string(r.path).unwrap_or_else(|_| "[]".into());
    let x = &r.extra;
    tx.execute(
        "INSERT INTO loops (episode_id, seq, loop_no, artifact_id, state, outcome, reason, score, delta,
         critical, low_streak, techniques, path, verified_by_exit_code, created_at,
         outcome_code, critic_family, independent, known_patterns_dropped, export_check)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        params![episode_id, r.seq, r.loop_no, artifact_id, r.state, r.outcome, r.reason,
                r.score, r.delta, r.critical, r.low_streak, techniques, path, x.verified, now,
                x.outcome_code, x.critic_family, x.independent, x.known_patterns_dropped, x.export_check],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Normalized name for entity resolution: one pattern row per case-folded name. The name
/// as the critic gave it stays in findings.flaw_name and becomes an alias in the export.
pub fn pattern_norm(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn ensure_pattern(tx: &Tx<'_>, name: &str, proposal: &str, now: i64) -> Result<String, StoreError> {
    let norm = pattern_norm(name);
    let found: Option<String> = tx
        .query_row(
            "SELECT name FROM flaw_patterns WHERE norm = ?1",
            params![norm],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(canonical) = found {
        return Ok(canonical);
    }
    let rule: String = proposal
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect();
    tx.execute(
        "INSERT INTO flaw_patterns (name, norm, rule, status, created_at) VALUES (?1, ?2, ?3, 'active', ?4)",
        params![name, norm, rule, now],
    )?;
    Ok(name.to_owned())
}
