//! One episode, one set of rules (Phase 2 contract section 4b, review F1), the family rule
//! (section 3, review F2), verify_runs_project_code (review F3), store_failed (section 4c,
//! review F4) and the router limits (section 2).
mod common;

use std::path::Path;

use ultron_core::engine::Engine;
use ultron_core::input::{CritiqueInput, StatusInput};
use ultron_core::store::Store;

const PROJECT: &str = "rules-test";
const PLAIN: &str = "fn plain() {}\n";

fn engine(home: &Path) -> Engine {
    common::engine_full(home, Some(common::critic_cmd()), 20_000, None, "gemini")
}

fn claude(path: &str) -> CritiqueInput {
    CritiqueInput {
        worker_agent: "claude-code".into(),
        ..common::input(PROJECT, path)
    }
}

fn next(path: &str, ep: &str) -> CritiqueInput {
    CritiqueInput {
        episode_id: Some(ep.into()),
        resolutions: Some(vec![]),
        ..claude(path)
    }
}

fn critics(home: &Path, text: &str) {
    std::fs::write(home.join("critics.toml"), format!("version = 1\n{text}")).unwrap();
}

#[tokio::test]
async fn a_lower_pass_score_between_calls_does_not_pass_the_open_episode() {
    let home = common::test_home("rules-score");
    critics(&home, "[pass]\nscore = 92\n");
    let engine = engine(&home);
    let plain = common::sample(&home, "plain.rs", PLAIN);
    let first = engine.critique(claude(&plain)).await.unwrap();
    assert_eq!(
        (first["state"].as_str(), first["score"].as_i64()),
        (Some("AwaitRefine"), Some(90)),
        "{first}"
    );
    let ep = first["episode_id"].as_str().unwrap().to_owned();
    critics(&home, "[pass]\nscore = 80\n");
    // Trigger A: the stored score 90 now reaches 80, but a follow-up never passes on it; the
    // critic runs on the artifact of the follow-up (a defect).
    let defect = common::sample(&home, "defect.rs", common::DEFECT);
    let second = engine.critique(next(&defect, &ep)).await.unwrap();
    assert_eq!(
        (second["state"].as_str(), second["score"].as_i64()),
        (Some("AwaitRefine"), Some(60)),
        "{second}"
    );
    assert_eq!(second["findings"][0]["severity"], "CRITICAL");
    assert_eq!(second["rules"], "stored");
    // The stored pass score (92) still applies: a reply of 90 does not pass.
    let finding = second["findings"][0]["id"].as_i64().unwrap();
    let mut third = common::follow_up(PROJECT, &plain, &ep, finding);
    third.worker_agent = "claude-code".into();
    let third = engine.critique(third).await.unwrap();
    assert_eq!(
        (third["state"].as_str(), third["reason"].as_str()),
        (Some("Escalated"), Some("loop_limit")),
        "{third}"
    );
}

#[tokio::test]
async fn another_worker_agent_is_worker_changed_and_writes_nothing() {
    let home = common::test_home("rules-worker");
    let engine = engine(&home);
    let plain = common::sample(&home, "plain.rs", common::DEFECT);
    let first = engine.critique(claude(&plain)).await.unwrap();
    let ep = first["episode_id"].as_str().unwrap();
    let count = || {
        Store::open(&home.join("store/ultron.sqlite"))
            .unwrap()
            .count_rows("loops")
            .unwrap()
    };
    let before = count();
    let mut call = common::follow_up(
        PROJECT,
        &plain,
        ep,
        first["findings"][0]["id"].as_i64().unwrap(),
    );
    call.worker_agent = "codex".into();
    let err = engine.critique(call).await.unwrap_err();
    assert!(err.0.starts_with("worker_changed"), "{}", err.0);
    assert_eq!(count(), before);
}

fn register(home: &Path, script: &str) {
    let root = home.join("samples").display().to_string();
    let cmd = common::toml_cmd(&common::sh(script, &[]));
    let text = format!(
        "version = 1\n[projects.{PROJECT}]\nroot = {root:?}\nverify_cmd = {cmd}\nverify_timeout_sec = 10\nverify_runs_project_code = true\n"
    );
    std::fs::write(home.join("projects.toml"), text).unwrap();
}

