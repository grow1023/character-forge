//! Phase 3 contract sections 1, 2, 4 and 7: the taxonomy file, promotion.toml, the store of
//! an older binary, a System finding, the global export and the JSON-LD file.
mod catutil;
mod common;

use rusqlite::params;
use serde_json::{Value, json};
use ultron_core::artifact::{from_diff, sha256_hex};
use ultron_core::critic::{Finding, Severity};
use ultron_core::input::{Decision, Resolution, StatusInput};
use ultron_core::store::{LoopRow, NewEpisode, ResultRecord, Snapshot, Store};
use ultron_core::taxonomy::Taxonomy;

const OLD_TABLES: [&str; 8] = [
    "projects",
    "artifacts",
    "episodes",
    "loops",
    "findings",
    "resolutions",
    "flaw_patterns",
    "promotions",
];

/// One episode in the store: loop 1 has a MAJOR finding of category 1228 with the given
/// technique, loop 2 accepts it and has a critic reply with no finding.
fn seed(store: &mut Store, project: &str, ep: &str, technique: &str) {
    let artifact = from_diff("d").unwrap();
    let techs = vec!["DevilsAdvocate".to_owned()];
    let base = LoopRow {
        seq: 1,
        loop_no: 1,
        state: "Critique",
        techniques: &techs,
        path: &["Idle"],
        ..LoopRow::default()
    };
    let new_episode = Some(NewEpisode {
        prd_intent: "i",
        worker_agent: "w",
        domain: Some("code"),
        rules: None,
    });
    let snap = Snapshot {
        project_id: project,
        episode_id: ep,
        new_episode,
        artifact: &artifact,
        resolutions: &[],
        row: base,
    };
    let saved = store.record_snapshot(&snap).unwrap();
    let finding = Finding {
        severity: Severity::Major,
        technique: technique.to_owned(),
        flaw_pattern: "SeededFlaw".into(),
        critique: "c".into(),
        proposal: "p".into(),
        target: None,
    };
    let row = LoopRow {
        seq: 2,
        state: "AwaitRefine",
        score: Some(70),
        ..base
    };
    let call = store
        .record_result(&ResultRecord {
            episode_id: ep,
            artifact_id: saved.artifact_id,
            row,
            findings: &[finding],
        })
        .unwrap();
    let id = call.finding_ids[0];
    store
        .conn()
        .execute(
            "INSERT INTO finding_categories (finding_id, taxonomy, version, category, created_at) VALUES (?1, 'cwe-699', 'v', '1228', 0)",
            params![id],
        )
        .unwrap();
    let res = [Resolution {
        finding_id: id,
        decision: Decision::Accepted,
        reason: "r".into(),
    }];
    let row = LoopRow {
        seq: 3,
        loop_no: 2,
        ..base
    };
    let snap = Snapshot {
        project_id: project,
        episode_id: ep,
        new_episode: None,
        artifact: &artifact,
        resolutions: &res,
        row,
    };
    let saved = store.record_snapshot(&snap).unwrap();
    let row = LoopRow {
        seq: 4,
        loop_no: 2,
        state: "Recorded",
        score: Some(93),
        ..base
    };
    store
        .record_result(&ResultRecord {
            episode_id: ep,
            artifact_id: saved.artifact_id,
            row,
            findings: &[],
        })
        .unwrap();
}

/// Rule 4 (part): a finding with the technique System never counts; the same rows with a
/// critic technique count (control).
#[tokio::test]
async fn a_system_finding_never_counts() {
    let home = common::test_home("p3-system");
    let engine = common::engine(&home);
    let mut store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    seed(&mut store, "proj-a", "ep-00000000000000a1", "System");
    seed(&mut store, "proj-b", "ep-00000000000000b1", "System");
    let dry = catutil::promote(&engine, true).await;
    assert_eq!(dry["candidates"], json!([]), "{dry}");
    seed(
        &mut store,
        "proj-c",
        "ep-00000000000000c1",
        "DevilsAdvocate",
    );
    seed(
        &mut store,
        "proj-d",
        "ep-00000000000000d1",
        "DevilsAdvocate",
    );
    let dry = catutil::promote(&engine, true).await;
    assert_eq!(
        catutil::candidate(&dry, "1228").unwrap()["accepted_projects"],
        2,
        "{dry}"
    );
}

