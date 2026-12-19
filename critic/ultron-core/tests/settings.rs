//! critics.toml and projects.toml (Phase 2 contract section 3) and the critic choice.
mod common;

use std::path::Path;
use std::time::Duration;

use ultron_core::input::{CritiqueInput, StatusInput};
use ultron_core::settings::{CriticSpec, Settings, choose_critic, worker_family};

fn load_with(name: &str, file: &str, text: &str) -> Result<Settings, String> {
    let home = common::test_home(name);
    std::fs::write(home.join(file), text).unwrap();
    Settings::load(&home)
}

#[test]
fn no_file_gives_the_defaults_of_the_contract() {
    let home = common::test_home("settings-none");
    let s = Settings::load(&home).unwrap();
    assert_eq!(s, Settings::defaults());
    assert_eq!(
        (
            s.score,
            s.score_not_independent,
            s.max_loops,
            s.min_delta,
            s.low_delta_streak
        ),
        (88, 88, 3, 3, 2)
    );
    assert_eq!(
        (s.limits.artifact, s.limits.reply, s.limits.request),
        (200_000, 200_000, 260_000)
    );
    assert_eq!(s.low_delta_rule(), "same loop as the limit");
}

#[test]
fn unknown_keys_and_values_out_of_range_are_config_invalid() {
    let bad = [
        "colour = 1\n",
        "[pass]\nscore = 101\n",
        "[pass]\nscore_not_independent = -1\n",
        "[loop]\nmax_loops = 11\n",
        "[loop]\nmin_delta = 101\n",
        "[loop]\nlow_delta_streak = 0\n",
        "[limits]\nmax_reply_bytes = 999\n",
        "[limits]\nmax_request_bytes = 2000001\n",
        "[limits]\nmax_artifact_bytes = 5\n",
        "[loop]\nmax_loop = 3\n",
        "[[critics]]\nfamily = \"claude\"\ncmd = [\"relative/critic.sh\"]\n",
        "[[critics]]\nfamily = \"claude\"\ncmd = [\"/bin/sh\"]\ntimeout_sec = 3601\n",
        "[export_check]\ncmd = [\"/bin/sh\"]\non_fail = \"ignore\"\n",
        "[export_check]\ncmd = [\"python3\"]\n",
        "version = 2\n",
    ];
    for (i, text) in bad.iter().enumerate() {
        let err = load_with(&format!("settings-bad{i}"), "critics.toml", text).unwrap_err();
        assert!(err.starts_with("config_invalid"), "{text}: {err}");
    }
    let ok = load_with(
        "settings-ok",
        "critics.toml",
        "version = 1\n[loop]\nmax_loops = 5\n[pass]\nscore = 90\n",
    )
    .unwrap();
    assert_eq!(
        (ok.max_loops, ok.score, ok.score_not_independent),
        (5, 90, 90)
    );
    assert_eq!(ok.low_delta_rule(), "separate");
}

#[test]
fn a_critics_toml_that_is_a_symbolic_link_is_refused() {
    let home = common::test_home("settings-link");
    let real = home.join("real.toml");
    std::fs::write(&real, "version = 1\n").unwrap();
    std::os::unix::fs::symlink(&real, home.join("critics.toml")).unwrap();
    let err = Settings::load(&home).unwrap_err();
    assert!(
        err.starts_with("config_invalid") && err.contains("symbolic link"),
        "{err}"
    );
    let home2 = common::test_home("settings-dangling");
    std::os::unix::fs::symlink(home2.join("missing.toml"), home2.join("critics.toml")).unwrap();
    assert!(
        Settings::load(&home2)
            .unwrap_err()
            .contains("symbolic link"),
        "a dangling link is not read as absent"
    );
}

#[test]
fn projects_toml_rules() {
    let home = common::test_home("settings-projects");
    let root = home.join("samples").display().to_string();
    let ok = format!(
        "version = 1\n[projects.demo]\nroot = {root:?}\nverify_cmd = [\"/bin/sh\", \"x\"]\nverify_timeout_sec = 5\nverify_runs_project_code = true\n"
    );
    std::fs::write(home.join("projects.toml"), &ok).unwrap();
    let s = Settings::load(&home).unwrap();
    assert_eq!(
        s.projects["demo"].verify.as_ref().unwrap().timeout,
        Duration::from_secs(5)
    );
    let user_home = std::env::var("HOME").unwrap();
    let bad = [
        "[projects.demo]\nroot = \"/\"\n".to_owned(),
        format!("[projects.demo]\nroot = {user_home:?}\n"),
        "[projects.demo]\nroot = \"/Volumes/D:\"\n".to_owned(),
        format!("[projects.demo]\nroot = {root:?}\nverify_cmd = [\"/bin/sh\"]\n"),
        format!(
            "[projects.demo]\nroot = {root:?}\nverify_cmd = [\"sh\", \"x\"]\nverify_timeout_sec = 5\nverify_runs_project_code = true\n"
        ),
        format!("[projects.Bad_Id]\nroot = {root:?}\n"),
        format!("[projects.demo]\nroot = {root:?}\ncommand = \"rm\"\n"),
    ];
    for (i, text) in bad.iter().enumerate() {
        let err = load_with(&format!("settings-pbad{i}"), "projects.toml", text).unwrap_err();
        assert!(err.starts_with("config_invalid"), "{text}: {err}");
    }
}

