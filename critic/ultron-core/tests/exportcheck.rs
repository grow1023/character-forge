//! The export check (Phase 2 contract section 3): not configured, passed, failed with
//! report, failed with escalate, a child that stays alive, and a cancel.
mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use ultron_core::input::StatusInput;

const PROJECT: &str = "check-test";

fn home_with(name: &str, check: Option<(Vec<String>, u32, &str)>) -> PathBuf {
    let home = common::test_home(name);
    if let Some((cmd, timeout, on_fail)) = check {
        let text = format!(
            "version = 1\n[export_check]\ncmd = {}\ntimeout_sec = {timeout}\non_fail = {on_fail:?}\n",
            common::toml_cmd(&cmd)
        );
        std::fs::write(home.join("critics.toml"), text).unwrap();
    }
    home
}

async fn fixed_call(home: &Path) -> (ultron_core::engine::Engine, serde_json::Value) {
    let engine = common::engine(home);
    let path = common::sample(home, "a.rs", common::FIXED);
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .unwrap();
    (engine, out)
}

/// No temporary check image stays in the export folder of the project.
fn no_images(home: &Path) {
    let dir = home.join("exports").join(PROJECT);
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".ontology.check")
        })
        .collect();
    assert!(left.is_empty(), "check images left: {left:?}");
}

#[tokio::test]
async fn not_configured() {
    let home = home_with("check-none", None);
    let (_, out) = fixed_call(&home).await;
    assert_eq!(
        (out["state"].as_str(), out["export_check"].as_str()),
        (Some("Passed"), Some("not_configured"))
    );
}

#[tokio::test]
async fn passed() {
    let home = home_with(
        "check-pass",
        Some((common::sh("exit0.sh", &[]), 10, "report")),
    );
    let (engine, out) = fixed_call(&home).await;
    assert_eq!(
        (out["state"].as_str(), out["export_check"].as_str()),
        (Some("Passed"), Some("passed")),
        "{out}"
    );
    no_images(&home);
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(status["export_check_failed"], 0);
}

#[tokio::test]
async fn the_real_onto_check_passes_the_export_image() {
    let cmd = vec![
        "/usr/bin/env".to_owned(),
        "python3".to_owned(),
        "-I".to_owned(),
        common::ONTO_CHECK.to_owned(),
    ];
    let home = home_with("check-real", Some((cmd, 30, "escalate")));
    let (_, out) = fixed_call(&home).await;
    assert_eq!(
        (out["state"].as_str(), out["export_check"].as_str()),
        (Some("Passed"), Some("passed")),
        "{out}"
    );
    no_images(&home);
}

#[tokio::test]
async fn failed_with_report_keeps_the_verdict() {
    let home = home_with(
        "check-report",
        Some((common::sh("exit1.sh", &[]), 10, "report")),
    );
    let (engine, out) = fixed_call(&home).await;
    assert_eq!(
        (out["state"].as_str(), out["export_check"].as_str()),
        (Some("Passed"), Some("failed")),
        "{out}"
    );
    let status = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(status["export_check_failed"], 1);
    no_images(&home);
}

#[tokio::test]
async fn failed_with_escalate_ends_as_escalated() {
    let home = home_with(
        "check-escalate",
        Some((common::sh("exit1.sh", &[]), 10, "escalate")),
    );
    let (_, out) = fixed_call(&home).await;
    assert_eq!(
        (out["state"].as_str(), out["reason"].as_str()),
        (Some("Escalated"), Some("export_check_failed")),
        "{out}"
    );
    assert_eq!(out["outcome"], "escalated");
    assert_eq!(
        out["path"],
        serde_json::json!([
            "Idle",
            "Snapshot",
            "Critique",
            "AwaitRefine",
            "Evaluate",
            "Escalated",
            "Recorded"
        ])
    );
    let export: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out["export_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let ep = export["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["class"] == "C.Episode")
        .unwrap()
        .clone();
    assert_eq!(ep["outcome"], "Escalated");
}

#[tokio::test]
async fn a_check_that_stays_alive_fails_on_the_time_limit_and_no_child_stays() {
    let pids = common::test_home("check-stay-pids");
    let home = home_with(
        "check-stay",
        Some((
            common::sh("stay.sh", &[&pids.display().to_string()]),
            1,
            "report",
        )),
    );
    let (_, out) = fixed_call(&home).await;
    assert_eq!(out["export_check"], "failed");
    let pid = common::read_pid_file(&pids.join("child.pid"), Duration::from_secs(5));
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} of the export check is alive"
    );
    assert_eq!(common::tmp_entries(&home), 0);
    no_images(&home);
}

#[tokio::test]
async fn a_cancel_during_the_check_stops_the_group() {
    let pids = common::test_home("check-cancel-pids");
    let home = home_with(
        "check-cancel",
        Some((
            common::sh("stay.sh", &[&pids.display().to_string()]),
            60,
            "report",
        )),
    );
    let engine = common::engine(&home);
    let path = common::sample(&home, "a.rs", common::FIXED);
    let cut = tokio::time::timeout(
        Duration::from_millis(2_500),
        engine.critique(common::input(PROJECT, &path)),
    )
    .await;
    assert!(cut.is_err());
    let pid = common::read_pid_file(&pids.join("child.pid"), Duration::from_secs(5));
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} of the export check is alive"
    );
    assert_eq!(common::tmp_entries(&home), 0);
    no_images(&home);
}