#[tokio::test]
async fn a_follow_up_that_would_pass_runs_the_verify_and_the_export_check() {
    let home = common::test_home("rules-followup-checks");
    register(&home, "exit0.sh");
    let check = common::toml_cmd(&common::sh("exit1.sh", &[]));
    critics(
        &home,
        &format!("[export_check]\ncmd = {check}\ntimeout_sec = 10\non_fail = \"escalate\"\n"),
    );
    let engine = engine(&home);
    let defect = common::sample(&home, "defect.rs", common::DEFECT);
    let first = engine.critique(claude(&defect)).await.unwrap();
    assert_eq!(first["verify"], "not_run");
    let fixed = common::sample(&home, "fixed.rs", common::FIXED);
    let mut call = common::follow_up(
        PROJECT,
        &fixed,
        first["episode_id"].as_str().unwrap(),
        first["findings"][0]["id"].as_i64().unwrap(),
    );
    call.worker_agent = "claude-code".into();
    let out = engine.critique(call).await.unwrap();
    assert_eq!(
        (out["verify"].as_str(), out["export_check"].as_str()),
        (Some("passed"), Some("failed")),
        "{out}"
    );
    assert_eq!(
        (out["state"].as_str(), out["reason"].as_str()),
        (Some("Escalated"), Some("export_check_failed"))
    );
}

#[tokio::test]
async fn a_failed_verify_on_a_follow_up_blocks_the_pass() {
    let home = common::test_home("rules-followup-verify");
    register(&home, "exit1.sh");
    let engine = engine(&home);
    let defect = common::sample(&home, "defect.rs", common::DEFECT);
    let first = engine.critique(claude(&defect)).await.unwrap();
    let fixed = common::sample(&home, "fixed.rs", common::FIXED);
    let mut call = common::follow_up(
        PROJECT,
        &fixed,
        first["episode_id"].as_str().unwrap(),
        first["findings"][0]["id"].as_i64().unwrap(),
    );
    call.worker_agent = "claude-code".into();
    let out = engine.critique(call).await.unwrap();
    assert_eq!(
        (out["state"].as_str(), out["verify"].as_str()),
        (Some("AwaitRefine"), Some("failed")),
        "{out}"
    );
    assert_eq!(out["findings"][0]["flaw_pattern"], "VerifyFailed");
}

#[tokio::test]
async fn the_family_rule_of_section_3() {
    use ultron_core::settings::{CriticSpec, choose_critic};
    let spec = |f: &str| CriticSpec {
        family: f.into(),
        cmd: vec!["/bin/true".into()],
        timeout: std::time::Duration::from_secs(1),
    };
    for worker in ["claude-code", "codex", "gemini"] {
        assert!(
            !choose_critic(&[spec("env")], worker).unwrap().independent,
            "env with {worker}"
        );
        assert!(
            !choose_critic(&[spec("anthropic")], worker)
                .unwrap()
                .independent,
            "anthropic with {worker}"
        );
    }
    assert!(
        choose_critic(&[spec("claude")], "gemini")
            .unwrap()
            .independent
    );
    let pick = choose_critic(&[spec("env"), spec("gemini")], "claude-code").unwrap();
    assert_eq!(
        (pick.critic.family.as_str(), pick.independent),
        ("gemini", true),
        "the first independent critic"
    );
}

#[tokio::test]
async fn the_family_rule_through_the_engine() {
    // The environment critic (family env) and a critics.toml family that is not known.
    let home = common::test_home("rules-family");
    let plain = common::sample(&home, "a.rs", common::FIXED);
    let out = common::engine(&home)
        .critique(claude(&plain))
        .await
        .unwrap();
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("env"), Some(false))
    );
    let home2 = common::test_home("rules-family2");
    let cmd = common::toml_cmd(&common::critic_cmd());
    critics(
        &home2,
        &format!("[[critics]]\nfamily = \"anthropic\"\ncmd = {cmd}\n"),
    );
    let plain2 = common::sample(&home2, "a.rs", common::FIXED);
    let out = common::engine_with(&home2, None, 1_000)
        .critique(claude(&plain2))
        .await
        .unwrap();
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("anthropic"), Some(false))
    );
}

#[tokio::test]
async fn verify_cmd_needs_verify_runs_project_code_and_status_lists_the_ids() {
    let home = common::test_home("rules-vrpc");
    let root = home.join("samples").display().to_string();
    let text = format!(
        "[projects.demo]\nroot = {root:?}\nverify_cmd = [\"/bin/sh\"]\nverify_timeout_sec = 5\n"
    );
    std::fs::write(home.join("projects.toml"), &text).unwrap();
    let err = ultron_core::settings::Settings::load(&home).unwrap_err();
    assert!(
        err.starts_with("config_invalid") && err.contains("verify_runs_project_code"),
        "{err}"
    );
    std::fs::write(
        home.join("projects.toml"),
        format!("{text}verify_runs_project_code = false\n"),
    )
    .unwrap();
    assert!(ultron_core::settings::Settings::load(&home).is_err());
    let other = format!("[projects.plain]\nroot = {root:?}\n");
    std::fs::write(
        home.join("projects.toml"),
        format!("{text}verify_runs_project_code = true\n{other}"),
    )
    .unwrap();
    let status = common::engine(&home)
        .status(StatusInput::default())
        .await
        .unwrap();
    assert_eq!(status["verify_projects"], serde_json::json!(["demo"]));
}
