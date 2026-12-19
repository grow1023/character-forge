//! Phase 3 contract section 7: the global export and the JSON-LD file of an episode.
mod catutil;
mod common;

use serde_json::{Value, json};

fn instance<'a>(onto: &'a Value, id: &str) -> &'a Value {
    onto["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .expect(id)
}

/// Rule 11: the global export passes onto_check.py and holds no forbidden text; the JSON-LD
/// file of an episode parses and its findings match the store.
#[tokio::test]
async fn the_global_export_and_the_jsonld_file() {
    let home = common::test_home("p3-export");
    let engine = common::engine(&home);
    let a = catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    catutil::accepted_and_gone(&engine, &home, "proj-b", "1228").await;
    let real = catutil::promote(&engine, false).await;
    let path = home.join("exports/ultron-global/ontology.json");
    assert_eq!(
        real["global_export"]["path"],
        json!(path.display().to_string()),
        "{real}"
    );
    let (code, text) = common::onto_check(&path);
    assert_eq!(code, 0, "onto_check failed: {text}");
    let raw = std::fs::read_to_string(&path).unwrap();
    for forbidden in [
        "The fixture names a defect",
        "Correct the defect",
        "Paged reads",
        "proj-a",
        "proj-b",
        "samples",
        "test-agent",
        "Load store rows",
    ] {
        assert!(!raw.contains(forbidden), "global export holds {forbidden}");
    }
    let onto: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(onto["generator"], "ultron-core");
    let cats = onto["instances"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["class"] == "C.Category")
        .count();
    assert_eq!(cats, 40);
    let node = instance(&onto, "category.1228");
    assert_eq!(node["label"], "API / Function Errors");
    assert_eq!(
        (
            node["accepted_projects"].clone(),
            node["promoted"].clone(),
            node["retired"].clone()
        ),
        (json!(2), json!(true), json!(false))
    );
    assert_eq!(
        (node["findings"].clone(), node["aliases"].clone()),
        (json!(2), json!(["CategoryFixtureFlaw"]))
    );
    assert!(
        node["summary"]
            .as_str()
            .unwrap()
            .starts_with("Weaknesses in this category")
    );
    let ep = a["episode_id"].as_str().unwrap();
    let ld_path = home.join(format!("exports/proj-a/episodes/{ep}.jsonld"));
    let ld: Value =
        serde_json::from_str(&std::fs::read_to_string(&ld_path).expect("jsonld file")).unwrap();
    assert_eq!(ld["@type"], "CritiqueEpisode");
    assert_eq!(ld["id"], format!("urn:ultron:critique:{ep}"));
    assert_eq!(
        (ld["project_id"].clone(), ld["domain"].clone()),
        (json!("proj-a"), json!("code"))
    );
    let n: i64 = catutil::count(
        &home,
        &format!("SELECT COUNT(*) FROM findings WHERE episode_id = '{ep}'"),
    );
    let findings = ld["findings"].as_array().unwrap();
    assert_eq!(findings.len() as i64, n);
    assert_eq!(findings[0]["category"], "1228");
    assert_eq!(findings[0]["severity"], "MAJOR");
    assert_eq!(findings[0]["flaw_pattern"], "CategoryFixtureFlaw");
    assert_eq!(findings[0]["resolution"], "accepted");
    assert!(findings[0].get("abstracted_rule").is_none());
    let r = &ld["resolution"];
    assert_eq!(
        (
            r["quality_score_before"].clone(),
            r["quality_score_after"].clone(),
            r["quality_delta"].clone()
        ),
        (json!(70), json!(93), json!(23))
    );
    assert_eq!(
        ld["gemma_os_promotion"],
        json!({"eligible": false, "categories": []})
    );
}
