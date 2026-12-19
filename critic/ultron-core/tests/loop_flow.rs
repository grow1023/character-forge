//! The full loop: defect, then fixed with resolutions, gives Passed with delta 33 and an
//! export that passes onto_check.py. Also the refusals of the follow-up and of the export.
mod common;

use std::path::Path;

use serde_json::Value;
use ultron_core::artifact::from_diff;
use ultron_core::critic::{Finding, Severity};
use ultron_core::export::{build::kebab, export_project};
use ultron_core::input::{PromoteInput, StatusInput};
use ultron_core::store::{LoopRow, NewEpisode, ResultRecord, Snapshot, Store};

const PROJECT: &str = "loop-test";

async fn defect_then_fixed(home: &Path) -> (Value, Value) {
    let engine = common::engine(home);
    let defect = common::sample(home, "loader.rs", common::DEFECT);
    let first = engine
        .critique(common::input(PROJECT, &defect))
        .await
        .expect("first");
    let ep = first["episode_id"].as_str().unwrap().to_owned();
    let finding = first["findings"][0]["id"].as_i64().unwrap();
    let fixed = common::sample(home, "loader-fixed.rs", common::FIXED);
    let second = engine
        .critique(common::follow_up(PROJECT, &fixed, &ep, finding))
        .await
        .expect("second");
    (first, second)
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn defect_then_fixed_passes_with_delta_33_and_exports() {
    let home = common::test_home("loop-pass");
    let (first, second) = defect_then_fixed(&home).await;
    assert_eq!(first["state"], "AwaitRefine");
    assert_eq!(second["state"], "Passed", "{second}");
    assert_eq!(
        (second["loop"].as_u64(), second["delta"].as_i64()),
        (Some(2), Some(33))
    );
    let path = Path::new(second["export_path"].as_str().expect("export_path"));
    assert_eq!(
        path,
        home.join("exports").join(PROJECT).join("ontology.json")
    );
    let onto = read_json(path);
    assert_eq!(onto["generator"], "ultron-core");
    let (code, text) = common::onto_check(path);
    assert_eq!(code, 0, "onto_check failed: {text}");
    let store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let delta: i64 = store
        .conn()
        .query_row(
            "SELECT delta FROM loops WHERE loop_no = 2 AND state <> 'Critique'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(delta, 33);
}

#[tokio::test]
async fn follow_up_without_a_resolution_is_refused_and_writes_nothing() {
    let home = common::test_home("loop-refuse");
    let engine = common::engine(&home);
    let defect = common::sample(&home, "loader.rs", common::DEFECT);
    let first = engine
        .critique(common::input(PROJECT, &defect))
        .await
        .unwrap();
    let ep = first["episode_id"].as_str().unwrap();
    let mut call = common::follow_up(PROJECT, &defect, ep, 1);
    call.resolutions = Some(vec![]);
    let counts = || {
        let s = Store::open(&home.join("store/ultron.sqlite")).unwrap();
        ["loops", "artifacts", "resolutions", "findings"].map(|t| s.count_rows(t).unwrap())
    };
    let before = counts();
    let err = engine.critique(call).await.expect_err("must refuse");
    assert!(err.0.contains("resolutions missing"), "{}", err.0);
    // A call from another project with a valid resolution reaches the project check.
    let finding = first["findings"][0]["id"].as_i64().unwrap();
    let other = common::follow_up("other-project", &defect, ep, finding);
    let err = engine.critique(other).await.expect_err("must refuse");
    assert_eq!(err.0, "episode_id belongs to another project");
    assert_eq!(counts(), before);
}

#[tokio::test]
async fn export_refuses_a_file_it_did_not_make() {
    let home = common::test_home("loop-foreign");
    let dir = home.join("exports").join(PROJECT);
    std::fs::create_dir_all(&dir).unwrap();
    let foreign = dir.join("ontology.json");
    std::fs::write(&foreign, "{\"name\": \"hand-made\"}\n").unwrap();
    let before = std::fs::read(&foreign).unwrap();
    let path = common::sample(&home, "loader.rs", common::FIXED);
    let out = common::engine(&home)
        .critique(common::input(PROJECT, &path))
        .await
        .unwrap();
    assert_eq!(out["state"], "Passed");
    assert!(
        out["export_error"].as_str().unwrap().contains("refused"),
        "{out}"
    );
    assert!(out.get("export_path").is_none());
    assert_eq!(std::fs::read(&foreign).unwrap(), before);
}

#[tokio::test]
async fn critic_failed_episode_exports_a_valid_file() {
    let home = common::test_home("loop-failed-export");
    let path = common::sample(&home, "loader.rs", common::DEFECT);
    let out = common::engine_with(&home, None, 1_000)
        .critique(common::input(PROJECT, &path))
        .await
        .unwrap();
    assert_eq!(out["state"], "CriticFailed");
    let file = Path::new(out["export_path"].as_str().unwrap());
    let (code, text) = common::onto_check(file);
    assert_eq!(code, 0, "onto_check failed: {text}");
}

#[tokio::test]
async fn three_defect_loops_escalate_at_the_loop_limit() {
    let home = common::test_home("loop-limit");
    let engine = common::engine(&home);
    let defect = common::sample(&home, "loader.rs", common::DEFECT);
    let mut out = engine
        .critique(common::input(PROJECT, &defect))
        .await
        .unwrap();
    for expected_loop in [2, 3] {
        let ep = out["episode_id"].as_str().unwrap().to_owned();
        let finding = out["findings"][0]["id"].as_i64().unwrap();
        out = engine
            .critique(common::follow_up(PROJECT, &defect, &ep, finding))
            .await
            .unwrap();
        assert_eq!(out["loop"], expected_loop);
    }
    assert_eq!(out["state"], "Escalated", "{out}");
    // Phase 2 contract section 5 (issue I-1): the low-delta streak is also complete here.
    assert_eq!(out["reason"], "loop_limit_and_low_delta");
    assert_eq!(out["outcome"], "escalated");
    assert_eq!(out["delta"], 0);
    let file = Path::new(out["export_path"].as_str().unwrap());
    let (code, text) = common::onto_check(file);
    assert_eq!(code, 0, "onto_check failed: {text}");
}

fn finding(pattern: &str) -> Finding {
    Finding {
        severity: Severity::Major,
        technique: "DevilsAdvocate".into(),
        flaw_pattern: pattern.into(),
        critique: "c".into(),
        proposal: "p".into(),
        target: None,
    }
}

/// Records one escalated episode with the given findings directly through the store.
fn record_direct(store: &mut Store, findings: &[Finding]) {
    let artifact = from_diff("diff text").unwrap();
    let row = LoopRow {
        seq: 1,
        loop_no: 1,
        state: "Recorded",
        outcome: Some("Escalated"),
        reason: Some("loop_limit"),
        score: Some(50),
        delta: None,
        critical: 0,
        low_streak: 0,
        techniques: &["DevilsAdvocate".to_owned()],
        path: &["Idle"],
        extra: Default::default(),
    };
    let new_episode = Some(NewEpisode {
        prd_intent: "i",
        worker_agent: "w",
        domain: None,
        rules: None,
    });
    let snapshot_row = LoopRow {
        state: "Critique",
        outcome: None,
        reason: None,
        score: None,
        ..row
    };
    let snap = Snapshot {
        project_id: PROJECT,
        episode_id: "ep-00000000000000aa",
        new_episode,
        artifact: &artifact,
        resolutions: &[],
        row: snapshot_row,
    };
    let saved = store.record_snapshot(&snap).unwrap();
    let result = ResultRecord {
        episode_id: "ep-00000000000000aa",
        artifact_id: saved.artifact_id,
        row: LoopRow { seq: 2, ..row },
        findings,
    };
    store.record_result(&result).unwrap();
}

#[test]
fn case_variants_of_a_pattern_give_one_node_with_an_alias() {
    let home = common::test_home("loop-alias");
    std::fs::create_dir(home.join("store")).unwrap();
    std::fs::create_dir(home.join("exports")).unwrap();
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let names = [
        "UnboundedGraphLoad",
        "UnboundedGRAPHLoad",
        "UnboundedGraphLoads",
    ];
    record_direct(&mut store, &names.map(finding));
    let path = export_project(&store, &home.join("exports"), PROJECT).unwrap();
    let onto = read_json(&path);
    let instances = onto["instances"].as_array().unwrap();
    let flaws: Vec<&Value> = instances
        .iter()
        .filter(|i| i["class"] == "C.FlawPattern")
        .collect();
    assert_eq!(flaws.len(), 2, "a near miss must not merge");
    let canonical = format!("flaw.{}", kebab("UnboundedGraphLoad"));
    let main = flaws
        .iter()
        .find(|f| f["id"] == canonical)
        .expect("canonical node");
    assert_eq!(main["aliases"], serde_json::json!(["UnboundedGRAPHLoad"]));
    let (code, text) = common::onto_check(&path);
    assert_eq!(code, 0, "onto_check failed: {text}");
}

#[tokio::test]
async fn status_counts_and_promote_dry_run() {
    let home = common::test_home("loop-status");
    defect_then_fixed(&home).await;
    let engine = common::engine(&home);
    let status = engine
        .status(StatusInput {
            project_id: Some(PROJECT.into()),
        })
        .await
        .unwrap();
    assert_eq!(status["states"]["Recorded"], 1);
    assert_eq!(status["outcomes"]["Passed"], 1);
    assert_eq!(status["counts"]["findings"], 1);
    assert_eq!(status["counts"]["flaw_patterns"], 1);
    assert!(status["rss_kb"].as_u64().unwrap() > 0);
    assert!(
        status["store_path"]
            .as_str()
            .unwrap()
            .ends_with("store/ultron.sqlite")
    );
    let dry = engine
        .promote(PromoteInput {
            project_id: None,
            dry_run: true,
        })
        .await
        .unwrap();
    // Phase 3: the key is the category (contract section 5); dry_run false is available.
    assert_eq!(dry["candidates"][0]["category"], "1006");
    assert_eq!(dry["candidates"][0]["accepted_projects"], 1);
    let real = engine
        .promote(PromoteInput {
            project_id: None,
            dry_run: false,
        })
        .await
        .unwrap();
    assert_eq!(real["promoted"], serde_json::json!([]));
}
