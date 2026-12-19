//! The request size rule (Phase 2 contract section 6).
mod common;

use ultron_core::artifact::from_diff;
use ultron_core::critic::{Finding, Severity};
use ultron_core::graph::KnownPattern;
use ultron_core::input::CritiqueInput;
use ultron_core::request::{PHASE1_TECHNIQUES, build, fit, technique_text};
use ultron_core::store::{LoopRow, NewEpisode, ResultRecord, Snapshot, Store};

const PROJECT: &str = "size-test";

fn techs() -> Vec<(String, String)> {
    PHASE1_TECHNIQUES
        .iter()
        .map(|t| (t.to_string(), technique_text(t)))
        .collect()
}

fn patterns(n: usize) -> Vec<KnownPattern> {
    (0..n)
        .map(|i| KnownPattern {
            name: format!("FixturePattern{i:03}"),
            seen: 1,
            accepted: 0,
        })
        .collect()
}

#[test]
fn lines_are_removed_from_the_end_and_counted() {
    let artifact = from_diff("fn a() {}").unwrap();
    let known = patterns(50);
    let base = build(&techs(), "intent", &[], &artifact).len();
    let full = build(&techs(), "intent", &known, &artifact).len();
    let max = base + (full - base) / 2;
    let (text, dropped) = fit(&techs(), "intent", &known, &artifact, max).unwrap();
    assert!(
        text.len() <= max && dropped > 0 && dropped < 50,
        "dropped {dropped}"
    );
    assert!(
        text.contains("FixturePattern000:") && !text.contains("FixturePattern049:"),
        "the end goes first"
    );
    assert_eq!(
        fit(&techs(), "intent", &known, &artifact, full).unwrap().1,
        0
    );
    let err = fit(&techs(), "intent", &known, &artifact, base - 1).unwrap_err();
    assert!(err.starts_with("request_too_large"), "{err}");
}

/// Writes one finished loop of PROJECT with 40 distinct patterns.
fn pattern_findings() -> Vec<Finding> {
    patterns(40)
        .into_iter()
        .map(|k| Finding {
            severity: Severity::Minor,
            technique: "DevilsAdvocate".into(),
            flaw_pattern: k.name,
            critique: "c".into(),
            proposal: "p".into(),
            target: None,
        })
        .collect()
}

fn record_patterns(store: &mut Store) {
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
        worker_agent: "w",
        domain: None,
        rules: None,
    });
    let snap = Snapshot {
        project_id: PROJECT,
        episode_id: "ep-00000000000000c1",
        new_episode,
        artifact: &artifact,
        resolutions: &[],
        row,
    };
    let saved = store.record_snapshot(&snap).unwrap();
    let findings = pattern_findings();
    let result = LoopRow {
        seq: 2,
        state: "Recorded",
        outcome: Some("Escalated"),
        ..row
    };
    store
        .record_result(&ResultRecord {
            episode_id: "ep-00000000000000c1",
            artifact_id: saved.artifact_id,
            row: result,
            findings: &findings,
        })
        .unwrap();
}

#[tokio::test]
async fn the_engine_drops_and_records_known_pattern_lines() {
    let home = common::test_home("size-engine");
    let mut store = Store::open(&{
        std::fs::create_dir(home.join("store")).unwrap();
        home.join("store/ultron.sqlite")
    })
    .unwrap();
    record_patterns(&mut store);
    let diff = "ULTRON_FIXTURE_FIXED\nfn a() {}\n";
    let artifact = from_diff(diff).unwrap();
    let base = build(
        &techs(),
        "Load store rows without unbounded memory.",
        &[],
        &artifact,
    )
    .len();
    let max = base + 400;
    std::fs::write(
        home.join("critics.toml"),
        format!("version = 1\n[limits]\nmax_request_bytes = {max}\n"),
    )
    .unwrap();
    let engine = common::engine(&home);
    // Phase 3: a domain outside category_domains keeps the Phase 2 request that base measures.
    let call = CritiqueInput {
        artifact_path: None,
        diff: Some(diff.into()),
        domain: Some("uiux".into()),
        ..common::input(PROJECT, "")
    };
    let out = engine.critique(call).await.unwrap();
    let dropped = out["known_patterns_dropped"].as_u64().unwrap();
    assert!(
        dropped > 0 && dropped < 20,
        "dropped {dropped} of 20 loaded lines: {out}"
    );
    let stored: i64 = store
        .conn()
        .query_row(
            "SELECT known_patterns_dropped FROM loops WHERE outcome_code IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored as u64, dropped);
}

#[tokio::test]
async fn a_request_that_stays_too_large_is_refused_and_writes_nothing() {
    let home = common::test_home("size-refuse");
    std::fs::write(
        home.join("critics.toml"),
        "version = 1\n[limits]\nmax_request_bytes = 2000\n",
    )
    .unwrap();
    let engine = common::engine(&home);
    let call = CritiqueInput {
        artifact_path: None,
        diff: Some("y".repeat(1500)),
        ..common::input(PROJECT, "")
    };
    let err = engine.critique(call).await.unwrap_err();
    assert!(err.0.starts_with("request_too_large"), "{}", err.0);
    let store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    assert_eq!(store.count_rows("loops").unwrap(), 0);
}
