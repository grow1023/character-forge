//! The completion flow of the PRD (section 9, phase 2) with the router fixture and the fake
//! critic: a defect selects 2 techniques or more and gives a CRITICAL finding; the corrected
//! sample with resolutions gives the delta and ends Passed; a clean sample passes at once.
mod common;

use ultron_core::input::CritiqueInput;

const PROJECT: &str = "flow2-test";

fn engine(home: &std::path::Path) -> ultron_core::engine::Engine {
    common::engine_full(
        home,
        Some(common::critic_cmd()),
        20_000,
        Some(common::critics_fixture()),
        "gemini",
    )
}

fn call(path: &str) -> CritiqueInput {
    CritiqueInput {
        domain: None,
        worker_agent: "claude-code".into(),
        ..common::input(PROJECT, path)
    }
}

#[tokio::test]
async fn defect_then_corrected_sample_passes_with_the_delta() {
    let home = common::test_home("flow2");
    let engine = engine(&home);
    let defect = common::sample(&home, "loader.rs", common::DEFECT);
    let first = engine.critique(call(&defect)).await.unwrap();
    let techniques: Vec<String> = serde_json::from_value(first["techniques"].clone()).unwrap();
    assert!(techniques.len() >= 2, "{techniques:?}");
    assert_eq!(first["domain"], "code");
    assert_eq!(first["router"], "file");
    let finding = &first["findings"][0];
    assert_eq!(finding["severity"], "CRITICAL");
    let named = finding["technique"].as_str().unwrap();
    assert!(
        techniques.iter().any(|t| t == named),
        "the fake critic uses a technique that the request named"
    );
    assert_eq!(named, techniques[0], "it takes the first named technique");
    let fixed = common::sample(&home, "loader-fixed.rs", common::FIXED);
    let mut second = CritiqueInput {
        worker_agent: "claude-code".into(),
        ..common::follow_up(
            PROJECT,
            &fixed,
            first["episode_id"].as_str().unwrap(),
            finding["id"].as_i64().unwrap(),
        )
    };
    second.domain = None;
    let out = engine.critique(second).await.unwrap();
    assert_eq!(
        (out["state"].as_str(), out["delta"].as_i64()),
        (Some("Passed"), Some(33)),
        "{out}"
    );
    assert_eq!(out["outcome"], "passed_unverified");
    let (code, text) =
        common::onto_check(std::path::Path::new(out["export_path"].as_str().unwrap()));
    assert_eq!(code, 0, "{text}");
}

#[tokio::test]
async fn a_clean_sample_passes_at_once() {
    let home = common::test_home("flow2-clean");
    let path = common::sample(&home, "page.tsx", common::FIXED);
    let out = engine(&home).critique(call(&path)).await.unwrap();
    assert_eq!(
        (out["state"].as_str(), out["domain"].as_str()),
        (Some("Passed"), Some("uiux"))
    );
}
