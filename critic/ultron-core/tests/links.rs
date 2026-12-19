//! Symbolic links inside ULTRON_HOME are refused (review MINOR 1): store/, tmp/, exports/,
//! exports/<project> and the store file. No write reaches the link target.
mod common;

use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use ultron_core::config::Config;

fn config(home: &Path) -> Result<Config, String> {
    Config::new(home.to_path_buf(), None, Duration::from_secs(1), None).map_err(|e| e.to_string())
}

fn outside(name: &str) -> std::path::PathBuf {
    let dir = common::unique(name);
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn store_and_tmp_as_links_are_refused() {
    for sub in ["store", "tmp", "exports"] {
        let home = common::test_home(&format!("links-{sub}"));
        let target = outside(&format!("links-{sub}-target"));
        symlink(&target, home.join(sub)).unwrap();
        let err = config(&home).expect_err("a link must be refused");
        assert!(err.contains(sub) && err.contains("symbolic link"), "{err}");
        assert_eq!(
            std::fs::read_dir(&target).unwrap().count(),
            0,
            "nothing written through the link"
        );
    }
}

#[test]
fn the_store_file_as_a_link_is_refused() {
    let home = common::test_home("links-storefile");
    let target = outside("links-storefile-target");
    std::fs::create_dir(home.join("store")).unwrap();
    symlink(target.join("db.sqlite"), home.join("store/ultron.sqlite")).unwrap();
    let cfg = config(&home).unwrap();
    assert!(ultron_core::engine::Engine::open(cfg).is_err());
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
}

#[tokio::test]
async fn an_export_folder_as_a_link_is_refused() {
    let home = common::test_home("links-export");
    let target = outside("links-export-target");
    let engine = common::engine(&home);
    symlink(&target, home.join("exports/links-test")).unwrap();
    let path = common::sample(&home, "loader.rs", common::FIXED);
    let out = engine
        .critique(common::input("links-test", &path))
        .await
        .unwrap();
    assert_eq!(out["state"], "Passed");
    assert!(out["export_error"].is_string(), "{out}");
    assert!(out.get("export_path").is_none());
    assert_eq!(
        std::fs::read_dir(&target).unwrap().count(),
        0,
        "nothing written through the link"
    );
}
