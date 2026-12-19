//! Loop settings and reasons of Phase 2 (contract sections 3 and 5): the loop limit, two low
//! deltas with max_loops 5, both in the same loop, and a critic failure.
mod common;

use ultron_core::input::{CritiqueInput, StatusInput};

const PROJECT: &str = "loop2-test";

async fn three_calls(engine: &ultron_core::engine::Engine, path: &str) -> serde_json::Value {
    let mut out = engine.critique(common::input(PROJECT, path)).await.unwrap();
    while out["state"] == "AwaitRefine" {
        let ep = out["episode_id"].as_str().unwrap().to_owned();
        let finding = out["findings"][0]["id"].as_i64().unwrap();
        out = engine
            .critique(common::follow_up(PROJECT, path, &ep, finding))
            .await
            .unwrap();
    }
    out
}

#[tokio::test]
async fn rising_scores_end_at_the_loop_limit_in_three_loops() {
    let home = common::test_home("loop2-limit");
    let counter = home.join("counter.txt").display().to_string();
    let engine = common::engine_with(
        &home,
        Some(common::sh("rising-critic.sh", &[&counter])),
        20_000,
    );
    let path = common::sample(&home, "a.rs", "fn a() {}\n");
    let out = three_calls(&engine, &path).await;
    assert_eq!(
        (out["loop"].as_u64(), out["state"].as_str()),
        (Some(3), Some("Escalated")),
        "{out}"
    );
    assert_eq!(out["reason"], "loop_limit");
    assert_eq!(out["delta"], 20);
    assert_eq!(out["outcome"], "escalated");
}

#[tokio::test]
async fn two_low_deltas_end_an_episode_when_max_loops_is_5() {
    let home = common::test_home("loop2-low");
    std::fs::write(
        home.join("critics.toml"),
        "version = 1\n[loop]\nmax_loops = 5\n",
    )
    .unwrap();
    let engine = common::engine(&home);
    let path = common::sample(&home, "a.rs", common::DEFECT);
    let out = three_calls(&engine, &path).await;
    assert_eq!(
        (out["loop"].as_u64(), out["reason"].as_str()),
        (Some(3), Some("low_delta")),
        "{out}"
    );
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(status["low_delta_rule"], "separate");
}

#[tokio::test]
async fn limit_and_low_deltas_in_the_same_loop_and_the_notice() {
    let home = common::test_home("loop2-both");
    let engine = common::engine(&home);
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(
        status["low_delta_rule"], "same loop as the limit",
        "the default makes the rule unreachable alone"
    );
    let path = common::sample(&home, "a.rs", common::DEFECT);
    let out = three_calls(&engine, &path).await;
    assert_eq!(
        (out["loop"].as_u64(), out["reason"].as_str()),
        (Some(3), Some("loop_limit_and_low_delta")),
        "{out}"
    );
}

#[tokio::test]
async fn a_critic_failure_is_critic_failed() {
    let home = common::test_home("loop2-fail");
    let engine = common::engine(&home);
    let path = common::sample(&home, "a.rs", "ULTRON_FIXTURE_MALFORMED\n");
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .unwrap();
    assert_eq!(
        (out["state"].as_str(), out["outcome"].as_str()),
        (Some("CriticFailed"), Some("critic_failed"))
    );
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(status["outcome_codes"]["critic_failed"], 1);
    assert_eq!(status["projects"], 1);
}

#[tokio::test]
async fn a_critic_reply_with_the_technique_system_is_critic_malformed() {
    let home = common::test_home("loop2-system");
    let engine = common::engine_with(&home, Some(common::sh("system-critic.sh", &[])), 20_000);
    let path = common::sample(&home, "a.rs", "fn a() {}\n");
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .unwrap();
    assert_eq!(out["reason"], "critic_malformed", "{out}");
    // The rule holds even when System is in the list of named techniques.
    let reply = br#"{"score":90,"score_parts":{"prd_alignment":90,"robustness":90,"completeness":90},"findings":[{"severity":"MINOR","technique":"System","flaw_pattern":"FakeSystem","critique":"c","proposal":"p"}]}"#;
    let named = vec!["System".to_owned(), "DevilsAdvocate".to_owned()];
    assert!(ultron_core::critic::parse_reply(reply, &named).is_err());
}

#[tokio::test]
async fn milestone_and_detail_reach_the_request_and_the_selection() {
    let home = common::test_home("loop2-flags");
    let engine = common::engine_full(
        &home,
        Some(common::critic_cmd()),
        20_000,
        Some(common::critics_fixture()),
        "gemini",
    );
    let path = common::sample(&home, "App.tsx", "ULTRON_FIXTURE_FIXED\n");
    let call = CritiqueInput {
        domain: None,
        milestone: Some(true),
        domain_detail: Some("Korean e-commerce checkout".into()),
        ..common::input(PROJECT, &path)
    };
    let out = engine.critique(call).await.unwrap();
    assert_eq!(out["domain"], "uiux");
    assert_eq!(
        out["techniques"],
        serde_json::json!([
            "DevilsAdvocate",
            "SixHats",
            "ReversePrdAudit",
            "DomainExpert"
        ])
    );
    let long = CritiqueInput {
        domain_detail: Some("x".repeat(201)),
        ..common::input(PROJECT, &path)
    };
    assert!(
        engine
            .critique(long)
            .await
            .unwrap_err()
            .0
            .contains("200 characters")
    );
}
