//! ultron_promote (Phase 3 contract section 5). The key of a promotion is the pair (taxonomy,
//! category). A dry run writes nothing; dry_run false adds one promoted row for each candidate
//! that meets the threshold and has the state candidate, then writes the global export.
use std::path::Path;

use serde_json::{Value, json};

use super::{Engine, ToolError};
use crate::export::global::write_global;
use crate::input::{self, PromoteInput};
use crate::promotion::PromotionSettings;
use crate::store::{Store, StoreError};
use crate::taxonomy::Taxonomy;

struct Candidate {
    category: String,
    name: String,
    score: i64,
    meets: bool,
    state: &'static str,
}

fn candidates(
    s: &Store,
    tax: &Taxonomy,
    promo: &PromotionSettings,
    project: Option<&str>,
) -> Result<Vec<Candidate>, StoreError> {
    let states = s.category_states(&tax.id)?;
    let seen = match project {
        Some(p) => Some(s.project_categories(&tax.id, p)?),
        None => None,
    };
    let list = s
        .category_scores(&tax.id, promo.require_not_recurring)?
        .into_iter()
        .filter(|c| c.projects >= 1)
        .filter(|c| seen.as_ref().is_none_or(|v| v.contains(&c.category)))
        .filter_map(|c| {
            let name = tax.get(&c.category)?.name.clone();
            Some(Candidate {
                state: states
                    .get(&c.category)
                    .map_or("candidate", |st| st.as_str()),
                meets: c.projects >= i64::from(promo.min_projects),
                name,
                score: c.projects,
                category: c.category,
            })
        })
        .collect();
    Ok(list)
}

fn to_json(tax: &Taxonomy, list: &[Candidate]) -> Vec<Value> {
    list.iter()
        .map(|c| {
            json!({"taxonomy": tax.id, "category": c.category, "name": c.name,
                   "accepted_projects": c.score, "meets_threshold": c.meets, "state": c.state})
        })
        .collect()
}

/// The work of one call under the store lock.
fn run(
    s: &mut Store,
    tax: &Taxonomy,
    promo: &PromotionSettings,
    input: &PromoteInput,
    exports: &Path,
) -> Result<Value, ToolError> {
    let project = input.project_id.as_deref();
    let mut list = candidates(s, tax, promo, project)?;
    let mut out = json!({"dry_run": input.dry_run, "threshold": promo.min_projects,
                         "require_not_recurring": promo.require_not_recurring, "promoted": []});
    if !input.dry_run {
        let rows: Vec<(String, i64)> = list
            .iter()
            .filter(|c| c.meets && c.state == "candidate")
            .map(|c| (c.category.clone(), c.score))
            .collect();
        if !rows.is_empty() {
            s.promote_categories(&tax.id, &rows)?;
        }
        out["promoted"] = json!(rows.iter().map(|(id, _)| id).collect::<Vec<_>>());
        out["global_export"] = match write_global(s, exports, tax, promo.require_not_recurring) {
            Ok(p) => json!({"path": p.display().to_string()}),
            Err(e) => json!({"error": e.to_string()}),
        };
        list = candidates(s, tax, promo, project)?;
    }
    out["candidates"] = json!(to_json(tax, &list));
    Ok(out)
}

impl Engine {
    pub async fn promote(&self, input: PromoteInput) -> Result<Value, ToolError> {
        if let Some(p) = &input.project_id {
            input::check_project(p)?;
            input::check_not_reserved(p)?;
        }
        let promo = PromotionSettings::load(&self.cfg.home).map_err(ToolError)?;
        if !promo.enabled() {
            return Ok(
                json!({"dry_run": input.dry_run, "threshold": promo.min_projects,
                             "require_not_recurring": promo.require_not_recurring,
                             "candidates": [], "promoted": []}),
            );
        }
        let tax = self.taxonomy()?;
        let exports = self.cfg.exports_dir();
        self.with_store(move |s| run(s, &tax, &promo, &input, &exports))
            .await
    }
}
