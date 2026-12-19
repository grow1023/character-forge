//! The binary: ULTRON_HOME rules, a log with no environment value, a clean stdout, and exit
//! on stdin close. Every wait has a limit of 10 s or less.
mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_ultron-core");
const LIMIT: Duration = Duration::from_secs(10);

fn run(env: &[(&str, &str)], remove_home: bool) -> std::process::Output {
    let mut cmd = Command::new(BIN);
    if remove_home {
        cmd.env_remove("ULTRON_HOME");
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    common::output_within(cmd, LIMIT)
}

#[test]
fn no_ultron_home_exits_non_zero_with_one_log_line() {
    let out = run(&[], true);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.contains("ULTRON_HOME is not set"));
    assert!(out.stdout.is_empty());
}

#[test]
fn missing_ultron_home_is_not_created() {
    let home = common::unique("missing-home").join("home");
    let out = run(&[("ULTRON_HOME", &home.display().to_string())], false);
    assert!(!out.status.success());
    assert!(!home.exists(), "the core must not create ULTRON_HOME");
    assert!(!home.parent().unwrap().exists());
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(
        !err.contains(&home.display().to_string()),
        "no environment value in the log"
    );
    assert!(
        !run(&[("ULTRON_HOME", "relative/home")], false)
            .status
            .success()
    );
}

#[test]
fn store_open_failure_logs_no_path() {
    let home = common::test_home("binary-storefail");
    std::fs::create_dir_all(home.join("store/ultron.sqlite")).unwrap();
    let out = run(&[("ULTRON_HOME", &home.display().to_string())], false);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot open the store"), "{err}");
    assert!(
        !err.contains(&home.display().to_string()),
        "no environment value in the log: {err}"
    );
}

fn send(stdin: &mut impl Write, msg: serde_json::Value) {
    writeln!(stdin, "{msg}").unwrap();
    stdin.flush().unwrap();
}

/// Reads stdout lines on a thread into a bounded channel, so that each read has a limit.
fn line_reader(child: &mut Child) -> Receiver<String> {
    let (tx, rx) = sync_channel(16);
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

fn next_json(rx: &Receiver<String>) -> serde_json::Value {
    let line = rx.recv_timeout(LIMIT).expect("a stdout line within 10 s");
    serde_json::from_str(&line).expect("stdout line is JSON-RPC")
}

fn start_and_list(
    home: &std::path::Path,
    critic: Option<&str>,
) -> (Child, ChildStdin, Receiver<String>) {
    let mut cmd = Command::new(BIN);
    cmd.env("ULTRON_HOME", home)
        .env("ULTRON_CRITIC_TIMEOUT_MS", "60000");
    match critic {
        Some(c) => cmd.env("ULTRON_CRITIC_CMD", c),
        None => cmd.env_remove("ULTRON_CRITIC_CMD"),
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let rx = line_reader(&mut child);
    let init = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}});
    send(&mut stdin, init);
    assert_eq!(next_json(&rx)["id"], 1);
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
    );
    let list = next_json(&rx);
    let mut names: Vec<String> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["ultron_critique", "ultron_promote", "ultron_status"]
    );
    (child, stdin, rx)
}

#[test]
fn stdout_is_protocol_only_and_stdin_close_ends_the_server() {
    let home = common::test_home("binary-stdio");
    let (mut child, stdin, rx) = start_and_list(&home, None);
    drop(stdin);
    exits_within_5s(&mut child);
    while let Ok(line) = rx.recv_timeout(Duration::from_secs(1)) {
        assert!(
            serde_json::from_str::<serde_json::Value>(&line).is_ok(),
            "non-protocol stdout line"
        );
    }
}

fn exits_within_5s(child: &mut Child) {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            return;
        }
        if started.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("server did not exit within 5 s after stdin closed");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn stdin_close_during_a_critique_stops_the_critic_and_keeps_the_snapshot() {
    let home = common::test_home("binary-interrupt");
    let path = common::sample(&home, "slow.rs", "ULTRON_FIXTURE_SLOWCHILD\n");
    let critic = common::critic_cmd().join(" ");
    let (mut child, mut stdin, _rx) = start_and_list(&home, Some(&critic));
    let args = serde_json::json!({"project_id": "binary-test", "artifact_path": path,
        "prd_intent": "intent", "worker_agent": "test"});
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "ultron_critique", "arguments": args}}),
    );
    let pid = common::read_slowchild_pid(&home, LIMIT);
    drop(stdin);
    exits_within_5s(&mut child);
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "critic child {pid} is still alive"
    );
    assert_eq!(common::tmp_entries(&home), 0, "the work folder is removed");
    let store = ultron_core::store::Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let state: String = store
        .conn()
        .query_row("SELECT state FROM loops", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        state, "Critique",
        "the snapshot is stored and has no result"
    );
}

/// The parent process id of a process, read with ps.
fn parent_of(pid: u32) -> u32 {
    let mut cmd = Command::new("/bin/ps");
    cmd.args(["-o", "ppid=", "-p", &pid.to_string()]);
    let out = common::output_within(cmd, Duration::from_secs(5));
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("ppid")
}

#[test]
fn cancel_during_a_critique_stops_the_critic_and_its_child() {
    let home = common::test_home("binary-cancel");
    let path = common::sample(&home, "slow.rs", "ULTRON_FIXTURE_SLOWCHILD\n");
    let critic = common::critic_cmd().join(" ");
    let (mut child, mut stdin, rx) = start_and_list(&home, Some(&critic));
    let args = serde_json::json!({"project_id": "binary-test", "artifact_path": path,
        "prd_intent": "intent", "worker_agent": "test"});
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "ultron_critique", "arguments": args}}),
    );
    let grandchild = common::read_slowchild_pid(&home, LIMIT);
    let critic_pid = parent_of(grandchild);
    assert!(common::alive(critic_pid) && common::alive(grandchild));
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": 7, "reason": "test cancel"}}),
    );
    let started = Instant::now();
    let limit = Duration::from_secs(3);
    assert!(
        common::gone_within(critic_pid, limit),
        "critic {critic_pid} is alive 3 s after the cancel"
    );
    let rest = limit.saturating_sub(started.elapsed());
    assert!(
        common::gone_within(grandchild, rest),
        "critic child {grandchild} is alive 3 s after the cancel"
    );
    assert_eq!(common::tmp_entries(&home), 0, "the work folder is removed");
    assert!(
        child.try_wait().unwrap().is_none(),
        "the server keeps running after a cancel"
    );
    let store = ultron_core::store::Store::open(&home.join("store/ultron.sqlite")).unwrap();
    let state: String = store
        .conn()
        .query_row("SELECT state FROM loops", [], |r| r.get(0))
        .unwrap();
    assert_eq!(state, "Critique", "the snapshot row stays");
    drop(rx);
    drop(stdin);
    exits_within_5s(&mut child);
}
