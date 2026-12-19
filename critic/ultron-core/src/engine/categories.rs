//! The taxonomy of an episode (Phase 3 contract sections 3 and 6). At the first call of an
//! episode in a category domain the core stores the taxonomy id, its version, the list (id and
//! name of each entry) and the promoted categories with name, summary and score; each later
//! call uses the stored values and does not read the taxonomy file.
use serde_json::{Value, json};

use super::{Engine, ToolError};
use crate::promotion::PromotionSettings;
use crate::store::{CategoryState, Store, StoreError};
use crate::taxonomy::{EpisodeTaxonomy, OTHER, Recurring, Taxonomy};

/// The promoted categories of the taxonomy with their current score, highest first, then id.
pub fn recurring(
    s: &Store,
    tax: &Taxonomy,
    require_not_recurring: bool,
) -> Result<Vec<Recurring>, StoreError> {
    let scores = s.category_scores(&tax.id, require_not_recurring)?;
    let mut list: Vec<(String, i64)> = s
        .category_states(&tax.id)?
        .into_iter()
        .filter(|(id, st)| *st == CategoryState::Promoted && id != OTHER && tax.get(id).is_some())
        .map(|(id, _)| {
            let n = scores
                .iter()
                .find(|c| c.category == id)
                .map_or(0, |c| c.projects);
            (id, n)
        })
        .collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(list
        .into_iter()
        .filter_map(|(id, projects)| {
            let c = tax.get(&id)?;
            Some(Recurring {
                name: c.name.clone(),
                summary: c.summary.clone(),
                id,
                projects,
            })
        })
        .collect())
}

impl Engine {
    /// The key promotion of ultron_status (Phase 3 contract section 2).
    pub(super) async fn promotion_status(&self) -> Value {
        let promo = match PromotionSettings::load(&self.cfg.home) {
            Ok(p) => p,
            Err(e) => return json!({"error": e}),
        };
        let mut out = json!({"category_domains": promo.category_domains, "min_projects": promo.min_projects,
                             "require_not_recurring": promo.require_not_recurring});
        let tax = match self.taxonomy() {
            Ok(t) => t,
            Err(e) => {
                out["error"] = json!(e.0);
                return out;
            }
        };
        let id = tax.id.clone();
        let states = self.with_store(move |s| Ok(s.category_states(&id)?)).await;
        let promoted = states.map(|m| {
            m.values()
                .filter(|s| **s == CategoryState::Promoted)
                .count()
        });
        out["taxonomy"] = json!(tax.id);
        out["version"] = json!(tax.version);
        out["promoted"] = json!(promoted.ok());
        out
    }

    pub(super) fn taxonomy(&self) -> Result<Taxonomy, ToolError> {
        Taxonomy::load(self.cfg.critics_dir.as_deref()).map_err(ToolError)
    }

    /// The categories of a new episode: None outside category_domains.
    pub(super) async fn new_categories(
        &self,
        promo: &PromotionSettings,
        domain: Option<&str>,
    ) -> Result<Option<EpisodeTaxonomy>, ToolError> {
        if !promo.categories_on(domain) {
            return Ok(None);
        }
        let tax = self.taxonomy()?;
        let rnr = promo.require_not_recurring;
        let (tax, list) = self
            .with_store(move |s| {
                let list = recurring(s, &tax, rnr)?;
                Ok((tax, list))
            })
            .await?;
        Ok(Some(EpisodeTaxonomy::new(&tax, list)))
    }
}
