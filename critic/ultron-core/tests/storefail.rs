//! Store safety (Phase 2 contract section 4c, review F4), router limits (section 2) and an
//! episode that started before the stored rules (review F1, older stores).
mod common;

use ultron_core::artifact::from_diff;
use ultron_core::critic::{Finding, Severity};
use ultron_core::router::RouterMode;
use ultron_core::store::{LoopRow, NewEpisode, ResultRecord, Snapshot, Store, StoreError};

fn snapshot_of(project: &str, episode: &str, store: &mut Store) -> Result<i64, StoreError> {
    let artifact = from_diff("x").unwrap();
    let techniques = ["DevilsAdvocate".to_owned()];
    let row = LoopRow {
        seq: 1,
        loop_no: 1,
        state: "Critique",
        techniques: &techniques,
        path: &["Idle"],
        ..LoopRow::default()
    };
    let new_episode = Some(NewEpisode {
        prd_intent: "i",
        worker_agent: "claude-code",
        domain: None,
        rules: None,
    });
    let snap = Snapshot {
        project_id: project,
        episode_id: episode,
        new_episode,
        artifact: &artifact,
        resolutions: &[],
        row,
    };
    store.record_snapshot(&snap).map(|s| s.artifact_id)
}

#[test]
fn a_failed_rollback_marks_the_store_failed_and_refuses_each_later_write() {
    let home = common::test_home("storefail");
    std::fs::create_dir(home.join("store")).unwrap();
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    // The closure releases the savepoint of precheck, so the rollback that follows fails.
    let out = store.precheck(|s| s.conn().execute_batch("RELEASE ultron_precheck"));
    let err = out.unwrap_err();
    assert!(matches!(err, StoreError::Failed), "{err}");
    assert!(store.is_failed());
    let next = snapshot_of("fail-test", "ep-00000000000000f1", &mut store).unwrap_err();
    assert!(next.to_string().starts_with("store_failed"), "{next}");
    assert!(
        store
            .precheck(|_| ())
            .unwrap_err()
            .to_string()
            .starts_with("store_failed")
    );
}

#[test]
fn a_working_store_is_not_marked_failed() {
    let home = common::test_home("storefail-ok");
    std::fs::create_dir(home.join("store")).unwrap();
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    store
        .precheck(|s| snapshot_of("ok-test", "ep-00000000000000f2", s).unwrap())
        .unwrap();
    assert!(!store.is_failed());
    assert_eq!(
        store.count_rows("loops").unwrap(),
        0,
        "the precheck rows are rolled back"
    );
    snapshot_of("ok-test", "ep-00000000000000f3", &mut store).unwrap();
    assert_eq!(store.count_rows("loops").unwrap(), 1);
}

#[test]
fn router_limits_of_section_2() {
    let cases = [
        ("min_techniques = 2", "min_techniques = 1"),
        ("max_techniques = 4", "max_techniques = 5"),
        ("always = [\"DevilsAdvocate\"]", "always = []"),
        ("always = [\"DevilsAdvocate\"]", "always = [\"PreMortem\"]"),
    ];
    for (i, (from, to)) in cases.iter().enumerate() {
        let dir = common::unique(&format!("router-limit{i}"));
        common::copy_tree(&common::critics_fixture(), &dir);
        let text = std::fs::read_to_string(dir.join("router.toml")).unwrap();
        assert!(text.contains(from));
        std::fs::write(dir.join("router.toml"), text.replacen(from, to, 1)).unwrap();
        let err = RouterMode::load(Some(&dir)).unwrap_err();
        assert!(err.starts_with("router_invalid"), "{to}: {err}");
    }
}

/// An episode of an older store: no stored rules, the newest row AwaitRefine with one
/// CRITICAL finding.
fn legacy_episode(home: &std::path::Path) -> (String, i64) {
    legacy_with(home, 60, 1)
}

/// The same with a chosen score and CRITICAL count of the stored loop.
fn legacy_with(home: &std::path::Path, score: u8, critical: u32) -> (String, i64) {
    std::fs::create_dir(home.join("store")).unwrap();
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let ep = "ep-00000000000000e1";
    let artifact_id = snapshot_of("legacy-test", ep, &mut store).unwrap();
    let finding = Finding {
        severity: Severity::Critical,
        technique: "DevilsAdvocate".into(),
        flaw_pattern: "LegacyFlaw".into(),
        critique: "c".into(),
        proposal: "p".into(),
        target: None,
    };
    let techniques = ["DevilsAdvocate".to_owned()];
    let row = LoopRow {
        seq: 2,
        loop_no: 1,
        state: "AwaitRefine",
        score: Some(score),
        critical,
        techniques: &techniques,
        path: &["Idle"],
        ..LoopRow::default()
    };
    let saved = store
        .record_result(&ResultRecord {
            episode_id: ep,
            artifact_id,
            row,
            findings: &[finding],
        })
        .unwrap();
    (ep.to_owned(), saved.finding_ids[0])
}

#[tokio::test]
async fn an_episode_with_no_stored_rules_continues_on_the_current_settings() {
    let home = common::test_home("legacy");
    let (ep, finding) = legacy_episode(&home);
    let engine = common::engine_full(&home, Some(common::critic_cmd()), 20_000, None, "gemini");
    let fixed = common::sample(&home, "fixed.rs", common::FIXED);
    let mut call = common::follow_up("legacy-test", &fixed, &ep, finding);
    call.worker_agent = "claude-code".into();
    let out = engine.critique(call).await.unwrap();
    assert_eq!(out["rules"], "legacy_current_settings", "{out}");
    assert_eq!(
        (out["state"].as_str(), out["delta"].as_i64()),
        (Some("Passed"), Some(33))
    );
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("gemini"), Some(true))
    );
}

/// Trigger A on an episode with no stored rules: the stored score 90 with no CRITICAL would
/// pass at 88, but a follow-up never passes on a stored score: the critic runs on the
/// artifact of the follow-up (a defect).
#[tokio::test]
async fn a_follow_up_never_passes_on_a_stored_score() {
    let home = common::test_home("legacy-stored-score");
    let (ep, finding) = legacy_with(&home, 90, 0);
    let engine = common::engine_full(&home, Some(common::critic_cmd()), 20_000, None, "gemini");
    let defect = common::sample(&home, "defect.rs", common::DEFECT);
    let mut call = common::follow_up("legacy-test", &defect, &ep, finding);
    call.worker_agent = "claude-code".into();
    let out = engine.critique(call).await.unwrap();
    assert_eq!(
        (out["state"].as_str(), out["score"].as_i64()),
        (Some("AwaitRefine"), Some(60)),
        "{out}"
    );
    assert_eq!(out["loop"], 2);
}
