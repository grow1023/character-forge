//! The critic contract, through the engine and the fake critic: both a defect sample and a
//! clean sample (PRD section 12), and each failure reason.
mod common;

use std::time::{Duration, Instant};

use ultron_core::critic::{FailReason, MAX_REPLY_BYTES, parse_reply, read_capped};

const PROJECT: &str = "critic-test";

#[tokio::test]
async fn defect_sample_gives_await_refine_with_one_critical() {
    let home = common::test_home("critic-defect");
    let path = common::sample(&home, "loader.rs", common::DEFECT);
    let out = common::engine(&home)
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "AwaitRefine");
    let findings = out["findings"].as_array().expect("findings");
    let critical = findings
        .iter()
        .filter(|f| f["severity"] == "CRITICAL")
        .count();
    assert_eq!((findings.len(), critical), (1, 1));
    assert_eq!(out["score"], 60);
    assert_eq!(
        out["techniques"],
        serde_json::json!(["DevilsAdvocate", "PreMortem"])
    );
}

#[tokio::test]
async fn fixed_sample_gives_passed() {
    let home = common::test_home("critic-fixed");
    let path = common::sample(&home, "loader.rs", common::FIXED);
    let out = common::engine(&home)
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "Passed");
    assert_eq!(out["final_state"], "Recorded");
    assert_eq!(out["findings"].as_array().map(Vec::len), Some(0));
    assert_eq!(out["verified_by_exit_code"], false);
}

async fn failed_reason(name: &str, text: &str, timeout_ms: u64) -> serde_json::Value {
    let home = common::test_home(name);
    let path = common::sample(&home, "artifact.txt", text);
    let engine = common::engine_with(&home, Some(common::critic_cmd()), timeout_ms);
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "CriticFailed", "{out}");
    assert_eq!(out["final_state"], "Recorded");
    out
}

#[tokio::test]
async fn malformed_output_gives_critic_failed() {
    let out = failed_reason("critic-malformed", "ULTRON_FIXTURE_MALFORMED", 20_000).await;
    assert_eq!(out["reason"], "critic_malformed");
}

#[tokio::test]
async fn slow_critic_with_short_limit_times_out() {
    let started = Instant::now();
    let out = failed_reason("critic-slow", "ULTRON_FIXTURE_SLOW", 1_500).await;
    assert_eq!(out["reason"], "critic_timeout");
    assert!(
        started.elapsed().as_secs() < 10,
        "the limit must stop the critic"
    );
}

#[tokio::test]
async fn finding_without_proposal_gives_critic_failed() {
    let out = failed_reason("critic-noproposal", "ULTRON_FIXTURE_NOPROPOSAL", 20_000).await;
    assert_eq!(out["reason"], "critic_malformed");
}

#[tokio::test]
async fn no_critic_command_gives_not_configured() {
    let home = common::test_home("critic-none");
    let path = common::sample(&home, "loader.rs", common::DEFECT);
    let out = common::engine_with(&home, None, 1_000)
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "CriticFailed");
    assert_eq!(out["reason"], "critic_not_configured");
}

async fn with_program(name: &str, program: &str) -> serde_json::Value {
    let home = common::test_home(name);
    let path = common::sample(&home, "loader.rs", common::DEFECT);
    let engine = common::engine_with(&home, Some(vec![program.to_owned()]), 5_000);
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "CriticFailed", "{out}");
    out
}

#[tokio::test]
async fn non_zero_exit_gives_critic_exit() {
    assert_eq!(
        with_program("critic-exit", "/usr/bin/false").await["reason"],
        "critic_exit"
    );
}

#[tokio::test]
async fn missing_program_gives_critic_spawn() {
    let out = with_program("critic-spawn", "/nonexistent/ultron-critic").await;
    assert_eq!(out["reason"], "critic_spawn");
}

