//! The category taxonomy (Phase 3 contract section 1): data in
//! ULTRON_CRITICS_DIR/taxonomy/cwe-699.json, read with the checks of trusted::read_below, or
//! the built-in copy of ultron-critics/taxonomy/cwe-699.json when ULTRON_CRITICS_DIR is not set
//! (the same rule as router.toml and the technique files). The key of a category in the store
//! is its id, never its name. A file that breaks a rule gives config_invalid.
use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::trusted::{self, MAX_TRUSTED_BYTES};

pub const OTHER: &str = "other";
pub const DIR: &str = "taxonomy";
pub const FILE: &str = "cwe-699.json";
const ENTRIES: usize = 41;
const BUILTIN: &str = include_str!("../../ultron-critics/taxonomy/cwe-699.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub summary: String,
}

/// The fields of section 1. Other fields of the file (view, version_note) are allowed.
#[derive(Debug, Clone, Deserialize)]
struct RawTaxonomy {
    taxonomy: String,
    version: String,
    source: String,
    terms: String,
    fetched: String,
    copyright: String,
    license: String,
    categories: Vec<Category>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taxonomy {
    pub id: String,
    pub version: String,
    pub source: String,
    pub terms: String,
    pub fetched: String,
    pub copyright: String,
    pub license: String,
    /// 41 entries in file order; the last one is "other".
    pub categories: Vec<Category>,
}

fn invalid(why: impl std::fmt::Display) -> String {
    format!("config_invalid: {DIR}/{FILE}: {why}")
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

impl Taxonomy {
    /// The file of ULTRON_CRITICS_DIR, or the built-in copy.
    pub fn load(critics_dir: Option<&Path>) -> Result<Self, String> {
        match critics_dir {
            None => Self::parse(BUILTIN),
            Some(dir) => {
                let text =
                    trusted::read_below(dir, DIR, FILE, MAX_TRUSTED_BYTES).map_err(invalid)?;
                Self::parse(&text)
            }
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawTaxonomy = serde_json::from_str(text).map_err(invalid)?;
        check(&raw)?;
        Ok(Self {
            id: raw.taxonomy,
            version: raw.version,
            source: raw.source,
            terms: raw.terms,
            fetched: raw.fetched,
            copyright: raw.copyright,
            license: raw.license,
            categories: raw.categories,
        })
    }

    pub fn get(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    /// The 40 categories without "other".
    pub fn real(&self) -> impl Iterator<Item = &Category> {
        self.categories.iter().filter(|c| c.id != OTHER)
    }
}

/// Text rules of section 1 (review findings 3 and second review 1). The values that go into
/// a request (taxonomy, version, id, name, summary) hold only printable ASCII, U+0020 to
/// U+007E; copyright and license hold no control character.
fn check_text(raw: &RawTaxonomy) -> Result<(), String> {
    check_head(&raw.taxonomy, &raw.version).map_err(invalid)?;
    let other = [
        &raw.source,
        &raw.terms,
        &raw.fetched,
        &raw.copyright,
        &raw.license,
    ];
    if other.iter().any(|t| t.chars().any(char::is_control)) {
        return Err(invalid("a text field holds a control character"));
    }
    for c in &raw.categories {
        entry_problem(&c.id, &c.name, &c.summary).map_err(invalid)?;
    }
    Ok(())
}

/// Only U+0020 to U+007E.
pub fn printable_ascii(text: &str) -> bool {
    text.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

fn check_head(taxonomy: &str, version: &str) -> Result<(), String> {
    let tax_ok = (1..=32).contains(&taxonomy.len())
        && taxonomy
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !tax_ok {
        return Err("taxonomy must match ^[a-z0-9-]{1,32}$".into());
    }
    if version.len() > 40 || !printable_ascii(version) {
        return Err("version must be at most 40 printable ASCII characters".into());
    }
    Ok(())
}

/// The rules of one entry: the id is 1 to 6 digits or "other"; the name (80 at most) and the
/// summary (1200 at most) hold only printable ASCII.
fn entry_problem(id: &str, name: &str, summary: &str) -> Result<(), String> {
    let digits = (1..=6).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
    if !digits && id != OTHER {
        return Err("an id must be 1 to 6 digits or \"other\"".into());
    }
    if name.len() > 80 || !printable_ascii(name) {
        return Err(format!(
            "the name of {id} must be at most 80 printable ASCII characters"
        ));
    }
    if summary.len() > 1200 || !printable_ascii(summary) {
        return Err(format!(
            "the summary of {id} must be at most 1200 printable ASCII characters"
        ));
    }
    Ok(())
}

fn check(raw: &RawTaxonomy) -> Result<(), String> {
    check_text(raw)?;
    if blank(&raw.taxonomy) || blank(&raw.version) {
        return Err(invalid("taxonomy and version must not be empty"));
    }
    if blank(&raw.copyright) || blank(&raw.license) {
        return Err(invalid("copyright and license must not be empty"));
    }
    let list = &raw.categories;
    if list.len() != ENTRIES {
        return Err(invalid(format!(
            "it must have {ENTRIES} entries, not {}",
            list.len()
        )));
    }
    let mut seen = HashSet::new();
    if let Some(c) = list.iter().find(|c| !seen.insert(c.id.as_str())) {
        return Err(invalid(format!("the id {} is used twice", c.id)));
    }
    if list.last().map(|c| c.id.as_str()) != Some(OTHER) {
        return Err(invalid("the last id must be \"other\""));
    }
    let bad = list[..ENTRIES - 1]
        .iter()
        .find(|c| blank(&c.id) || blank(&c.name) || blank(&c.summary));
    if let Some(c) = bad {
        return Err(invalid(format!(
            "the entry {} needs an id, a name and a summary",
            c.id
        )));
    }
    Ok(())
}

/// One entry of the stored list of an episode: id and name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
}

/// A promoted category as stored at the first call of an episode (contract section 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurring {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub projects: i64,
}

/// The taxonomy of an episode as stored in its rules (contract sections 3 and 6): each later
/// call builds the category parts and checks the reply from these values, never from the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeTaxonomy {
    pub taxonomy: String,
    pub version: String,
    pub entries: Vec<Entry>,
    pub recurring: Vec<Recurring>,
}

impl EpisodeTaxonomy {
    pub fn new(tax: &Taxonomy, recurring: Vec<Recurring>) -> Self {
        Self {
            taxonomy: tax.id.clone(),
            version: tax.version.clone(),
            entries: tax
                .categories
                .iter()
                .map(|c| Entry {
                    id: c.id.clone(),
                    name: c.name.clone(),
                })
                .collect(),
            recurring,
        }
    }

    /// The id that a reply value names: the id itself, or one whole line "<id>: <name>" of
    /// the stored list. None for each other value.
    pub fn category_id(&self, value: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| value == e.id || value == format!("{}: {}", e.id, e.name))
            .map(|e| e.id.as_str())
    }

    /// The text rules of section 1 on stored values (contract section 3, second review 2):
    /// stored rules are data in the store, so they are checked again before they go into a
    /// request.
    pub fn check(&self) -> Result<(), String> {
        check_head(&self.taxonomy, &self.version)?;
        for e in &self.entries {
            entry_problem(&e.id, &e.name, "")?;
        }
        for r in &self.recurring {
            entry_problem(&r.id, &r.name, &r.summary)?;
        }
        Ok(())
    }

    /// The ids of the part RECURRING CATEGORIES (empty when the part is absent).
    pub fn recurring_ids(&self) -> Vec<String> {
        self.recurring.iter().map(|r| r.id.clone()).collect()
    }
}
