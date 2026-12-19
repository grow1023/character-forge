//! Shared test helpers. Test folders live below ~/.ultron-d/.tmp only; no test starts a model,
//! uses the network or plays sound. The critic is tests/fixtures/fake-critic.mjs.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ultron_core::config::Config;
use ultron_core::engine::Engine;
use ultron_core::input::{CritiqueInput, ResolutionInput};
use ultron_core::timeutil::now_nanos;

pub const NODE_DEFAULT: &str = "node";
pub const ONTO_CHECK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/onto_check.py");
pub const DEFECT: &str = "// ULTRON_FIXTURE_DEFECT\nfn load_all() -> Vec<Row> { db.all() }\n";
pub const FIXED: &str =
    "// ULTRON_FIXTURE_FIXED\nfn load_page(limit: usize) -> Vec<Row> { db.page(limit) }\n";

/// Absolute path of node: ULTRON_TEST_NODE, else the first `node` on PATH.
/// The critic config needs an absolute path, so a missing node fails the test.
pub fn node() -> String {
    if let Ok(p) = std::env::var("ULTRON_TEST_NODE") {
        return p;
    }
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(NODE_DEFAULT))
                .find(|p| p.is_file())
        })
        .map(|p| p.to_string_lossy().into_owned())
        .expect("node not found: install Node.js or set ULTRON_TEST_NODE")
}

pub fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-critic.mjs")
}

/// ~/.ultron-d/.tmp/ultron-core-tests. Created one level deep: a missing ~/.ultron-d/.tmp fails.
pub fn tmp_root() -> PathBuf {
    let home = std::env::var("HOME").expect("HOME is set");
    let root = PathBuf::from(home).join(".ultron-d/.tmp/ultron-core-tests");
    ultron_core::config::ensure_child_dir(&root).expect("test root below ~/.ultron-d/.tmp");
    root
}

pub fn unique(name: &str) -> PathBuf {
    tmp_root().join(format!("{name}-{}-{}", std::process::id(), now_nanos()))
}

/// A new ULTRON_HOME with samples/ and a roots.txt that allows samples/ only. The test
/// writes roots.txt; the core never does.
pub fn test_home(name: &str) -> PathBuf {
    let p = unique(name);
    std::fs::create_dir(&p).expect("create test home");
    std::fs::create_dir(p.join("samples")).expect("create samples");
    let roots = format!("# test root\n{}\n", p.join("samples").display());
    std::fs::write(p.join("roots.txt"), roots).expect("write roots.txt");
    p
}

/// The roots of a test home, as the core reads them.
pub fn roots(home: &Path) -> Vec<PathBuf> {
    ultron_core::pathguard::load_roots(home).expect("roots")
}

/// True when a process with this id exists (ps exit code).
pub fn alive(pid: u32) -> bool {
    let mut cmd = Command::new("/bin/ps");
    cmd.args(["-p", &pid.to_string(), "-o", "pid="]);
    output_within(cmd, Duration::from_secs(5)).status.success()
}