#[tokio::test]
async fn slow_child_is_not_alive_after_the_time_limit() {
    let home = common::test_home("critic-slowchild");
    let path = common::sample(&home, "artifact.txt", "ULTRON_FIXTURE_SLOWCHILD");
    let engine = common::engine_with(&home, Some(common::critic_cmd()), 2_000);
    let h = home.clone();
    let reader =
        std::thread::spawn(move || common::read_slowchild_pid(&h, Duration::from_secs(10)));
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(
        (out["state"].as_str(), out["reason"].as_str()),
        (Some("CriticFailed"), Some("critic_timeout"))
    );
    let pid = reader.join().expect("pid of the slow child");
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} is still alive"
    );
    assert_eq!(common::tmp_entries(&home), 0, "the work folder is removed");
}

#[tokio::test]
async fn critic_that_exits_while_a_child_holds_stdout_is_read_and_the_child_stopped() {
    let home = common::test_home("critic-heldout");
    let script = home.join("critic.sh");
    let reply = r#"{"score":90,"score_parts":{"prd_alignment":90,"robustness":90,"completeness":90},"findings":[]}"#;
    let body = format!(
        "cat > /dev/null\nsleep 30 &\necho $! > {}\nprintf '%s' '{reply}'\nexit 0\n",
        home.join("bg.pid").display()
    );
    std::fs::write(&script, body).unwrap();
    let path = common::sample(&home, "loader.rs", "plain artifact\n");
    let cmd = vec!["/bin/sh".to_owned(), script.display().to_string()];
    let engine = common::engine_with(&home, Some(cmd), 20_000);
    let started = Instant::now();
    let out = engine
        .critique(common::input(PROJECT, &path))
        .await
        .expect("ok");
    assert_eq!(out["state"], "Passed", "{out}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "no wait for the end of file of the child"
    );
    let pid: u32 = std::fs::read_to_string(home.join("bg.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "background child {pid} is still alive"
    );
}

#[tokio::test]
async fn reply_read_is_capped() {
    let big = vec![b'x'; MAX_REPLY_BYTES + 1];
    assert_eq!(
        read_capped(&mut big.as_slice(), MAX_REPLY_BYTES)
            .await
            .unwrap(),
        None
    );
    let fits = vec![b'x'; MAX_REPLY_BYTES];
    assert_eq!(
        read_capped(&mut fits.as_slice(), MAX_REPLY_BYTES)
            .await
            .unwrap()
            .map(|v| v.len()),
        Some(MAX_REPLY_BYTES)
    );
    assert_eq!(parse_reply(&big, &[]), Err(FailReason::Malformed));
}

#[test]
fn reply_rules_are_checked() {
    let techs = vec!["DevilsAdvocate".to_owned()];
    let ok = r#"{"score":90,"score_parts":{"prd_alignment":90,"robustness":90,"completeness":90},"findings":[]}"#;
    assert!(parse_reply(ok.as_bytes(), &techs).is_ok());
    let finding = |tech: &str, pattern: &str, sev: &str| {
        format!(
            r#"{{"score":50,"score_parts":{{"prd_alignment":5,"robustness":5,"completeness":5}},"findings":[{{"severity":"{sev}","technique":"{tech}","flaw_pattern":"{pattern}","critique":"c","proposal":"p"}}]}}"#
        )
    };
    assert!(
        parse_reply(
            finding("DevilsAdvocate", "GoodName", "MAJOR").as_bytes(),
            &techs
        )
        .is_ok()
    );
    for bad in [
        finding("RedTeam", "GoodName", "MAJOR"),
        finding("DevilsAdvocate", "badName", "MAJOR"),
        finding("DevilsAdvocate", "GoodName", "BLOCKER"),
        ok.replace("90,\"score_parts", "101,\"score_parts"),
        ok.replace("\"completeness\":90", "\"completeness\":9.5"),
        format!("{ok} trailing"),
    ] {
        assert_eq!(
            parse_reply(bad.as_bytes(), &techs),
            Err(FailReason::Malformed),
            "{bad}"
        );
    }
}
