//! Builds the ontology file in the ontology-harness format (REFERENCE.md, "Ontology format").
//! Constraints and competency questions are added only for classes with live instances,
//! because onto_check.py fails a check that cannot fail (vacuous_check).
use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::data::ExportData;
use crate::timeutil::{now_ms, utc_date};

pub const GENERATOR: &str = "ultron-core";

const CLASSES: [(&str, &str); 8] = [
    ("C.Project", "Project"),
    ("C.Artifact", "Artifact"),
    ("C.Technique", "Critique technique"),
    ("C.Episode", "Critique episode"),
    ("C.Finding", "Finding"),
    ("C.FlawPattern", "Flaw pattern"),
    ("C.Resolution", "Resolution"),
    ("C.Rule", "Promoted rule"),
];

const RELATIONS: [(&str, &str, &str, &str); 7] = [
    ("R.inProject", "in project", "C.Episode", "C.Project"),
    ("R.targets", "targets artifact", "C.Episode", "C.Artifact"),
    ("R.applied", "applied technique", "C.Episode", "C.Technique"),
    ("R.found", "found finding", "C.Episode", "C.Finding"),
    (
        "R.instanceOf",
        "instance of flaw pattern",
        "C.Finding",
        "C.FlawPattern",
    ),
    ("R.resolvedBy", "resolved by", "C.Finding", "C.Resolution"),
    (
        "R.promotedTo",
        "promoted to rule",
        "C.FlawPattern",
        "C.Rule",
    ),
];

/// PascalCase to kebab case: UnboundedGraphLoad -> unbounded-graph-load.
pub fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

fn instance(id: String, label: String, class: &str, source: &str, extra: Value) -> Value {
    let mut v =
        json!({"id": id, "label": label, "class": class, "status": "active", "source": source});
    if let (Some(obj), Value::Object(more)) = (v.as_object_mut(), extra) {
        obj.extend(more);
    }
    v
}

fn edge(rel: &str, from: &str, to: &str) -> Value {
    json!({"rel": rel, "from": from, "to": to})
}

fn sources() -> Value {
    json!({
        "S.prd7": {"kind": "doc", "ref": "ULTRON PRD v2.0.0, section 7 (classes and relations of the export)"},
        "S.store": {"kind": "data", "ref": "ultron-core append-only store records"},
        "S.critique": {"kind": "data", "origin": "critique", "ref": "critic replies recorded by ultron-core; not an expert source"},
        "S.worker": {"kind": "data", "origin": "worker", "ref": "resolutions given by the worker agent"}
    })
}

fn schema_parts() -> (Vec<Value>, Vec<Value>) {
    let classes = CLASSES
        .iter()
        .map(|(id, label)| json!({"id": id, "label": label, "status": "active", "source": "S.prd7", "aliases": []}))
        .collect();
    let relations = RELATIONS
        .iter()
        .map(|(id, label, d, r)| json!({"id": id, "label": label, "domain": d, "range": r, "status": "active", "source": "S.prd7"}))
        .collect();
    (classes, relations)
}

fn identifier_rules() -> Value {
    json!([
        {"id": "I.classes", "applies_to": "classes", "pattern": "C\\.[A-Z][A-Za-z]+", "status": "active", "source": "S.prd7"},
        {"id": "I.relations", "applies_to": "relations", "pattern": "R\\.[a-z][A-Za-z]+", "status": "active", "source": "S.prd7"},
        {"id": "I.instances", "applies_to": "instances",
         "pattern": "(project|artifact|technique|episode|finding|flaw|resolution|rule)\\.[a-z0-9\\-]+",
         "status": "active", "source": "S.prd7"}
    ])
}

fn checks(d: &ExportData) -> (Vec<Value>, Vec<Value>) {
    let k = |id: &str, class: &str, rel: &str| json!({"id": id, "kind": "required_relation", "class": class, "relation": rel, "status": "active", "source": "S.prd7"});
    let mut constraints = vec![
        k("K.episode-in-project", "C.Episode", "R.inProject"),
        k("K.episode-targets", "C.Episode", "R.targets"),
        json!({"id": "K.episode-one-project", "kind": "max_count", "class": "C.Episode", "relation": "R.inProject",
               "max": 1, "status": "active", "source": "S.prd7"}),
    ];
    for (id, ..) in RELATIONS {
        let kid = format!("K.{}-types", kebab(&id[2..]));
        constraints.push(json!({"id": kid, "kind": "domain_range", "relation": id, "status": "active", "source": "S.prd7"}));
    }
    let q = |id: &str, text: &str, check: Value| json!({"id": id, "question": text, "check": check, "status": "active", "source": "S.prd7"});
    let mut questions = vec![
        q(
            "Q1",
            "Is at least one critique episode recorded?",
            json!({"type": "instance_count_min", "class": "C.Episode", "min": 1}),
        ),
        q(
            "Q2",
            "Does every episode belong to a project?",
            json!({"type": "all_have", "class": "C.Episode", "relation": "R.inProject"}),
        ),
    ];
    if !d.findings.is_empty() {
        constraints.push(k("K.finding-has-pattern", "C.Finding", "R.instanceOf"));
        questions.push(q(
            "Q3",
            "Is every finding an instance of a flaw pattern?",
            json!({"type": "all_have", "class": "C.Finding", "relation": "R.instanceOf"}),
        ));
    }
    (constraints, questions)
}

