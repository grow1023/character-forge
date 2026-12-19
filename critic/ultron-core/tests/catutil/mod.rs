//! Helpers of the Phase 3 tests (categories and promotion). The critic is the fake critic;
//! the marker ULTRON_FIXTURE_CAT_<id> gives one MAJOR finding of that category, score 70.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use serde_json::Value;
use ultron_core::engine::Engine;
use ultron_core::input::{CritiqueInput, PromoteInput};

use crate::common;

pub fn cat_text(id: &str) -> String {
    format!("// ULTRON_FIXTURE_CAT_{id}\nfn f() {{}}\n")
}

/// Loop 1: a MAJOR finding of the category. Loop 2: the finding is accepted and the fixed
/// artifact has no finding. Returns the result of loop 2 (Passed).
pub async fn accepted_and_gone(engine: &Engine, home: &Path, project: &str, id: &str) -> Value {
    let cat = common::sample(home, &format!("{project}-cat-{id}.rs"), &cat_text(id));
    let fixed = common::sample(home, &format!("{project}-fixed.rs"), common::FIXED);
    let first = engine
        .critique(common::input(project, &cat))
        .await
        .expect("first");
    assert_eq!(first["state"], "AwaitRefine", "{first}");
    let ep = first["episode_id"].as_str().unwrap().to_owned();
    let finding = first["findings"][0]["id"].as_i64().unwrap();
    let second = engine
        .critique(common::follow_up(project, &fixed, &ep, finding))
        .await
        .expect("second");
    assert_eq!(second["state"], "Passed", "{second}");
    second
}

/// Loop 1 as above; in loop 2 the finding is accepted but the same MAJOR finding of the
/// category comes back. Returns the result of loop 2 (AwaitRefine).
pub async fn accepted_and_back(engine: &Engine, home: &Path, project: &str, id: &str) -> Value {
    let cat = common::sample(home, &format!("{project}-cat-{id}.rs"), &cat_text(id));
    let first = engine
        .critique(common::input(project, &cat))
        .await
        .expect("first");
    let ep = first["episode_id"].as_str().unwrap().to_owned();
    let finding = first["findings"][0]["id"].as_i64().unwrap();
    let second = engine
        .critique(common::follow_up(project, &cat, &ep, finding))
        .await
        .expect("second");
    assert_eq!(second["state"], "AwaitRefine", "{second}");
    second
}

/// An engine whose critic saves each request to the returned file, then runs the fake critic.
pub fn tee_engine(home: &Path) -> (Engine, PathBuf) {
    let file = home.join("last-request.txt");
    let fake = common::fixture().display().to_string();
    let cmd = common::sh(
        "tee-critic.sh",
        &[&file.display().to_string(), &common::node(), &fake],
    );
    (common::engine_with(home, Some(cmd), 20_000), file)
}

/// tee_engine with ULTRON_CRITICS_DIR set to dir (the router of that folder).
pub fn tee_engine_dir(home: &Path, dir: &Path) -> (Engine, PathBuf) {
    let file = home.join("last-request.txt");
    let fake = common::fixture().display().to_string();
    let cmd = common::sh(
        "tee-critic.sh",
        &[&file.display().to_string(), &common::node(), &fake],
    );
    let engine = common::engine_full(home, Some(cmd), 20_000, Some(dir.to_path_buf()), "gemini");
    (engine, file)
}

pub async fn promote(engine: &Engine, dry_run: bool) -> Value {
    engine
        .promote(PromoteInput {
            project_id: None,
            dry_run,
        })
        .await
        .expect("promote")
}

pub fn candidate<'a>(out: &'a Value, id: &str) -> Option<&'a Value> {
    out["candidates"]
        .as_array()
        .and_then(|list| list.iter().find(|c| c["category"] == id))
}

pub fn write_promotion(home: &Path, text: &str) {
    std::fs::write(home.join("promotion.toml"), text).unwrap();
}

pub fn with_domain(mut call: CritiqueInput, domain: &str) -> CritiqueInput {
    call.domain = Some(domain.to_owned());
    call
}

/// The part of a request from its heading to the next heading.
pub fn part<'a>(request: &'a str, heading: &str) -> Option<&'a str> {
    let start = request.find(&format!("\n## {heading}\n"))? + 1;
    let rest = &request[start..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 4);
    Some(&rest[..end])
}

pub fn count(home: &Path, sql: &str) -> i64 {
    let store = ultron_core::store::Store::open(&home.join("store/ultron.sqlite")).unwrap();
    store.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}
