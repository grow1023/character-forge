//! Phase 3 contract sections 2 and 3: the parts CATEGORIES and OUTPUT of the request, the
//! reply check, the domains of promotion.toml, the size rule and the reserved project id.
mod catutil;
mod common;

use serde_json::json;
use ultron_core::input::PromoteInput;

const NOCAT: &str = "// ULTRON_FIXTURE_NOCAT\nfn f() {}\n";
const BADCAT: &str = "// ULTRON_FIXTURE_BADCAT\nfn f() {}\n";

/// Section 3: an episode of a category domain asks for a category of the 41 entries, and the
/// tool result and the store carry it.
#[tokio::test]
async fn a_category_domain_requests_and_stores_a_category() {
    let home = common::test_home("p3-req");
    let (tee, file) = catutil::tee_engine(&home);
    let defect = common::sample(&home, "d.rs", common::DEFECT);
    let out = tee
        .critique(common::input("proj-a", &defect))
        .await
        .unwrap();
    assert_eq!(out["findings"][0]["category"], "1006", "{out}");
    assert_eq!(out["recurring_categories"], json!([]));
    let request = std::fs::read_to_string(&file).unwrap();
    let part = catutil::part(&request, "CATEGORIES").expect("part CATEGORIES");
    let lines: Vec<&str> = part.lines().skip(1).filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 41, "{part}");
    assert_eq!(lines[0], "1228: API / Function Errors");
    assert_eq!(lines[40], "other: Other");
    let (known, cats, art) = (
        request.find("\n## KNOWN FLAW PATTERNS\n").unwrap(),
        request.find("\n## CATEGORIES\n").unwrap(),
        request.find("\n## ARTIFACT\n").unwrap(),
    );
    assert!(known < cats && cats < art);
    let output = &request[request.find("\n## OUTPUT\n").unwrap()..];
    assert!(output.contains("\"category\""), "{output}");
    assert!(
        output.contains("\"other\" only for a defect that no entry fits"),
        "{output}"
    );
    let rows = catutil::count(
        &home,
        "SELECT COUNT(*) FROM finding_categories WHERE category = '1006' AND taxonomy = 'cwe-699'",
    );
    assert_eq!(rows, 1);
}

/// Rule 5: a domain that is not in category_domains keeps the Phase 2 request and reply.
#[tokio::test]
async fn a_domain_outside_category_domains_keeps_phase2() {
    let home = common::test_home("p3-uiux");
    let (tee, file) = catutil::tee_engine(&home);
    let path = common::sample(&home, "n.rs", NOCAT);
    let call = catutil::with_domain(common::input("proj-a", &path), "uiux");
    let out = tee.critique(call).await.unwrap();
    assert_eq!(out["state"], "AwaitRefine", "{out}");
    assert_eq!(out["findings"][0]["category"], serde_json::Value::Null);
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("## CATEGORIES")
    );
    let cat = common::sample(&home, "c.rs", &catutil::cat_text("1228"));
    let ignored = tee
        .critique(catutil::with_domain(
            common::input("proj-b", &cat),
            "business",
        ))
        .await
        .unwrap();
    assert_eq!(ignored["findings"][0]["category"], serde_json::Value::Null);
    assert_eq!(
        catutil::count(&home, "SELECT COUNT(*) FROM finding_categories"),
        0
    );
}

/// Rule 6: a missing or unknown category gives critic_malformed in an episode with a taxonomy.
#[tokio::test]
async fn nocat_and_badcat_are_critic_malformed() {
    let home = common::test_home("p3-bad");
    let engine = common::engine(&home);
    for (name, text) in [("n.rs", NOCAT), ("b.rs", BADCAT)] {
        let path = common::sample(&home, name, text);
        let out = engine
            .critique(common::input("proj-a", &path))
            .await
            .unwrap();
        assert_eq!(out["state"], "CriticFailed", "{name}: {out}");
        assert_eq!(out["reason"], "critic_malformed", "{name}");
    }
}

/// Rule 12: category_domains = [] gives the Phase 2 behaviour.
#[tokio::test]
async fn an_empty_domain_list_turns_categories_off() {
    let home = common::test_home("p3-off");
    catutil::write_promotion(&home, "version = 1\ncategory_domains = []\n");
    let (tee, file) = catutil::tee_engine(&home);
    let path = common::sample(&home, "n.rs", NOCAT);
    let out = tee.critique(common::input("proj-a", &path)).await.unwrap();
    assert_eq!(out["state"], "AwaitRefine", "{out}");
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("## CATEGORIES")
    );
    catutil::accepted_and_gone(&tee, &home, "proj-b", "1228").await;
    catutil::accepted_and_gone(&tee, &home, "proj-c", "1228").await;
    assert_eq!(
        catutil::count(&home, "SELECT COUNT(*) FROM finding_categories"),
        0
    );
    let real = catutil::promote(&tee, false).await;
    assert_eq!(real["candidates"], json!([]), "{real}");
    assert_eq!(real["promoted"], json!([]));
}

/// Section 3, request size: the part CATEGORIES is never shortened; a request that does not
/// fit is refused with request_too_large, while the same call in another domain fits.
#[tokio::test]
async fn the_categories_part_is_never_shortened() {
    let home = common::test_home("p3-size");
    std::fs::write(
        home.join("critics.toml"),
        "version = 1\n[limits]\nmax_request_bytes = 2200\n",
    )
    .unwrap();
    let engine = common::engine(&home);
    let path = common::sample(&home, "f.rs", common::FIXED);
    let small = engine
        .critique(catutil::with_domain(common::input("proj-a", &path), "uiux"))
        .await;
    assert!(small.is_ok(), "{small:?}");
    let err = engine
        .critique(common::input("proj-a", &path))
        .await
        .unwrap_err();
    assert!(err.0.starts_with("request_too_large"), "{}", err.0);
}

/// Section 7: the project id ultron-global is reserved.
#[tokio::test]
async fn ultron_global_is_refused_as_a_project_id() {
    let home = common::test_home("p3-reserved");
    let engine = common::engine(&home);
    let path = common::sample(&home, "f.rs", common::FIXED);
    let err = engine
        .critique(common::input("ultron-global", &path))
        .await
        .unwrap_err();
    assert!(err.0.contains("reserved"), "{}", err.0);
    let err = engine
        .promote(PromoteInput {
            project_id: Some("ultron-global".into()),
            dry_run: true,
        })
        .await
        .unwrap_err();
    assert!(err.0.contains("reserved"), "{}", err.0);
}
