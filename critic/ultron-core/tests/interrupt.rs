//! An interrupted critique (review M3): the snapshot is stored before the critic starts; when
//! the call is cut off, the critic group is stopped, the work folder is removed, ultron_status
//! counts the episode as interrupted, and a follow-up is refused.
mod common;

use std::time::Duration;

use ultron_core::input::StatusInput;
use ultron_core::store::Store;

const PROJECT: &str = "interrupt-test";

/// The snapshot row of the cut-off call: (episode_id, state, score).
fn snapshot_row(home: &std::path::Path) -> (String, String, Option<i64>) {
    let store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    assert_eq!(store.count_rows("artifacts").unwrap(), 1);
    let sha: String = store
        .conn()
        .query_row("SELECT sha256 FROM artifacts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sha.len(), 64, "the artifact is stored with its hash");
    store
        .conn()
        .query_row("SELECT episode_id, state, score FROM loops", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap()
}

#[tokio::test]
async fn a_cut_off_critique_keeps_its_snapshot_and_refuses_a_follow_up() {
    let home = common::test_home("interrupt");
    let engine = common::engine_with(&home, Some(common::critic_cmd()), 30_000);
    let path = common::sample(&home, "slow.rs", "ULTRON_FIXTURE_SLOWCHILD\n");
    let h = home.clone();
    let reader =
        std::thread::spawn(move || common::read_slowchild_pid(&h, Duration::from_secs(10)));
    let cut = tokio::time::timeout(
        Duration::from_millis(2_500),
        engine.critique(common::input(PROJECT, &path)),
    )
    .await;
    assert!(cut.is_err(), "the call must still run when it is cut off");
    let pid = reader.join().expect("pid of the slow child");
    assert!(
        common::gone_within(pid, Duration::from_secs(3)),
        "child {pid} is still alive"
    );
    assert_eq!(common::tmp_entries(&home), 0, "the work folder is removed");

    let (episode, state, score) = snapshot_row(&home);
    assert_eq!((state.as_str(), score), ("Critique", None));

    let status = engine
        .status(StatusInput {
            project_id: Some(PROJECT.into()),
        })
        .await
        .unwrap();
    assert_eq!(
        (status["interrupted"].as_u64(), status["running"].as_u64()),
        (Some(1), Some(0))
    );

    let err = engine
        .critique(common::follow_up(PROJECT, &path, &episode, 1))
        .await
        .unwrap_err();
    assert!(
        err.0.starts_with("interrupted") && err.0.contains("start a new episode"),
        "{}",
        err.0
    );
}
