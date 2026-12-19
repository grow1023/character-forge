//! Categories in the store (Phase 3 contract sections 4 and 5): the reusability score, the
//! state of a category (the newest row of category_promotions), and the two writes. Both
//! tables are append-only: a retirement is a new row.
use std::collections::BTreeMap;

use rusqlite::params;

use super::query::LIST_LIMIT;
use super::{Store, StoreError};
use crate::timeutil::now_ms;

/// The number of different projects that count for a category (contract section 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryScore {
    pub category: String,
    pub projects: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryState {
    Promoted,
    Retired,
}

impl CategoryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Promoted => "promoted",
            Self::Retired => "retired",
        }
    }
}

/// A project counts when one of its episodes has a loop N with an accepted finding of the
/// category and (?2 = 1) the next loop has a critic reply (score) and no CRITICAL or MAJOR
/// finding of the category. The category other, System findings and findings with no
/// category row never count.
const SCORE_SQL: &str = "
SELECT fc.category, COUNT(DISTINCT e.project_id) AS n
FROM findings f
JOIN finding_categories fc ON fc.finding_id = f.id
JOIN loops l ON l.id = f.loop_id
JOIN episodes e ON e.id = f.episode_id
WHERE fc.taxonomy = ?1
  AND fc.category <> 'other'
  AND f.technique <> 'System'
  AND EXISTS (SELECT 1 FROM resolutions r WHERE r.finding_id = f.id AND r.decision = 'accepted')
  AND (?2 = 0 OR EXISTS (
      SELECT 1 FROM loops n
      WHERE n.episode_id = l.episode_id AND n.loop_no = l.loop_no + 1 AND n.score IS NOT NULL
        AND NOT EXISTS (
            SELECT 1 FROM findings g JOIN finding_categories gc ON gc.finding_id = g.id
            WHERE g.loop_id = n.id AND gc.taxonomy = fc.taxonomy AND gc.category = fc.category
              AND g.severity IN ('CRITICAL', 'MAJOR'))))
GROUP BY fc.category
ORDER BY n DESC, fc.category
LIMIT ?3";

type Tx<'c> = rusqlite::Savepoint<'c>;

impl Store {
    /// Each category of the taxonomy with a score of 1 or more, highest first, then by id.
    pub fn category_scores(
        &self,
        taxonomy: &str,
        require_not_recurring: bool,
    ) -> Result<Vec<CategoryScore>, StoreError> {
        let mut stmt = self.conn.prepare(SCORE_SQL)?;
        let rows = stmt.query_map(params![taxonomy, require_not_recurring, LIST_LIMIT], |r| {
            Ok(CategoryScore {
                category: r.get(0)?,
                projects: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Categories that have a finding in the project.
    pub fn project_categories(
        &self,
        taxonomy: &str,
        project: &str,
    ) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT fc.category FROM finding_categories fc
             JOIN findings f ON f.id = fc.finding_id JOIN episodes e ON e.id = f.episode_id
             WHERE fc.taxonomy = ?1 AND e.project_id = ?2 ORDER BY fc.category LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![taxonomy, project, LIST_LIMIT], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The state of each category that has a promotion row: its newest row.
    pub fn category_states(
        &self,
        taxonomy: &str,
    ) -> Result<BTreeMap<String, CategoryState>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT c.category, c.status FROM category_promotions c
             WHERE c.taxonomy = ?1 AND c.id = (SELECT MAX(id) FROM category_promotions
                 WHERE taxonomy = c.taxonomy AND category = c.category)
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![taxonomy, LIST_LIMIT], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (category, status) = row?;
            let state = if status == "retired" {
                CategoryState::Retired
            } else {
                CategoryState::Promoted
            };
            out.insert(category, state);
        }
        Ok(out)
    }

    /// For each category: the number of findings and the different flaw_pattern values.
    pub fn category_findings(
        &self,
        taxonomy: &str,
    ) -> Result<BTreeMap<String, (i64, Vec<String>)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT fc.category, COUNT(*), group_concat(DISTINCT f.flaw_pattern)
             FROM finding_categories fc JOIN findings f ON f.id = fc.finding_id
             WHERE fc.taxonomy = ?1 GROUP BY fc.category LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![taxonomy, LIST_LIMIT], |r| {
            let names: Option<String> = r.get(2)?;
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, names))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (category, n, names) = row?;
            let mut aliases: Vec<String> = names
                .map(|t| t.split(',').map(str::to_owned).collect())
                .unwrap_or_default();
            aliases.sort();
            aliases.truncate(50);
            out.insert(category, (n, aliases));
        }
        Ok(out)
    }

    /// Adds one row with the status promoted for each (category, projects), in one transaction.
    pub fn promote_categories(
        &mut self,
        taxonomy: &str,
        rows: &[(String, i64)],
    ) -> Result<(), StoreError> {
        self.writable()?;
        let result = promotion_tx(&mut self.conn, taxonomy, rows, "promoted");
        self.settle(result)
    }

    /// Adds a row with the status retired (contract section 4). No tool input calls it.
    pub fn retire_category(
        &mut self,
        taxonomy: &str,
        category: &str,
        projects: i64,
    ) -> Result<(), StoreError> {
        self.writable()?;
        let rows = [(category.to_owned(), projects)];
        let result = promotion_tx(&mut self.conn, taxonomy, &rows, "retired");
        self.settle(result)
    }
}

fn promotion_tx(
    conn: &mut rusqlite::Connection,
    taxonomy: &str,
    rows: &[(String, i64)],
    status: &str,
) -> Result<(), StoreError> {
    let now = now_ms();
    let tx: Tx<'_> = conn.savepoint()?;
    for (category, projects) in rows {
        tx.execute(
            "INSERT INTO category_promotions (taxonomy, category, status, projects, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![taxonomy, category, status, projects, now],
        )?;
    }
    tx.commit()?;
    Ok(())
}
