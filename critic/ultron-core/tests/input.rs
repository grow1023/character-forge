//! Artifact path rules (review M1): allowed roots, secret-like parts, hard links, size.
//! A refused call writes nothing.
mod common;

use ultron_core::artifact::{MAX_ARTIFACT_BYTES, from_diff, from_path, secret_like};
use ultron_core::input::{CritiqueInput, valid_project_id};
use ultron_core::pathguard::load_roots;
use ultron_core::store::Store;

#[test]
fn artifact_size_limit() {
    let home = common::test_home("input-size");
    let roots = common::roots(&home);
    let ok = common::sample(&home, "fits.txt", &"a".repeat(MAX_ARTIFACT_BYTES));
    assert_eq!(from_path(&ok, &roots).unwrap().bytes, MAX_ARTIFACT_BYTES);
    let big = common::sample(&home, "big.txt", &"a".repeat(MAX_ARTIFACT_BYTES + 1));
    assert!(from_path(&big, &roots).unwrap_err().0.contains("200000"));
    assert!(from_diff(&"d".repeat(MAX_ARTIFACT_BYTES + 1)).is_err());
    assert!(from_diff(&"d".repeat(MAX_ARTIFACT_BYTES)).is_ok());
}

const SECRET_FILES: &[&str] = &[
    "password.txt",
    "passwords.csv",
    "Passwd",
    "api_key.txt",
    "apikey.txt",
    "my-api-key.txt",
    "service-account.json",
    "serviceAccountKey.json",
    "terraform.tfstate",
    "terraform.tfstate.backup",
    ".bash_history",
    ".zsh_history",
    "private-key.txt",
    "my_private_ssh_key",
    "wallet.dat",
    "WALLET.DAT",
    "hosts.yml",
    ".env",
    ".env.local",
    ".envrc",
    "env.production",
    "server.pem",
    "tls.KEY",
    "cert.p12",
    "cert.pfx",
    "keystore.jks",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "id_rsa.pub",
    "api_token.txt",
    "MySecret.md",
    "credentials.json",
    "oauth_creds.json",
    "auth.json",
    ".npmrc",
    ".netrc",
    ".pgpass",
    "kubeconfig",
    "cookies.txt",
    "Cookies",
    ".claude.json",
    "data.sqlite",
    "ultron.SQLITE",
    "AUTH.JSON",
    ".NETRC",
    "Env.dev",
];

/// A part below the root that starts with a dot is refused by the dot rule first (review R2);
/// every other secret-like name by the secret rule.
fn expected_code(rel: &str) -> &'static str {
    if rel.starts_with('.') {
        "dot_path"
    } else {
        "secret_like_path"
    }
}

#[test]
fn each_secret_file_name_group_is_refused() {
    let home = common::test_home("input-names");
    let roots = common::roots(&home);
    for &name in SECRET_FILES {
        assert!(secret_like(name), "{name}");
        let path = common::sample(&home, name, "x");
        let err = from_path(&path, &roots).unwrap_err().0;
        assert!(err.starts_with(expected_code(name)), "{name}: {err}");
    }
    for name in [
        "main.rs",
        "keyboard.md",
        "README.md",
        "environment.txt",
        "config",
        "identity.md",
        "private_notes.md",
        "key_private.md",
        "history.md",
        "github.md",
        "hosts.yaml.md",
    ] {
        assert!(!secret_like(name), "{name}");
        let path = common::sample(&home, name, "x");
        assert!(from_path(&path, &roots).is_ok(), "{name}");
    }
}

#[test]
fn each_secret_folder_name_is_refused() {
    let home = common::test_home("input-folders");
    let roots = common::roots(&home);
    for (i, dir) in [
        ".ssh", ".aws", ".gnupg", ".kube", "secrets", "SECRETS", ".SSH", ".git", ".GIT", ".docker",
        "gh", "GH",
    ]
    .iter()
    .enumerate()
    {
        // One parent per case: the macOS file system ignores case in names.
        let folder = home.join("samples").join(format!("case{i}")).join(dir);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config");
        std::fs::write(&file, "x").unwrap();
        let err = from_path(&file.display().to_string(), &roots)
            .unwrap_err()
            .0;
        assert!(err.starts_with(expected_code(dir)), "{dir}: {err}");
    }
}

#[test]
fn review_paths_inside_a_root_are_refused() {
    let home = common::test_home("input-reviewpaths");
    let roots = common::roots(&home);
    for rel in [
        ".config/gh/hosts.yml",
        ".docker/config.json",
        ".git/config",
        "config/gh/hosts.yml",
        "conf/hosts.yml",
    ] {
        let file = home.join("samples").join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "x").unwrap();
        let err = from_path(&file.display().to_string(), &roots)
            .unwrap_err()
            .0;
        assert!(err.starts_with(expected_code(rel)), "{rel}: {err}");
    }
}

#[test]
fn file_system_root_and_home_are_refused_as_roots() {
    let home = common::test_home("input-badroots");
    let user_home = std::env::var("HOME").unwrap();
    std::fs::write(
        home.join("roots.txt"),
        format!("/\n{user_home}\n{user_home}/\n"),
    )
    .unwrap();
    let err = load_roots(&home).unwrap_err().0;
    assert!(err.starts_with("no_allowed_roots"), "{err}");
    let samples = home.join("samples");
    std::fs::write(
        home.join("roots.txt"),
        format!("/\n{user_home}\n{}\n", samples.display()),
    )
    .unwrap();
    let roots = load_roots(&home).unwrap();
    assert_eq!(
        roots,
        vec![samples.canonicalize().unwrap()],
        "only the valid line stays"
    );
}