fn episode_nodes(d: &ExportData, inst: &mut Vec<Value>, edges: &mut Vec<Value>) {
    let project = format!("project.{}", d.project_id);
    let label = format!("project {}", d.project_id);
    inst.push(instance(
        project.clone(),
        label,
        "C.Project",
        "S.store",
        json!({}),
    ));
    for e in &d.episodes {
        let id = format!("episode.{}", e.id);
        let extra = json!({"state": e.state, "outcome": e.outcome, "reason": e.reason,
                           "worker_agent": e.worker_agent, "domain": e.domain,
                           "verified_by_exit_code": e.verified, "outcome_code": e.outcome_code});
        inst.push(instance(
            id.clone(),
            format!("episode {}", e.id),
            "C.Episode",
            "S.store",
            extra,
        ));
        edges.push(edge("R.inProject", &id, &project));
    }
    artifact_nodes(d, inst, edges);
    dedup_edges(edges);
}

fn artifact_nodes(d: &ExportData, inst: &mut Vec<Value>, edges: &mut Vec<Value>) {
    let mut techniques = BTreeSet::new();
    for a in &d.artifacts {
        let id = format!("artifact.{}", a.id);
        let label = format!(
            "artifact {} ({})",
            a.id,
            a.path.as_deref().unwrap_or("diff")
        );
        let extra = json!({"kind": a.kind, "path": a.path, "sha256": a.sha256, "bytes": a.bytes});
        inst.push(instance(id.clone(), label, "C.Artifact", "S.store", extra));
        let ep = format!("episode.{}", a.episode_id);
        edges.push(edge("R.targets", &ep, &id));
        let used: Vec<String> = serde_json::from_str(&a.techniques).unwrap_or_default();
        for t in used {
            edges.push(edge(
                "R.applied",
                &ep,
                &format!("technique.{}", t.to_ascii_lowercase()),
            ));
            techniques.insert(t);
        }
    }
    for t in techniques {
        let id = format!("technique.{}", t.to_ascii_lowercase());
        inst.push(instance(
            id,
            format!("technique {t}"),
            "C.Technique",
            "S.store",
            json!({}),
        ));
    }
}

fn finding_nodes(d: &ExportData, inst: &mut Vec<Value>, edges: &mut Vec<Value>) {
    for p in &d.patterns {
        // No rule text: the stored rule may come from a critic reply of another project.
        let extra = json!({"aliases": p.aliases, "name": p.name});
        inst.push(instance(
            format!("flaw.{}", kebab(&p.name)),
            format!("flaw pattern {}", p.name),
            "C.FlawPattern",
            "S.critique",
            extra,
        ));
    }
    for f in &d.findings {
        let id = format!("finding.{}", f.id);
        let extra = json!({"severity": f.severity, "technique": f.technique, "critique": f.critique,
                           "proposal": f.proposal, "target": f.target});
        inst.push(instance(
            id.clone(),
            format!("finding {}: {} {}", f.id, f.severity, f.pattern),
            "C.Finding",
            "S.critique",
            extra,
        ));
        edges.push(edge("R.found", &format!("episode.{}", f.episode_id), &id));
        edges.push(edge(
            "R.instanceOf",
            &id,
            &format!("flaw.{}", kebab(&f.pattern)),
        ));
    }
    for r in &d.resolutions {
        let id = format!("resolution.{}", r.id);
        let extra = json!({"decision": r.decision, "reason": r.reason});
        inst.push(instance(
            id.clone(),
            format!("resolution {}: {}", r.id, r.decision),
            "C.Resolution",
            "S.worker",
            extra,
        ));
        edges.push(edge(
            "R.resolvedBy",
            &format!("finding.{}", r.finding_id),
            &id,
        ));
    }
}

fn dedup_edges(edges: &mut Vec<Value>) {
    let mut seen = BTreeSet::new();
    edges.retain(|e| seen.insert(e.to_string()));
}

pub fn ontology(d: &ExportData) -> Value {
    let (classes, relations) = schema_parts();
    let (constraints, questions) = checks(d);
    let (mut inst, mut edges) = (Vec::new(), Vec::new());
    episode_nodes(d, &mut inst, &mut edges);
    finding_nodes(d, &mut inst, &mut edges);
    let version = format!("1.0.{}", d.episodes.len());
    let mut change = format!(
        "regenerated by {GENERATOR} from the store: {} episodes",
        d.episodes.len()
    );
    if d.truncated {
        change.push_str("; row limit reached, export is partial");
    }
    json!({
        "name": format!("ultron-{}", d.project_id),
        "version": version,
        "generator": GENERATOR,
        "generator_version": crate::VERSION,
        "sources": sources(),
        "classes": classes,
        "relations": relations,
        "constraints": constraints,
        "identifier_rules": identifier_rules(),
        "instances": inst,
        "edges": edges,
        "competency_questions": questions,
        "changelog": [{"version": version, "date": utc_date(now_ms()), "change": change}]
    })
}
