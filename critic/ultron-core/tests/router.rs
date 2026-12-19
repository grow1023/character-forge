//! The router (Phase 2 contract section 2), with the fixture folder tests/fixtures/critics.
mod common;

use std::path::Path;

use ultron_core::router::{RouterMode, Selection};

fn router() -> RouterMode {
    RouterMode::load(Some(&common::critics_fixture())).expect("fixture router")
}

fn ids(s: &Selection) -> Vec<&str> {
    s.techniques.iter().map(|(id, _)| id.as_str()).collect()
}

fn domain_of(path: Option<&str>, content: &str) -> String {
    router()
        .choose(None, path, content, false, false)
        .unwrap()
        .domain
        .unwrap()
}

#[test]
fn one_sample_for_each_domain() {
    assert_eq!(
        domain_of(Some("/p/web/App.tsx"), "export function App() {}"),
        "uiux"
    );
    assert_eq!(domain_of(Some("/p/src/lib.rs"), "fn main() {}"), "code");
    assert_eq!(
        domain_of(Some("/p/prompts/agent.txt"), "You are a helper."),
        "prompt-agent"
    );
    assert_eq!(
        domain_of(None, "The revenue model of the plan."),
        "business"
    );
    assert_eq!(
        domain_of(None, "Architecture decision: one queue per tenant."),
        "architecture"
    );
}

#[test]
fn no_match_gives_the_fallback() {
    assert_eq!(domain_of(Some("/p/notes.txt"), "hello"), "code");
    assert_eq!(domain_of(None, "nothing to match"), "code");
}

#[test]
fn two_matches_give_the_lower_number_then_the_file_order() {
    // prompt-agent (20) and code (50) both match: the lower number wins.
    assert_eq!(domain_of(Some("/p/prompts/main.rs"), "x"), "prompt-agent");
    // Two rules with priority 15: the earlier rule (business) wins.
    assert_eq!(domain_of(Some("/p/tie-case/notes.txt"), "x"), "business");
    // content_words look at the first 20000 bytes only, with no case difference.
    let late = format!("{}REVENUE", "a".repeat(20_000));
    assert_eq!(domain_of(None, &late), "code");
    assert_eq!(domain_of(None, "REVENUE"), "business");
}

#[test]
fn input_domain_skips_the_rules() {
    let s = router()
        .choose(Some("business"), Some("/p/App.tsx"), "x", false, false)
        .unwrap();
    assert_eq!(s.domain.as_deref(), Some("business"));
}

#[test]
fn uiux_with_milestone_and_detail_gives_four_with_both_added_and_always() {
    let s = router()
        .choose(Some("uiux"), None, "x", true, true)
        .unwrap();
    assert_eq!(
        ids(&s),
        [
            "DevilsAdvocate",
            "SixHats",
            "ReversePrdAudit",
            "DomainExpert"
        ]
    );
}

#[test]
fn each_domain_gives_two_to_four_names_in_each_combination() {
    let r = router();
    for d in ["architecture", "code", "uiux", "prompt-agent", "business"] {
        for (m, x) in [(false, false), (true, false), (false, true), (true, true)] {
            let s = r.choose(Some(d), None, "x", m, x).unwrap();
            let n = s.techniques.len();
            assert!((2..=4).contains(&n), "{d} {m} {x}: {n}");
            assert!(ids(&s).contains(&"DevilsAdvocate"), "{d}");
            assert!(
                s.techniques
                    .iter()
                    .all(|(_, text)| text.contains("Fixture instruction")),
                "texts come from the files"
            );
        }
    }
}

#[test]
fn the_same_input_gives_the_same_result() {
    let a = router()
        .choose(None, Some("/p/prompts/x.rs"), "system prompt", true, false)
        .unwrap();
    let b = router()
        .choose(None, Some("/p/prompts/x.rs"), "system prompt", true, false)
        .unwrap();
    assert_eq!(a, b);
}

fn broken(name: &str, change: impl FnOnce(&Path)) -> String {
    let dir = common::unique(name);
    common::copy_tree(&common::critics_fixture(), &dir);
    change(&dir);
    RouterMode::load(Some(&dir)).expect_err("must be refused")
}

#[test]
fn a_router_that_cannot_be_parsed_is_router_invalid() {
    let err = broken("router-garbage", |d| {
        std::fs::write(d.join("router.toml"), "version = = 1\n[").unwrap()
    });
    assert!(err.starts_with("router_invalid"), "{err}");
}

#[test]
fn a_technique_with_no_file_is_router_invalid() {
    let err = broken("router-nofile", |d| {
        std::fs::remove_file(d.join("techniques/Scamper.md")).unwrap()
    });
    assert!(
        err.starts_with("router_invalid") && err.contains("Scamper"),
        "{err}"
    );
}

#[test]
fn other_router_errors() {
    let edit = |from: &'static str, to: &'static str| {
        move |d: &Path| {
            let t = std::fs::read_to_string(d.join("router.toml")).unwrap();
            std::fs::write(d.join("router.toml"), t.replacen(from, to, 1)).unwrap();
        }
    };
    let cases = [
        (
            "router-unknown-domain",
            edit("[domains.business]", "[domains.finance]"),
        ),
        (
            "router-system",
            edit(
                "\"WizardOfOz\", \"SixHats\"]",
                "\"WizardOfOz\", \"System\"]",
            ),
        ),
        (
            "router-too-few",
            edit("min_techniques = 2", "min_techniques = 4"),
        ),
        ("router-missing", edit("", "")),
    ];
    for (name, change) in cases {
        let err = if name == "router-missing" {
            broken(name, |d| {
                std::fs::remove_file(d.join("router.toml")).unwrap()
            })
        } else {
            broken(name, change)
        };
        assert!(err.starts_with("router_invalid"), "{name}: {err}");
    }
    let err = broken("router-link", |d| {
        std::fs::rename(d.join("router.toml"), d.join("real.toml")).unwrap();
        std::os::unix::fs::symlink(d.join("real.toml"), d.join("router.toml")).unwrap();
    });
    assert!(err.contains("symbolic link"), "{err}");
}

#[test]
fn no_critics_dir_keeps_the_builtin_pair() {
    let s = RouterMode::load(None)
        .unwrap()
        .choose(None, None, "x", true, true)
        .unwrap();
    assert_eq!(ids(&s), ["DevilsAdvocate", "PreMortem"]);
    assert_eq!(s.domain, None);
}

#[tokio::test]
async fn an_invalid_router_stops_the_critique_and_writes_nothing() {
    let home = common::test_home("router-engine");
    let dir = common::unique("router-engine-critics");
    common::copy_tree(&common::critics_fixture(), &dir);
    std::fs::remove_file(dir.join("techniques/SixHats.md")).unwrap();
    let engine = common::engine_full(
        &home,
        Some(common::critic_cmd()),
        20_000,
        Some(dir),
        "gemini",
    );
    let path = common::sample(&home, "loader.rs", common::DEFECT);
    let err = engine
        .critique(common::input("router-test", &path))
        .await
        .unwrap_err();
    assert!(err.0.starts_with("router_invalid"), "{}", err.0);
    let store = ultron_core::store::Store::open(&home.join("store/ultron.sqlite")).unwrap();
    assert_eq!(store.count_rows("loops").unwrap(), 0);
}
