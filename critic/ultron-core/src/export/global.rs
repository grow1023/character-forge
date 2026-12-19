//! The global ontology (Phase 3 contract section 7): ULTRON_HOME/exports/ultron-global/
//! ontology.json, one node for each of the 40 CWE categories with taxonomy text, counts and
//! flags only. It holds no critique text, no proposal text, no artifact path, no project id
//! and no worker text. The write is the guarded write of the project export.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{ExportError, GENERATOR, write_guarded};
use crate::config::ensure_child_dir;
use crate::input::GLOBAL_PROJECT;
use crate::store::{CategoryScore, CategoryState, Store};
use crate::taxonomy::Taxonomy;
use crate::timeutil::{now_ms, utc_date};

/// What the store says about the categories of one taxonomy.
pub struct GlobalData {
    pub scores: Vec<CategoryScore>,
    pub states: BTreeMap<String, CategoryState>,
    pub findings: BTreeMap<String, (i64, Vec<String>)>,
}

pub fn global_path(exports_dir: &Path) -> PathBuf {
    exports_dir.join(GLOBAL_PROJECT).join("ontology.json")
}

pub fn write_global(
    store: &Store,
    exports_dir: &Path,
    tax: &Taxonomy,
    require_not_recurring: bool,
) -> Result<PathBuf, ExportError> {
    let data = GlobalData {
        scores: store
            .category_scores(&tax.id, require_not_recurring)
            .map_err(ExportError::Store)?,
        states: store.category_states(&tax.id).map_err(ExportError::Store)?,
        findings: store
            .category_findings(&tax.id)
            .map_err(ExportError::Store)?,
    };
    let value = ontology(tax, &data);
    ensure_child_dir(exports_dir).map_err(|e| ExportError::Io(e.kind()))?;
    ensure_child_dir(&exports_dir.join(GLOBAL_PROJECT)).map_err(|e| ExportError::Io(e.kind()))?;
    let path = global_path(exports_dir);
    write_guarded(&path, &value)?;
    Ok(path)
}

fn sources(tax: &Taxonomy) -> Value {
    json!({
        "S.taxonomy": {"kind": "doc", "ref": tax.source, "terms": tax.terms, "version": tax.version,
                       "fetched": tax.fetched, "copyright": tax.copyright, "license": tax.license},
        "S.store": {"kind": "data", "ref": "ultron-core append-only store records (counts and validated flaw pattern names only)"},
        "S.contract": {"kind": "doc", "ref": "ULTRON Phase 3 contract, section 7 (global ontology)"}
    })
}

fn schema() -> Value {
    let k = |id: &str, kind: &str| json!({"id": id, "kind": kind, "class": "C.Category", "relation": "R.inTaxonomy", "status": "active", "source": "S.contract"});
    let mut one = k("K.category-one-taxonomy", "max_count");
    one["max"] = json!(1);
    json!({
        "classes": [
            {"id": "C.Taxonomy", "label": "Weakness taxonomy", "status": "active", "source": "S.contract", "aliases": []},
            {"id": "C.Category", "label": "Weakness category", "status": "active", "source": "S.contract", "aliases": []}
        ],
        "relations": [
            {"id": "R.inTaxonomy", "label": "in taxonomy", "domain": "C.Category", "range": "C.Taxonomy", "status": "active", "source": "S.contract"}
        ],
        "constraints": [
            k("K.category-in-taxonomy", "required_relation"),
            one,
            {"id": "K.in-taxonomy-types", "kind": "domain_range", "relation": "R.inTaxonomy", "status": "active", "source": "S.contract"}
        ],
        "identifier_rules": [
            {"id": "I.classes", "applies_to": "classes", "pattern": "C\\.[A-Z][A-Za-z]+", "status": "active", "source": "S.contract"},
            {"id": "I.relations", "applies_to": "relations", "pattern": "R\\.[a-z][A-Za-z]+", "status": "active", "source": "S.contract"},
            {"id": "I.instances", "applies_to": "instances", "pattern": "(taxonomy|category)\\.[a-z0-9\\-]+", "status": "active", "source": "S.contract"}
        ],
        "competency_questions": [
            {"id": "Q1", "question": "Does the export hold a node for each of the 40 categories?", "status": "active", "source": "S.contract",
             "check": {"type": "instance_count_min", "class": "C.Category", "min": 40}},
            {"id": "Q2", "question": "Is every category in its taxonomy?", "status": "active", "source": "S.contract",
             "check": {"type": "all_have", "class": "C.Category", "relation": "R.inTaxonomy"}}
        ]
    })
}

fn nodes(tax: &Taxonomy, d: &GlobalData) -> (Vec<Value>, Vec<Value>) {
    let root = format!("taxonomy.{}", tax.id);
    let mut inst = vec![
        json!({"id": root, "label": format!("taxonomy {}", tax.id), "class": "C.Taxonomy",
                               "status": "active", "source": "S.taxonomy", "version": tax.version}),
    ];
    let mut edges = Vec::new();
    for c in tax.real() {
        let id = format!("category.{}", c.id);
        let score = d
            .scores
            .iter()
            .find(|s| s.category == c.id)
            .map_or(0, |s| s.projects);
        let state = d.states.get(&c.id).copied();
        let (n, aliases) = d.findings.get(&c.id).cloned().unwrap_or_default();
        inst.push(json!({"id": id, "label": c.name, "class": "C.Category", "status": "active", "source": "S.taxonomy",
                         "category_id": c.id, "summary": c.summary, "aliases": aliases, "accepted_projects": score,
                         "promoted": state == Some(CategoryState::Promoted),
                         "retired": state == Some(CategoryState::Retired), "findings": n}));
        edges.push(json!({"rel": "R.inTaxonomy", "from": id, "to": root}));
    }
    (inst, edges)
}

pub fn ontology(tax: &Taxonomy, d: &GlobalData) -> Value {
    let (instances, edges) = nodes(tax, d);
    let promoted = d
        .states
        .values()
        .filter(|s| **s == CategoryState::Promoted)
        .count();
    let version = format!("1.0.{promoted}");
    let mut out = schema();
    let change =
        format!("regenerated by {GENERATOR} from the store: {promoted} promoted categories");
    if let Some(obj) = out.as_object_mut() {
        obj.insert("name".into(), json!(GLOBAL_PROJECT));
        obj.insert("version".into(), json!(version));
        obj.insert("generator".into(), json!(GENERATOR));
        obj.insert("generator_version".into(), json!(crate::VERSION));
        obj.insert("taxonomy".into(), json!(tax.id));
        obj.insert("sources".into(), sources(tax));
        obj.insert("instances".into(), json!(instances));
        obj.insert("edges".into(), json!(edges));
        obj.insert(
            "changelog".into(),
            json!([{"version": version, "date": utc_date(now_ms()), "change": change}]),
        );
    }
    out
}
