//! Phase 2 paths through the binary: the router with ULTRON_CRITICS_DIR and
//! ULTRON_CRITIC_FAMILY, and a notifications/cancelled during the verify run.
mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_ultron-core");
const LIMIT: Duration = Duration::from_secs(10);

fn send(stdin: &mut impl Write, msg: serde_json::Value) {
    writeln!(stdin, "{msg}").unwrap();
    stdin.flush().unwrap();
}

fn start(home: &Path) -> (Child, ChildStdin, Receiver<String>) {
    let mut child = Command::new(BIN)
        .env("ULTRON_HOME", home)
        .env("ULTRON_CRITIC_CMD", common::critic_cmd().join(" "))
        .env("ULTRON_CRITIC_FAMILY", "gemini")
        .env("ULTRON_CRITICS_DIR", common::critics_fixture())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let (tx, rx) = sync_channel(16);
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let init = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}});
    send(&mut stdin, init);
    rx.recv_timeout(LIMIT).expect("initialize reply");
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    (child, stdin, rx)
}

fn call(stdin: &mut ChildStdin, id: u64, args: serde_json::Value) {
    send(
        stdin,
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": "ultron_critique", "arguments": args}}),
    );
}

fn stop(mut child: Child, stdin: ChildStdin) {
    drop(stdin);
    for _ in 0..100 {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    panic!("server did not exit");
}

#[test]
fn the_router_runs_through_the_binary() {
    let home = common::test_home("binary2-router");
    let path = common::sample(&home, "App.tsx", "ULTRON_FIXTURE_FIXED\n");
    let (child, mut stdin, rx) = start(&home);
    let args = serde_json::json!({"project_id": "binary2-test", "artifact_path": path, "prd_intent": "intent",
        "worker_agent": "claude-code", "milestone": true});
    call(&mut stdin, 2, args);
    let reply: serde_json::Value = serde_json::from_str(&rx.recv_timeout(LIMIT).unwrap()).unwrap();
    let out = &reply["result"]["structuredContent"];
    assert_eq!(out["domain"], "uiux", "{reply}");
    assert_eq!(
        out["techniques"],
        serde_json::json!([
            "DevilsAdvocate",
            "SixHats",
            "Rolestorming",
            "ReversePrdAudit"
        ])
    );
    assert_eq!(
        (out["critic_family"].as_str(), out["independent"].as_bool()),
        (Some("gemini"), Some(true))
    );
    assert_eq!(out["outcome"], "passed_unverified");
    stop(child, stdin);
}

#[test]
fn a_cancel_during_the_verify_run_stops_its_group() {
    let pids = common::test_home("binary2-cancel-pids");
    let home = common::test_home("binary2-cancel");
    let root = home.join("samples").display().to_string();
    let cmd = common::toml_cmd(&common::sh("stay.sh", &[&pids.display().to_string()]));
    let text = format!(
        "version = 1\n[projects.binary2-test]\nroot = {root:?}\nverify_cmd = {cmd}\nverify_timeout_sec = 60\nverify_runs_project_code = true\n"
    );
    std::fs::write(home.join("projects.toml"), text).unwrap();
    let path = common::sample(&home, "a.rs", common::FIXED);
    let (child, mut stdin, _rx) = start(&home);
    let args = serde_json::json!({"project_id": "binary2-test", "artifact_path": path, "prd_intent": "intent", "worker_agent": "claude-code"});
    call(&mut stdin, 3, args);
    let pid = common::read_pid_file(&pids.join("child.pid"), LIMIT);
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": 3, "reason": "test cancel"}}),
    );
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} of the verify run is alive 3 s after the cancel"
    );
    assert_eq!(
        common::tmp_entries(&home),
        0,
        "the temporary folder is removed"
    );
    stop(child, stdin);
}
