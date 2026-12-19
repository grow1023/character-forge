//! Phase 3 contract sections 5 and 6: the reusability score of a category, ultron_promote,
//! and the part RECURRING CATEGORIES of a later critique.
mod catutil;
mod common;

use serde_json::json;
use ultron_core::store::Store;

const API_LINE: &str = "1228 API / Function Errors: accepted in 2 projects. Weaknesses in this category are related to the use of built-in functions or external APIs.\n";

/// Rule 1 (PRD section 9, row 3): two projects, then a third project sees the category.
#[tokio::test]
async fn two_projects_promote_a_category_and_a_third_project_sees_it() {
    let home = common::test_home("p3-complete");
    let engine = common::engine(&home);
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    catutil::accepted_and_gone(&engine, &home, "proj-b", "1228").await;
    let dry = catutil::promote(&engine, true).await;
    let c = catutil::candidate(&dry, "1228").expect("candidate 1228");
    assert_eq!(c["accepted_projects"], 2, "{dry}");
    assert_eq!(c["meets_threshold"], true);
    assert_eq!(c["state"], "candidate");
    assert_eq!(c["taxonomy"], "cwe-699");
    assert_eq!(c["name"], "API / Function Errors");
    assert_eq!(
        (dry["dry_run"].clone(), dry["promoted"].clone()),
        (json!(true), json!([]))
    );
    assert_eq!(
        (
            dry["threshold"].clone(),
            dry["require_not_recurring"].clone()
        ),
        (json!(2), json!(true))
    );
    assert!(dry.get("flaw_pattern").is_none() && c.get("flaw_pattern").is_none());
    let real = catutil::promote(&engine, false).await;
    assert_eq!(real["promoted"], json!(["1228"]), "{real}");
    let again = catutil::promote(&engine, false).await;
    assert_eq!(again["promoted"], json!([]));
    assert_eq!(
        catutil::candidate(&again, "1228").unwrap()["state"],
        "promoted"
    );
    let (tee, file) = catutil::tee_engine(&home);
    let plain = common::sample(&home, "c.rs", common::FIXED);
    let out = tee.critique(common::input("proj-c", &plain)).await.unwrap();
    assert_eq!(out["recurring_categories"], json!(["1228"]), "{out}");
    let request = std::fs::read_to_string(&file).unwrap();
    let part = catutil::part(&request, "RECURRING CATEGORIES").expect("part RECURRING CATEGORIES");
    assert_eq!(
        part,
        format!(
            "## RECURRING CATEGORIES\nThese categories recurred in several projects. Check the artifact for each one.\n{API_LINE}\n"
        )
    );
    let (cats, rec, art) = (
        request.find("\n## CATEGORIES\n").unwrap(),
        request.find("\n## RECURRING CATEGORIES\n").unwrap(),
        request.find("\n## ARTIFACT\n").unwrap(),
    );
    assert!(cats < rec && rec < art);
}

/// Rule 2: one project only gives a candidate that is not promoted; the threshold is read
/// from promotion.toml.
#[tokio::test]
async fn one_project_is_a_candidate_and_is_not_promoted() {
    let home = common::test_home("p3-one");
    let engine = common::engine(&home);
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    let real = catutil::promote(&engine, false).await;
    let c = catutil::candidate(&real, "1228").expect("candidate");
    assert_eq!(
        (c["accepted_projects"].clone(), c["meets_threshold"].clone()),
        (json!(1), json!(false))
    );
    assert_eq!(c["state"], "candidate");
    assert_eq!(real["promoted"], json!([]));
    catutil::accepted_and_gone(&engine, &home, "proj-b", "1228").await;
    catutil::write_promotion(&home, "version = 1\nmin_projects = 3\n");
    let three = catutil::promote(&engine, false).await;
    assert_eq!(three["threshold"], 3);
    assert_eq!(
        catutil::candidate(&three, "1228").unwrap()["meets_threshold"],
        false
    );
    assert_eq!(three["promoted"], json!([]));
}

/// Rule 3: a MAJOR finding of the category that comes back in the next loop does not count,
/// unless require_not_recurring is false.
#[tokio::test]
async fn a_category_that_comes_back_does_not_count() {
    let home = common::test_home("p3-recur");
    let engine = common::engine(&home);
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    catutil::accepted_and_back(&engine, &home, "proj-b", "1228").await;
    let dry = catutil::promote(&engine, true).await;
    assert_eq!(
        catutil::candidate(&dry, "1228").unwrap()["accepted_projects"],
        1,
        "{dry}"
    );
    catutil::write_promotion(&home, "version = 1\nrequire_not_recurring = false\n");
    let loose = catutil::promote(&engine, true).await;
    assert_eq!(loose["require_not_recurring"], false);
    assert_eq!(
        catutil::candidate(&loose, "1228").unwrap()["accepted_projects"],
        2,
        "{loose}"
    );
}

