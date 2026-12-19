//! The checks of trusted::read for each new file (Phase 2 contract section 3, lessons of the
//! Phase 1 review): a link, a hard link, the size limit, a technique file or the techniques
//! folder as a link.
mod common;

use std::os::unix::fs::symlink;

use ultron_core::router::RouterMode;
use ultron_core::settings::Settings;

#[test]
fn a_hard_link_and_a_file_above_65536_bytes_are_refused() {
    let home = common::test_home("trusted-hard");
    let real = home.join("real.toml");
    std::fs::write(&real, "version = 1\n").unwrap();
    std::fs::hard_link(&real, home.join("critics.toml")).unwrap();
    assert!(Settings::load(&home).unwrap_err().contains("hard link"));
    let big = common::test_home("trusted-big");
    let text = format!("version = 1\n#{}\n", "x".repeat(65_536));
    std::fs::write(big.join("critics.toml"), text).unwrap();
    assert!(
        Settings::load(&big)
            .unwrap_err()
            .contains("larger than 65536")
    );
    let fits = common::test_home("trusted-fits");
    std::fs::write(
        fits.join("critics.toml"),
        format!("version = 1\n#{}\n", "x".repeat(60_000)),
    )
    .unwrap();
    assert!(Settings::load(&fits).is_ok());
}

#[test]
fn projects_toml_as_a_link_is_refused() {
    let home = common::test_home("trusted-projects");
    let real = home.join("real.toml");
    std::fs::write(&real, "version = 1\n").unwrap();
    symlink(&real, home.join("projects.toml")).unwrap();
    let err = Settings::load(&home).unwrap_err();
    assert!(
        err.starts_with("config_invalid") && err.contains("symbolic link"),
        "{err}"
    );
}

fn critics_copy(name: &str) -> std::path::PathBuf {
    let dir = common::unique(name);
    common::copy_tree(&common::critics_fixture(), &dir);
    dir
}

#[test]
fn a_technique_file_as_a_link_is_refused() {
    let dir = critics_copy("trusted-tech-link");
    let outside = common::unique("trusted-tech-outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("Scamper.md"), "Outside text.\n").unwrap();
    std::fs::remove_file(dir.join("techniques/Scamper.md")).unwrap();
    symlink(
        outside.join("Scamper.md"),
        dir.join("techniques/Scamper.md"),
    )
    .unwrap();
    let err = RouterMode::load(Some(&dir)).unwrap_err();
    assert!(
        err.starts_with("router_invalid") && err.contains("symbolic link"),
        "{err}"
    );
}

#[test]
fn the_techniques_folder_as_a_link_is_refused() {
    let dir = critics_copy("trusted-tdir-link");
    let outside = common::unique("trusted-tdir-outside");
    std::fs::rename(dir.join("techniques"), &outside).unwrap();
    symlink(&outside, dir.join("techniques")).unwrap();
    let err = RouterMode::load(Some(&dir)).unwrap_err();
    assert!(
        err.starts_with("router_invalid") && err.contains("symbolic link"),
        "{err}"
    );
}

#[test]
fn a_technique_hard_link_and_a_large_technique_are_refused() {
    let dir = critics_copy("trusted-tech-hard");
    let other = common::unique("trusted-tech-hard-other");
    std::fs::create_dir(&other).unwrap();
    std::fs::hard_link(dir.join("techniques/RedTeam.md"), other.join("RedTeam.md")).unwrap();
    assert!(
        RouterMode::load(Some(&dir))
            .unwrap_err()
            .contains("hard link")
    );
    let dir = critics_copy("trusted-tech-big");
    std::fs::write(dir.join("techniques/RedTeam.md"), "x".repeat(65_537)).unwrap();
    assert!(
        RouterMode::load(Some(&dir))
            .unwrap_err()
            .contains("larger than 65536")
    );
}