/// The fixture stores the critic command of the machine that wrote it. Point the copy at
/// this machine's node and fake critic. The store is append-only, so the triggers are
/// dropped for the update and created again with their original SQL.
fn relocate_critic(path: &std::path::Path) {
    const OLD_NODE: &str = "/Users/user/.nvm/versions/node/v24.14.0/bin/node";
    const OLD_CRITIC: &str = "/opt/ultron/ultron-core/tests/fixtures/fake-critic.mjs";
    let c = rusqlite::Connection::open(path).unwrap();
    let triggers: Vec<(String, String)> = c
        .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger'")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (name, _) in &triggers {
        c.execute(&format!("DROP TRIGGER \"{name}\""), []).unwrap();
    }
    let critic = common::fixture().to_string_lossy().into_owned();
    c.execute(
        "UPDATE episodes SET rules = replace(replace(rules, ?1, ?2), ?3, ?4)",
        [OLD_NODE, common::node().as_str(), OLD_CRITIC, critic.as_str()],
    )
    .unwrap();
    for (_, sql) in &triggers {
        c.execute(sql, []).unwrap();
    }
}

fn old_counts(path: &std::path::Path) -> Vec<i64> {
    let c = rusqlite::Connection::open(path).unwrap();
    OLD_TABLES
        .iter()
        .map(|t| {
            c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap()
        })
        .collect()
}

/// Rules 4 and 9: a store of the Phase 2 binary (a copy of a fixture) opens, keeps its counts,
/// its findings never count, and its open episode keeps the Phase 2 rules.
#[tokio::test]
async fn a_store_of_the_phase2_binary_opens_and_keeps_its_counts() {
    let fixture = common::fixture_path("phase2-store/ultron.sqlite");
    let hash = sha256_hex(&std::fs::read(&fixture).unwrap());
    let home = common::test_home("p3-old");
    std::fs::create_dir(home.join("store")).unwrap();
    let copy = home.join("store/ultron.sqlite");
    std::fs::copy(&fixture, &copy).unwrap();
    relocate_critic(&copy);
    let before = old_counts(&copy);
    assert_eq!(
        (before[2], before[4], before[5]),
        (3, 3, 2),
        "fixture: 3 episodes, 3 findings, 2 resolutions"
    );
    let engine = common::engine(&home);
    let store = Store::open(&copy).unwrap();
    for (t, n) in OLD_TABLES.iter().zip(&before) {
        assert_eq!(store.count_rows(t).unwrap(), *n, "{t}");
    }
    assert_eq!(store.count_rows("finding_categories").unwrap(), 0);
    assert_eq!(store.count_rows("category_promotions").unwrap(), 0);
    let dry = catutil::promote(&engine, true).await;
    assert_eq!(dry["candidates"], json!([]), "{dry}");
    let fixed = common::sample(&home, "fixed.rs", common::FIXED);
    let mut call = common::follow_up("phase2-gamma", &fixed, "ep-be009b5b91ab0f9b", 3);
    call.worker_agent = "fixture".into();
    let out = engine.critique(call).await.unwrap();
    assert_eq!(out["state"], "Passed", "{out}");
    assert_eq!(out["rules"], "stored");
    assert_eq!(out["recurring_categories"], json!([]));
    assert_eq!(store.count_rows("finding_categories").unwrap(), 0);
    assert_eq!(
        sha256_hex(&std::fs::read(&fixture).unwrap()),
        hash,
        "the fixture is unchanged"
    );
}

fn taxonomy_text() -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ultron-critics/taxonomy/cwe-699.json");
    std::fs::read_to_string(p).unwrap()
}

fn broken(change: impl Fn(&mut Value)) -> Result<Taxonomy, String> {
    let mut v: Value = serde_json::from_str(&taxonomy_text()).unwrap();
    change(&mut v);
    Taxonomy::parse(&v.to_string())
}

type Change = Box<dyn Fn(&mut Value)>;