/// Rule 3, the reading of (b): only a CRITICAL or MAJOR finding of the same category in the
/// next loop stops a project from counting; a CRITICAL finding of another category does not.
#[tokio::test]
async fn a_critical_finding_of_another_category_does_not_stop_the_count() {
    let home = common::test_home("p3-other-cat");
    let engine = common::engine(&home);
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    let cat = common::sample(&home, "b-cat.rs", &catutil::cat_text("1228"));
    let defect = common::sample(&home, "b-defect.rs", common::DEFECT);
    let first = engine
        .critique(common::input("proj-b", &cat))
        .await
        .unwrap();
    let ep = first["episode_id"].as_str().unwrap();
    let finding = first["findings"][0]["id"].as_i64().unwrap();
    let next = engine
        .critique(common::follow_up("proj-b", &defect, ep, finding))
        .await
        .unwrap();
    assert_eq!(next["findings"][0]["severity"], "CRITICAL", "{next}");
    assert_eq!(next["findings"][0]["category"], "1006");
    let dry = catutil::promote(&engine, true).await;
    assert_eq!(
        catutil::candidate(&dry, "1228").unwrap()["accepted_projects"],
        2,
        "{dry}"
    );
}

/// Rule 4 (part): the category "other" never counts and is never listed.
#[tokio::test]
async fn other_never_counts() {
    let home = common::test_home("p3-other");
    let engine = common::engine(&home);
    let out = catutil::accepted_and_gone(&engine, &home, "proj-a", "other").await;
    assert_eq!(out["state"], "Passed");
    catutil::accepted_and_gone(&engine, &home, "proj-b", "other").await;
    let stored = catutil::count(
        &home,
        "SELECT COUNT(*) FROM finding_categories WHERE category = 'other'",
    );
    assert_eq!(stored, 2);
    let real = catutil::promote(&engine, false).await;
    assert_eq!(real["candidates"], json!([]), "{real}");
    assert_eq!(real["promoted"], json!([]));
}

/// Rule 7: an open episode keeps the list stored at its first call.
#[tokio::test]
async fn an_open_episode_keeps_its_stored_list() {
    let home = common::test_home("p3-keep");
    let engine = common::engine(&home);
    let (tee, file) = catutil::tee_engine(&home);
    let cat = common::sample(&home, "c.rs", &catutil::cat_text("1006"));
    let open = tee.critique(common::input("proj-c", &cat)).await.unwrap();
    assert_eq!(open["recurring_categories"], json!([]));
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    catutil::accepted_and_gone(&engine, &home, "proj-b", "1228").await;
    assert_eq!(
        catutil::promote(&engine, false).await["promoted"],
        json!(["1228"])
    );
    let ep = open["episode_id"].as_str().unwrap();
    let finding = open["findings"][0]["id"].as_i64().unwrap();
    let fixed = common::sample(&home, "c-fixed.rs", common::FIXED);
    let next = tee
        .critique(common::follow_up("proj-c", &fixed, ep, finding))
        .await
        .unwrap();
    assert_eq!(next["recurring_categories"], json!([]), "{next}");
    let request = std::fs::read_to_string(&file).unwrap();
    assert!(request.contains("\n## CATEGORIES\n"));
    assert!(!request.contains("RECURRING CATEGORIES"));
    let fresh = tee.critique(common::input("proj-d", &fixed)).await.unwrap();
    assert_eq!(fresh["recurring_categories"], json!(["1228"]));
}

/// Rule 8: a retired category is not in the request of a new episode and is not promoted again.
#[tokio::test]
async fn a_retired_category_is_not_requested_and_not_promoted_again() {
    let home = common::test_home("p3-retire");
    let engine = common::engine(&home);
    catutil::accepted_and_gone(&engine, &home, "proj-a", "1228").await;
    catutil::accepted_and_gone(&engine, &home, "proj-b", "1228").await;
    assert_eq!(
        catutil::promote(&engine, false).await["promoted"],
        json!(["1228"])
    );
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    store.retire_category("cwe-699", "1228", 2).unwrap();
    drop(store);
    let (tee, file) = catutil::tee_engine(&home);
    let plain = common::sample(&home, "c.rs", common::FIXED);
    let out = tee.critique(common::input("proj-c", &plain)).await.unwrap();
    assert_eq!(out["recurring_categories"], json!([]), "{out}");
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("RECURRING CATEGORIES")
    );
    let real = catutil::promote(&engine, false).await;
    assert_eq!(real["promoted"], json!([]), "{real}");
    assert_eq!(
        catutil::candidate(&real, "1228").unwrap()["state"],
        "retired"
    );
    let rows = catutil::count(&home, "SELECT COUNT(*) FROM category_promotions");
    assert_eq!(rows, 2);
}
