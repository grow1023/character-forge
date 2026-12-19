//! The store: append-only on every table, foreign keys on, data kept after a reopen.
//! The statements below must fail; they live in tests/ only.
mod common;

use rusqlite::{ErrorCode, params};
use ultron_core::store::{Store, schema::TABLES};

async fn populate(home: &std::path::Path) {
    let engine = common::engine(home);
    let defect = common::sample(home, "loader.rs", common::DEFECT);
    let first = engine
        .critique(common::input("store-test", &defect))
        .await
        .expect("first call");
    let ep = first["episode_id"].as_str().expect("episode id").to_owned();
    let finding = first["findings"][0]["id"].as_i64().expect("finding id");
    let fixed = common::sample(home, "loader-fixed.rs", common::FIXED);
    engine
        .critique(common::follow_up("store-test", &fixed, &ep, finding))
        .await
        .expect("second call");
}

fn is_constraint(err: &rusqlite::Error) -> bool {
    matches!(err, rusqlite::Error::SqliteFailure(e, _) if e.code == ErrorCode::ConstraintViolation)
}

#[tokio::test]
async fn every_table_refuses_update_and_delete() {
    let home = common::test_home("store-append-only");
    populate(&home).await;
    let store = Store::open(&home.join("store/ultron.sqlite")).expect("open");
    let c = store.conn();
    c.execute(
        "INSERT INTO promotions (flaw_pattern, rule, status, created_at) VALUES ('UnboundedInMemoryLoad', 'r', 'candidate', 0)",
        [],
    )
    .expect("insert is allowed");
    c.execute(
        "INSERT INTO category_promotions (taxonomy, category, status, projects, created_at) VALUES ('cwe-699', '1006', 'promoted', 2, 0)",
        [],
    )
    .expect("insert is allowed");
    for table in TABLES {
        let before = store.count_rows(table).expect("count");
        assert!(before > 0, "{table} needs rows for the trigger to fire");
        let upd = c.execute(
            &format!("UPDATE {table} SET created_at = created_at + 1"),
            [],
        );
        assert!(
            upd.as_ref().is_err_and(is_constraint),
            "{table}: update must fail, got {upd:?}"
        );
        let del = c.execute(&format!("DELETE FROM {table}"), []);
        assert!(
            del.as_ref().is_err_and(is_constraint),
            "{table}: delete must fail, got {del:?}"
        );
        assert_eq!(store.count_rows(table).expect("count"), before);
    }
}

#[tokio::test]
async fn data_stays_after_a_reopen() {
    let home = common::test_home("store-reopen");
    populate(&home).await;
    let store = Store::open(&home.join("store/ultron.sqlite")).expect("reopen");
    assert_eq!(store.count_rows("episodes").unwrap(), 1);
    // Two loops; each has a snapshot row and a result row (review M3).
    assert_eq!(store.count_rows("loops").unwrap(), 4);
    assert_eq!(store.count_rows("findings").unwrap(), 1);
    assert_eq!(store.count_rows("resolutions").unwrap(), 1);
    assert_eq!(store.count_rows("artifacts").unwrap(), 2);
}

#[tokio::test]
async fn foreign_keys_are_on() {
    let home = common::test_home("store-fk");
    populate(&home).await;
    let store = Store::open(&home.join("store/ultron.sqlite")).expect("open");
    let fk: i64 = store
        .conn()
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk, 1);
    let loop_id: i64 = store
        .conn()
        .query_row("SELECT MIN(id) FROM loops", [], |r| r.get(0))
        .unwrap();
    let res = store.conn().execute(
        "INSERT INTO findings (loop_id, episode_id, severity, technique, flaw_pattern, flaw_name,
         critique, proposal, created_at) VALUES (?1, ?2, 'MINOR', 'DevilsAdvocate',
         'UnboundedInMemoryLoad', 'UnboundedInMemoryLoad', 'c', 'p', 0)",
        params![loop_id, "ep-0000000000000000"],
    );
    assert!(
        res.as_ref().is_err_and(is_constraint),
        "a finding with an unknown episode must fail: {res:?}"
    );
}