#[test]
fn a_link_to_a_secret_name_is_refused() {
    let home = common::test_home("input-symlink");
    let roots = common::roots(&home);
    let target = common::sample(&home, "id_ed25519", "x");
    let link = home.join("samples/notes.txt");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let err = from_path(&link.display().to_string(), &roots)
        .unwrap_err()
        .0;
    assert!(err.starts_with("secret_like_path"), "{err}");
}

#[test]
fn a_hard_link_is_refused() {
    let home = common::test_home("input-hardlink");
    let roots = common::roots(&home);
    let original = common::sample(&home, "plain.rs", "fn main() {}\n");
    let link = home.join("samples/notes.txt");
    std::fs::hard_link(&original, &link).unwrap();
    let err = from_path(&link.display().to_string(), &roots)
        .unwrap_err()
        .0;
    assert!(err.starts_with("multiple_links"), "{err}");
    assert!(
        from_path(&original, &roots)
            .unwrap_err()
            .0
            .starts_with("multiple_links")
    );
}

#[test]
fn a_path_outside_the_roots_is_refused() {
    let home = common::test_home("input-outside");
    let roots = common::roots(&home);
    let outside = home.join("elsewhere.rs");
    std::fs::write(&outside, "fn main() {}\n").unwrap();
    let err = from_path(&outside.display().to_string(), &roots)
        .unwrap_err()
        .0;
    assert!(err.starts_with("outside_allowed_roots"), "{err}");
    let escape = format!("{}/samples/../elsewhere.rs", home.display());
    assert!(
        from_path(&escape, &roots)
            .unwrap_err()
            .0
            .starts_with("outside_allowed_roots")
    );
    let link = home.join("samples/inside.rs");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let err = from_path(&link.display().to_string(), &roots)
        .unwrap_err()
        .0;
    assert!(
        err.starts_with("outside_allowed_roots"),
        "a link out of the root: {err}"
    );
}

#[tokio::test]
async fn no_roots_file_refuses_paths_but_diff_works() {
    let home = common::test_home("input-noroots");
    std::fs::remove_file(home.join("roots.txt")).unwrap();
    assert!(
        load_roots(&home)
            .unwrap_err()
            .0
            .starts_with("no_allowed_roots")
    );
    std::fs::write(
        home.join("roots.txt"),
        "# only a comment\nrelative/path\n/no/such/folder\n",
    )
    .unwrap();
    assert!(
        load_roots(&home)
            .unwrap_err()
            .0
            .starts_with("no_allowed_roots")
    );
    let path = common::sample(&home, "plain.rs", "ULTRON_FIXTURE_FIXED\n");
    let engine = common::engine(&home);
    let err = engine
        .critique(common::input("input-test", &path))
        .await
        .unwrap_err();
    assert!(err.0.starts_with("no_allowed_roots"), "{}", err.0);
    let by_diff = CritiqueInput {
        artifact_path: None,
        diff: Some("ULTRON_FIXTURE_FIXED".into()),
        ..common::input("input-test", &path)
    };
    assert_eq!(engine.critique(by_diff).await.unwrap()["state"], "Passed");
    assert!(
        !std::fs::read_to_string(home.join("roots.txt"))
            .unwrap()
            .contains("samples"),
        "the core never writes roots.txt"
    );
}

#[test]
fn path_must_be_absolute_and_a_regular_file() {
    let home = common::test_home("input-path");
    let roots = common::roots(&home);
    assert!(from_path("relative/file.rs", &roots).is_err());
    let dir = home.join("samples/sub");
    std::fs::create_dir(&dir).unwrap();
    assert!(
        from_path(&dir.display().to_string(), &roots)
            .unwrap_err()
            .0
            .contains("regular file")
    );
    assert!(
        from_path(
            &home.join("samples/missing.rs").display().to_string(),
            &roots
        )
        .is_err()
    );
}

#[test]
fn project_id_pattern() {
    for ok in ["ab", "ultron-core", "a1", &"a".repeat(63)] {
        assert!(valid_project_id(ok), "{ok}");
    }
    for bad in ["a", "-ab", "Ab", "a_b", "a b", &"a".repeat(64), "ü-x"] {
        assert!(!valid_project_id(bad), "{bad}");
    }
}

#[test]
fn no_tool_input_takes_a_command() {
    let schema = serde_json::to_string(&schemars::schema_for!(CritiqueInput)).unwrap();
    assert!(!schema.contains("\"command\""));
    let with_command = serde_json::json!({
        "project_id": "ab", "diff": "x", "prd_intent": "i", "worker_agent": "w", "command": "rm -rf /"
    });
    assert!(serde_json::from_value::<CritiqueInput>(with_command).is_err());
}

#[tokio::test]
async fn refused_calls_write_nothing() {
    let home = common::test_home("input-nowrite");
    let engine = common::engine(&home);
    let secret = common::sample(&home, ".env", "KEY=1");
    let big = common::sample(&home, "big.txt", &"a".repeat(MAX_ARTIFACT_BYTES + 1));
    let calls = [
        common::input("input-test", &secret),
        common::input("input-test", &big),
        common::input("Bad_Project", &big),
        CritiqueInput {
            diff: Some("x".into()),
            ..common::input("input-test", &big)
        },
        CritiqueInput {
            domain: Some("finance".into()),
            ..common::input("input-test", &big)
        },
    ];
    for call in calls {
        assert!(engine.critique(call).await.is_err());
    }
    let store = Store::open(&home.join("store/ultron.sqlite")).unwrap();
    for table in ["projects", "episodes", "artifacts", "loops"] {
        assert_eq!(store.count_rows(table).unwrap(), 0, "{table}");
    }
}