#[tokio::test]
async fn a_broken_settings_file_stops_the_critique_and_shows_in_status() {
    let home = common::test_home("settings-engine");
    std::fs::write(home.join("critics.toml"), "[pass]\nscore = 300\n").unwrap();
    let engine = common::engine(&home);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let err = engine
        .critique(common::input("settings-test", &path))
        .await
        .unwrap_err();
    assert!(err.0.starts_with("config_invalid"), "{}", err.0);
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert!(
        status["config"]
            .as_str()
            .unwrap()
            .starts_with("config_invalid")
    );
    assert!(
        !status["config"]
            .as_str()
            .unwrap()
            .contains(&home.display().to_string()),
        "no path in the text"
    );
}

#[test]
fn no_tool_input_can_set_a_command() {
    for key in ["verify_cmd", "cmd", "export_check", "critic_cmd"] {
        let v = serde_json::json!({"project_id": "ab", "diff": "x", "prd_intent": "i", "worker_agent": "w", key: ["/bin/sh"]});
        assert!(serde_json::from_value::<CritiqueInput>(v).is_err(), "{key}");
    }
    let schema = serde_json::to_string(&schemars::schema_for!(CritiqueInput)).unwrap();
    assert!(
        !schema.contains("cmd"),
        "no command field in the tool schema"
    );
}

fn spec(family: &str) -> CriticSpec {
    CriticSpec {
        family: family.into(),
        cmd: vec!["/bin/true".into()],
        timeout: Duration::from_secs(1),
    }
}

#[test]
fn worker_family_and_critic_choice() {
    for (agent, fam) in [
        ("Claude-Code", "claude"),
        ("codex", "openai"),
        ("GPT-5", "openai"),
        ("antigravity", "gemini"),
        ("agy", "gemini"),
        ("Gemini CLI", "gemini"),
        ("test-agent", "unknown"),
    ] {
        assert_eq!(worker_family(agent), fam, "{agent}");
    }
    let both = [spec("claude"), spec("gemini")];
    let c = choose_critic(&both, "claude-code").unwrap();
    assert_eq!((c.critic.family.as_str(), c.independent), ("gemini", true));
    let only = [spec("claude")];
    let c = choose_critic(&only, "claude-code").unwrap();
    assert_eq!((c.critic.family.as_str(), c.independent), ("claude", false));
    let c = choose_critic(&both, "test-agent").unwrap();
    assert!(
        !c.independent,
        "an unknown worker family is never independent"
    );
    assert!(choose_critic(&[], "claude").is_none());
}

fn critics_toml(home: &Path, families: &[&str], extra: &str) {
    let cmd = common::toml_cmd(&common::critic_cmd());
    let mut text = format!("version = 1\n{extra}\n");
    for f in families {
        text.push_str(&format!(
            "[[critics]]\nfamily = {f:?}\ncmd = {cmd}\ntimeout_sec = 20\n"
        ));
    }
    std::fs::write(home.join("critics.toml"), text).unwrap();
}

fn claude_input(project: &str, path: &str) -> CritiqueInput {
    CritiqueInput {
        worker_agent: "claude-code".into(),
        ..common::input(project, path)
    }
}

#[tokio::test]
async fn the_critic_of_another_family_is_chosen_and_is_independent() {
    let home = common::test_home("choice-two");
    critics_toml(&home, &["claude", "gemini"], "");
    let engine = common::engine_with(&home, None, 1_000);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine
        .critique(claude_input("choice-test", &path))
        .await
        .unwrap();
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("gemini"), Some(true))
    );
    assert_eq!(out["outcome"], "passed_unverified");
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(status["critics"], serde_json::json!(["claude", "gemini"]));
}

#[tokio::test]
async fn only_the_same_family_is_not_independent() {
    let home = common::test_home("choice-one");
    critics_toml(&home, &["claude"], "");
    let engine = common::engine_with(&home, None, 1_000);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine
        .critique(claude_input("choice-test", &path))
        .await
        .unwrap();
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("claude"), Some(false))
    );
    assert_eq!(out["outcome"], "passed_unverified_not_independent");
    assert!(
        out["next_action"]
            .as_str()
            .unwrap()
            .contains("not independent")
    );
}

#[tokio::test]
async fn score_not_independent_92_does_not_pass_a_score_of_90() {
    let home = common::test_home("choice-score");
    critics_toml(&home, &["claude"], "[pass]\nscore_not_independent = 92\n");
    let engine = common::engine_with(&home, None, 1_000);
    let path = common::sample(&home, "plain.rs", "fn plain() {}\n");
    let out = engine
        .critique(claude_input("choice-test", &path))
        .await
        .unwrap();
    assert_eq!(out["score"], 90);
    assert_eq!(out["state"], "AwaitRefine", "{out}");
    assert_eq!(out["outcome"], "in_progress");
    // The same score passes with an independent critic (pass score 88).
    critics_toml(
        &home,
        &["claude", "gemini"],
        "[pass]\nscore_not_independent = 92\n",
    );
    let out = engine
        .critique(claude_input("choice-test2", &path))
        .await
        .unwrap();
    assert_eq!(out["state"], "Passed", "{out}");
}

#[tokio::test]
async fn no_critic_at_all_is_critic_not_configured() {
    let home = common::test_home("choice-none");
    let engine = common::engine_with(&home, None, 1_000);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine
        .critique(claude_input("choice-test", &path))
        .await
        .unwrap();
    assert_eq!(
        (out["reason"].as_str(), out["outcome"].as_str()),
        (Some("critic_not_configured"), Some("critic_failed"))
    );
}
