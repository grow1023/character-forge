//! The verify run (Phase 2 contract section 4) with fixture projects and fixture scripts.
mod common;

use std::path::Path;
use std::time::Duration;

const PROJECT: &str = "verify-test";

/// A home with projects.toml that registers PROJECT with the given verify command.
fn home_with(name: &str, cmd: &[String], timeout: u32) -> std::path::PathBuf {
    let home = common::test_home(name);
    let root = home.join("samples").display().to_string();
    let text = format!(
        "version = 1\n[projects.{PROJECT}]\nroot = {root:?}\nverify_cmd = {}\nverify_timeout_sec = {timeout}\nverify_runs_project_code = true\n",
        common::toml_cmd(cmd)
    );
    std::fs::write(home.join("projects.toml"), text).unwrap();
    home
}

fn engine(home: &Path) -> ultron_core::engine::Engine {
    common::engine_full(home, Some(common::critic_cmd()), 20_000, None, "gemini")
}

fn claude(path: &str) -> ultron_core::input::CritiqueInput {
    ultron_core::input::CritiqueInput {
        worker_agent: "claude-code".into(),
        ..common::input(PROJECT, path)
    }
}

#[tokio::test]
async fn exit_0_gives_passed_verified() {
    let home = home_with("verify-ok", &common::sh("exit0.sh", &[]), 10);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine(&home).critique(claude(&path)).await.unwrap();
    assert_eq!(
        (out["outcome"].as_str(), out["verify"].as_str()),
        (Some("passed_verified"), Some("passed")),
        "{out}"
    );
    assert_eq!(out["verified_by_exit_code"], true);
    let store = ultron_core::store::Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let v: i64 = store
        .conn()
        .query_row(
            "SELECT verified_by_exit_code FROM loops WHERE state = 'Recorded'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, 1);
    assert_eq!(common::tmp_entries(&home), 0);
}

#[tokio::test]
async fn exit_1_gives_a_system_finding_and_no_pass() {
    let home = home_with("verify-fail", &common::sh("exit1.sh", &[]), 10);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let engine = engine(&home);
    let out = engine.critique(claude(&path)).await.unwrap();
    assert_eq!(
        (out["state"].as_str(), out["verify"].as_str()),
        (Some("AwaitRefine"), Some("failed")),
        "{out}"
    );
    let f = &out["findings"][0];
    assert_eq!(
        f["critique"],
        "The registered verify command ended with exit code 1."
    );
    assert_eq!(
        (
            f["severity"].as_str(),
            f["technique"].as_str(),
            f["flaw_pattern"].as_str()
        ),
        (Some("CRITICAL"), Some("System"), Some("VerifyFailed"))
    );
    // The worker must resolve the System finding like any other CRITICAL finding.
    let mut call = common::follow_up(PROJECT, &path, out["episode_id"].as_str().unwrap(), 0);
    call.worker_agent = "claude-code".into();
    call.resolutions = Some(vec![]);
    assert!(
        engine
            .critique(call)
            .await
            .unwrap_err()
            .0
            .contains("resolutions missing")
    );
}

#[tokio::test]
async fn a_verify_that_sleeps_gives_verify_timeout_and_no_child_stays() {
    let pids = common::test_home("verify-slow-pids");
    let piddir = pids.display().to_string();
    let home = home_with("verify-slow", &common::sh("stay.sh", &[&piddir]), 1);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine(&home).critique(claude(&path)).await.unwrap();
    assert_eq!(out["verify"], "timeout", "{out}");
    assert_eq!(out["findings"][0]["flaw_pattern"], "VerifyTimeout");
    let pid = common::read_pid_file(
        &Path::new(&piddir).join("child.pid"),
        Duration::from_secs(5),
    );
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} of the verify command is alive"
    );
    assert_eq!(
        common::tmp_entries(&home),
        0,
        "the temporary folder is removed"
    );
}

#[tokio::test]
async fn a_cancel_during_the_verify_run_stops_the_group() {
    let piddir_home = common::test_home("verify-cancel-pids");
    let piddir = piddir_home.display().to_string();
    let home = home_with("verify-cancel", &common::sh("stay.sh", &[&piddir]), 60);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let engine = engine(&home);
    let cut =
        tokio::time::timeout(Duration::from_millis(2_500), engine.critique(claude(&path))).await;
    assert!(
        cut.is_err(),
        "the verify run must still be running when it is cut off"
    );
    let pid = common::read_pid_file(&piddir_home.join("child.pid"), Duration::from_secs(5));
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} of the verify command is alive"
    );
    assert_eq!(
        common::tmp_entries(&home),
        0,
        "the temporary folder is removed"
    );
}

#[tokio::test]
async fn a_verify_cmd_with_a_relative_first_part_is_config_invalid() {
    let home = home_with("verify-relative", &["sh".to_owned(), "x".to_owned()], 10);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let err = engine(&home).critique(claude(&path)).await.unwrap_err();
    assert!(err.0.starts_with("config_invalid"), "{}", err.0);
}

#[tokio::test]
async fn an_unregistered_project_is_not_verified() {
    let home = common::test_home("verify-none");
    let path = common::sample(&home, "a.rs", common::FIXED);
    let out = engine(&home).critique(claude(&path)).await.unwrap();
    assert_eq!(
        (out["outcome"].as_str(), out["verify"].as_str()),
        (Some("passed_unverified"), Some("not_registered"))
    );
    assert!(
        out["next_action"]
            .as_str()
            .unwrap()
            .contains("no verify command ran")
    );
}