/// Polls home/tmp until a critic work folder holds slowchild.pid; returns that process id.
pub fn read_slowchild_pid(home: &Path, limit: Duration) -> u32 {
    let started = Instant::now();
    loop {
        let found = std::fs::read_dir(home.join("tmp")).ok().and_then(|dirs| {
            dirs.filter_map(Result::ok)
                .filter_map(|d| std::fs::read_to_string(d.path().join("slowchild.pid")).ok())
                .find_map(|t| t.trim().parse::<u32>().ok())
        });
        if let Some(pid) = found {
            return pid;
        }
        assert!(
            started.elapsed() < limit,
            "slowchild.pid did not appear within {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until the process is gone, at most limit.
pub fn gone_within(pid: u32, limit: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !alive(pid)
}

/// Number of entries in home/tmp (critic work folders).
pub fn tmp_entries(home: &Path) -> usize {
    std::fs::read_dir(home.join("tmp"))
        .map(|d| d.count())
        .unwrap_or(0)
}

pub fn critic_cmd() -> Vec<String> {
    vec![node(), fixture().display().to_string()]
}

pub fn engine_with(home: &Path, cmd: Option<Vec<String>>, timeout_ms: u64) -> Engine {
    let cfg = Config::new(
        home.to_path_buf(),
        cmd,
        Duration::from_millis(timeout_ms),
        None,
    )
    .expect("config");
    Engine::open(cfg).expect("engine")
}

pub fn engine(home: &Path) -> Engine {
    engine_with(home, Some(critic_cmd()), 20_000)
}

pub fn sample(home: &Path, name: &str, text: &str) -> String {
    let dir = home.join("samples");
    let _ = std::fs::create_dir(&dir);
    let p = dir.join(name);
    std::fs::write(&p, text).expect("write sample");
    p.display().to_string()
}

pub fn input(project: &str, path: &str) -> CritiqueInput {
    CritiqueInput {
        project_id: project.to_owned(),
        artifact_path: Some(path.to_owned()),
        prd_intent: "Load store rows without unbounded memory.".to_owned(),
        worker_agent: "test-agent".to_owned(),
        domain: Some("code".to_owned()),
        ..CritiqueInput::default()
    }
}

pub fn follow_up(project: &str, path: &str, episode: &str, finding: i64) -> CritiqueInput {
    CritiqueInput {
        episode_id: Some(episode.to_owned()),
        resolutions: Some(vec![ResolutionInput {
            finding_id: finding,
            decision: "accepted".to_owned(),
            reason: "Paged reads with LIMIT replace the full load.".to_owned(),
        }]),
        ..input(project, path)
    }
}

/// Waits for a started child at most limit, then kills it and fails the test
/// (PRD section 12: every wait in a test has a limit).
pub fn output_within(mut cmd: Command, limit: Duration) -> std::process::Output {
    use std::io::Read;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            buf
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            panic!("child did not finish within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    std::process::Output {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    }
}

/// Runs onto_check.py with python3 -I. A missing python3 fails the test; there is no skip.
pub fn onto_check(file: &Path) -> (i32, String) {
    let mut cmd = Command::new("python3");
    cmd.args(["-I", ONTO_CHECK]).arg(file);
    let out = output_within(cmd, Duration::from_secs(10));
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.code().unwrap_or(-1), text)
}

/// Absolute path of a fixture below tests/fixtures.
pub fn fixture_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

/// The fixture folder of the router (router.toml and 12 technique files).
pub fn critics_fixture() -> PathBuf {
    fixture_path("critics")
}

/// An engine with every setting given: critic command, time limit, critics folder, family.
pub fn engine_full(
    home: &Path,
    cmd: Option<Vec<String>>,
    timeout_ms: u64,
    critics_dir: Option<PathBuf>,
    family: &str,
) -> Engine {
    let cfg = Config::new(
        home.to_path_buf(),
        cmd,
        Duration::from_millis(timeout_ms),
        critics_dir,
    )
    .expect("config")
    .with_family(family);
    Engine::open(cfg).expect("engine")
}

/// A shell critic or registered program: /bin/sh with a fixture script and its arguments.
pub fn sh(script: &str, args: &[&str]) -> Vec<String> {
    let mut cmd = vec![
        "/bin/sh".to_owned(),
        fixture_path("scripts").join(script).display().to_string(),
    ];
    cmd.extend(args.iter().map(|a| (*a).to_owned()));
    cmd
}

/// TOML text of a command list.
pub fn toml_cmd(cmd: &[String]) -> String {
    let parts: Vec<String> = cmd.iter().map(|c| format!("{c:?}")).collect();
    format!("[{}]", parts.join(", "))
}

/// Copies a folder tree (regular files only) into a new folder.
pub fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// Reads a pid file written by stay.sh, waiting at most limit.
pub fn read_pid_file(file: &Path, limit: Duration) -> u32 {
    let started = Instant::now();
    loop {
        if let Some(pid) = std::fs::read_to_string(file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return pid;
        }
        assert!(
            started.elapsed() < limit,
            "pid file did not appear within {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
