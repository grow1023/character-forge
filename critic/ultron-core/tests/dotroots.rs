//! The dot rule (review R2) and the root rule (review R1), owner decision of round 3.
mod common;

use std::os::unix::fs::symlink;
use std::path::{Component, Path};

use ultron_core::artifact::from_path;
use ultron_core::pathguard::{load_roots, root_refused};

#[test]
fn dot_parts_below_the_root_are_refused() {
    let home = common::test_home("dot-names");
    let roots = common::roots(&home);
    for rel in [
        ".pypirc",
        ".htpasswd",
        ".s3cfg",
        ".zshrc",
        ".env",
        ".gitignore",
        ".github/workflows/ci.yml",
        "src/.hidden/main.rs",
    ] {
        let file = home.join("samples").join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "x").unwrap();
        let err = from_path(&file.display().to_string(), &roots)
            .unwrap_err()
            .0;
        assert!(err.starts_with("dot_path"), "{rel}: {err}");
    }
}

#[test]
fn a_root_below_a_dot_folder_still_reads_a_normal_file() {
    let home = common::test_home("dot-root");
    let roots = common::roots(&home);
    let dotted = |p: &Path| {
        p.components()
            .any(|c| matches!(c, Component::Normal(s) if s.to_string_lossy().starts_with('.')))
    };
    assert!(
        dotted(&roots[0]),
        "the test root must sit below a folder that starts with a dot: {:?}",
        roots[0]
    );
    let path = common::sample(&home, "main.rs", "fn main() {}\n");
    assert_eq!(from_path(&path, &roots).unwrap().content, "fn main() {}\n");
}

#[test]
fn a_given_path_through_a_dot_link_still_reads_a_normal_file() {
    let home = common::test_home("dot-link");
    let roots = common::roots(&home);
    common::sample(&home, "main.rs", "fn main() {}\n");
    let link = home.join(".via-link");
    symlink(home.join("samples"), &link).unwrap();
    let given = link.join("main.rs").display().to_string();
    assert_eq!(from_path(&given, &roots).unwrap().content, "fn main() {}\n");
}

#[test]
fn broad_roots_are_refused_and_narrow_roots_accepted() {
    let user_home = Path::new(&std::env::var("HOME").unwrap())
        .canonicalize()
        .unwrap();
    let parent = user_home.parent().unwrap().to_path_buf();
    let two_parts = Path::new("/private/tmp").canonicalize().unwrap();
    for root in ["/Users", "/Volumes", "/private", "/Volumes/D:", "/"] {
        let canonical = Path::new(root).canonicalize().unwrap();
        assert!(root_refused(&canonical, Some(&user_home)), "{root}");
    }
    for root in [&parent, &two_parts, &user_home] {
        assert!(root_refused(root, Some(&user_home)), "{}", root.display());
    }
    let home = common::test_home("dot-broadroots");
    let lines = format!(
        "/Users\n/Volumes\n/private\n{}\n{}\n/Volumes/D:\n",
        parent.display(),
        two_parts.display()
    );
    std::fs::write(home.join("roots.txt"), &lines).unwrap();
    assert!(
        load_roots(&home)
            .unwrap_err()
            .0
            .starts_with("no_allowed_roots")
    );
    let samples = home.join("samples").canonicalize().unwrap();
    std::fs::write(
        home.join("roots.txt"),
        format!("{lines}{}\n", samples.display()),
    )
    .unwrap();
    assert_eq!(
        load_roots(&home).unwrap(),
        vec![samples.clone()],
        "a narrow root is accepted"
    );
    assert!(!root_refused(&samples, Some(&user_home)));
}

#[test]
fn a_deep_folder_above_the_home_folder_is_refused() {
    // With a deep home folder only the "above the home folder" rule can refuse its parent.
    let fake_home = Path::new("/srv/team/people/someone");
    let above = Path::new("/srv/team/people");
    assert!(root_refused(above, Some(fake_home)));
    assert!(root_refused(fake_home, Some(fake_home)));
    assert!(!root_refused(
        Path::new("/srv/team/people/someone/project"),
        Some(fake_home)
    ));
    assert!(!root_refused(Path::new("/srv/team/other"), Some(fake_home)));
}