/// Rule 10 (section 1): the rules of the taxonomy file.
#[test]
fn the_taxonomy_file_rules() {
    let t = Taxonomy::parse(&taxonomy_text()).expect("the real file is valid");
    assert_eq!((t.id.as_str(), t.categories.len()), ("cwe-699", 41));
    assert_eq!(t.categories[40].id, "other");
    let cases: Vec<(&str, Change)> = vec![
        (
            "40 entries",
            Box::new(|v| {
                v["categories"].as_array_mut().unwrap().remove(0);
            }),
        ),
        (
            "duplicate id",
            Box::new(|v| v["categories"][1]["id"] = json!("1228")),
        ),
        (
            "last id not other",
            Box::new(|v| v["categories"].as_array_mut().unwrap().swap(0, 40)),
        ),
        (
            "empty name",
            Box::new(|v| v["categories"][3]["name"] = json!(" ")),
        ),
        (
            "empty summary",
            Box::new(|v| v["categories"][3]["summary"] = json!("")),
        ),
        ("empty copyright", Box::new(|v| v["copyright"] = json!(""))),
        ("empty license", Box::new(|v| v["license"] = json!(""))),
    ];
    for (name, change) in cases {
        let err = broken(change).expect_err(name);
        assert!(err.starts_with("config_invalid"), "{name}: {err}");
    }
}

/// Rule 10 (section 1): a broken taxonomy file in ULTRON_CRITICS_DIR gives config_invalid.
#[tokio::test]
async fn a_broken_taxonomy_file_in_the_critics_dir_is_config_invalid() {
    let home = common::test_home("p3-taxfile");
    let dir = home.join("critics");
    common::copy_tree(&common::critics_fixture(), &dir);
    let file = dir.join("taxonomy/cwe-699.json");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"other\"", "\"misc\"");
    std::fs::write(&file, text).unwrap();
    let engine = common::engine_full(
        &home,
        Some(common::critic_cmd()),
        20_000,
        Some(dir),
        "gemini",
    );
    let path = common::sample(&home, "f.rs", common::FIXED);
    let err = engine
        .critique(common::input("proj-a", &path))
        .await
        .unwrap_err();
    assert!(err.0.starts_with("config_invalid"), "{}", err.0);
}

/// Rule 10 (section 2): promotion.toml rules, the defaults, and the status key.
#[tokio::test]
async fn the_promotion_file_rules() {
    let home = common::test_home("p3-promofile");
    let engine = common::engine(&home);
    let st = engine.status(StatusInput::default()).await.unwrap();
    let p = &st["promotion"];
    assert_eq!(
        p["category_domains"],
        json!(["architecture", "code", "prompt-agent"]),
        "{st}"
    );
    assert_eq!(
        (
            p["min_projects"].clone(),
            p["require_not_recurring"].clone()
        ),
        (json!(2), json!(true))
    );
    assert_eq!(
        (p["taxonomy"].clone(), p["promoted"].clone()),
        (json!("cwe-699"), json!(0))
    );
    assert!(p["version"].is_string());
    let path = common::sample(&home, "f.rs", common::FIXED);
    for bad in [
        "version = 2\n",
        "colour = 1\n",
        "min_projects = \"2\"\n",
        "min_projects = 1\n",
        "min_projects = 101\n",
        "category_domains = [\"nosuch\"]\n",
        "require_not_recurring = 1\n",
    ] {
        catutil::write_promotion(&home, bad);
        let err = engine
            .critique(common::input("proj-a", &path))
            .await
            .unwrap_err();
        assert!(err.0.starts_with("config_invalid"), "{bad}: {}", err.0);
    }
    catutil::write_promotion(
        &home,
        "version = 1\ncategory_domains = [\"uiux\"]\nmin_projects = 5\nrequire_not_recurring = false\n",
    );
    let st = engine.status(StatusInput::default()).await.unwrap();
    assert_eq!(st["promotion"]["category_domains"], json!(["uiux"]));
    assert_eq!(st["promotion"]["min_projects"], 5);
    assert_eq!(st["promotion"]["require_not_recurring"], false);
}
