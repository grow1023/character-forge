//! Read queries. Each list query has a LIMIT so that memory stays bounded.
use rusqlite::{OptionalExtension, params};

use super::{Store, StoreError};

/// The newest loop row of an episode.
#[derive(Debug, Clone)]
pub struct EpisodeHead {
    pub episode_id: String,
    pub project_id: String,
    pub loop_id: i64,
    pub seq: i64,
    pub loop_no: u32,
    pub state: String,
    pub score: Option<u8>,
    pub delta: Option<i32>,
    pub critical: u32,
    pub low_streak: u32,
}

#[derive(Debug, Clone)]
pub struct FindingRow {
    pub id: i64,
    pub severity: String,
}

#[derive(Debug, Clone)]
pub struct StateCount {
    pub state: String,
    pub outcome: Option<String>,
    pub count: i64,
}

pub const LIST_LIMIT: i64 = 5001;

impl Store {
    pub fn episode_head(&self, episode_id: &str) -> Result<Option<EpisodeHead>, StoreError> {
        let head = self
            .conn
            .query_row(
                "SELECT l.episode_id, e.project_id, l.id, l.seq, l.loop_no, l.state, l.score, l.delta,
                        l.critical, l.low_streak
                 FROM loops l JOIN episodes e ON e.id = l.episode_id
                 WHERE l.episode_id = ?1 ORDER BY l.seq DESC LIMIT 1",
                params![episode_id],
                |r| {
                    Ok(EpisodeHead {
                        episode_id: r.get(0)?,
                        project_id: r.get(1)?,
                        loop_id: r.get(2)?,
                        seq: r.get(3)?,
                        loop_no: r.get(4)?,
                        state: r.get(5)?,
                        score: r.get(6)?,
                        delta: r.get(7)?,
                        critical: r.get(8)?,
                        low_streak: r.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(head)
    }

    pub fn loop_findings(&self, loop_id: i64) -> Result<Vec<FindingRow>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, severity FROM findings WHERE loop_id = ?1 ORDER BY id LIMIT ?2")?;
        let rows = stmt.query_map(params![loop_id, LIST_LIMIT], |r| {
            Ok(FindingRow {
                id: r.get(0)?,
                severity: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Counts of episodes by the state of their newest loop row.
    pub fn state_counts(&self, project: Option<&str>) -> Result<Vec<StateCount>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.state, l.outcome, COUNT(*) FROM loops l JOIN episodes e ON e.id = l.episode_id
             WHERE l.seq = (SELECT MAX(seq) FROM loops WHERE episode_id = l.episode_id)
               AND (?1 IS NULL OR e.project_id = ?1)
             GROUP BY l.state, l.outcome ORDER BY l.state, l.outcome",
        )?;
        let rows = stmt.query_map(params![project], |r| {
            Ok(StateCount {
                state: r.get(0)?,
                outcome: r.get(1)?,
                count: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Episodes whose newest loop row is a snapshot in the state Critique, with no result.
    pub fn critique_heads(&self, project: Option<&str>) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.episode_id FROM loops l JOIN episodes e ON e.id = l.episode_id
             WHERE l.state = 'Critique'
               AND l.seq = (SELECT MAX(seq) FROM loops WHERE episode_id = l.episode_id)
               AND (?1 IS NULL OR e.project_id = ?1)
             ORDER BY l.id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![project, LIST_LIMIT], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// worker_agent and the stored rules (JSON, None for an episode of an older store).
    pub fn episode_rules(
        &self,
        episode_id: &str,
    ) -> Result<Option<(String, Option<String>)>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT worker_agent, rules FROM episodes WHERE id = ?1",
                params![episode_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row)
    }

    /// Number of projects in the store (I-8, ultron_status).
    pub fn count_projects(&self, project: Option<&str>) -> Result<i64, StoreError> {
        let n = self.conn.query_row(
            "SELECT COUNT(*) FROM projects WHERE ?1 IS NULL OR id = ?1",
            params![project],
            |r| r.get(0),
        )?;
        Ok(n)
    }

    /// Number of loop rows whose export check failed (contract section 3).
    pub fn count_export_check_failed(&self, project: Option<&str>) -> Result<i64, StoreError> {
        let n = self.conn.query_row(
            "SELECT COUNT(*) FROM loops l JOIN episodes e ON e.id = l.episode_id
             WHERE l.export_check = 'failed' AND (?1 IS NULL OR e.project_id = ?1)",
            params![project],
            |r| r.get(0),
        )?;
        Ok(n)
    }

    /// Outcome values of section 5 on the newest row of each episode (Phase 2 rows only).
    pub fn outcome_code_counts(
        &self,
        project: Option<&str>,
    ) -> Result<Vec<(String, i64)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.outcome_code, COUNT(*) FROM loops l JOIN episodes e ON e.id = l.episode_id
             WHERE l.seq = (SELECT MAX(seq) FROM loops WHERE episode_id = l.episode_id)
               AND l.outcome_code IS NOT NULL AND (?1 IS NULL OR e.project_id = ?1)
             GROUP BY l.outcome_code ORDER BY l.outcome_code",
        )?;
        let rows = stmt.query_map(params![project], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn count_rows(&self, table: &str) -> Result<i64, StoreError> {
        if !super::schema::TABLES.contains(&table) {
            return Err(StoreError::Damaged(format!("unknown table {table}")));
        }
        let n = self
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        Ok(n)
    }
}
