//! Operator settings in ULTRON_HOME (Phase 2 contract section 3): critics.toml and
//! projects.toml. Only a person or the orchestrator writes them; the core only reads them,
//! with the checks of trusted::read. Each section is optional; a missing value takes the
//! default of the contract (the numbers of the PRD). A value outside its range, an unknown
//! key, or a command whose first part is not an absolute path gives config_invalid.
//! Settings are read at each call, so ultron_status can report a broken file.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::input::valid_project_id;
use crate::pathguard::root_refused;
use crate::state::LoopConfig;
use crate::trusted::{self, MAX_TRUSTED_BYTES};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLimits {
    max_artifact_bytes: Option<i64>,
    max_reply_bytes: Option<i64>,
    max_request_bytes: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPass {
    score: Option<i64>,
    score_not_independent: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLoop {
    max_loops: Option<i64>,
    min_delta: Option<i64>,
    low_delta_streak: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExport {
    cmd: Vec<String>,
    timeout_sec: Option<i64>,
    on_fail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCritic {
    family: String,
    cmd: Vec<String>,
    timeout_sec: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CriticsFile {
    version: Option<i64>,
    #[serde(default)]
    limits: RawLimits,
    #[serde(default)]
    pass: RawPass,
    #[serde(default, rename = "loop")]
    loop_section: RawLoop,
    export_check: Option<RawExport>,
    #[serde(default)]
    critics: Vec<RawCritic>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    root: String,
    verify_cmd: Option<Vec<String>>,
    verify_timeout_sec: Option<i64>,
    /// The operator accepts that the verify command runs files of the project, which a worker
    /// can change, outside the pre-tool hooks of the user (contract section 3, review F3).
    verify_runs_project_code: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectsFile {
    version: Option<i64>,
    #[serde(default)]
    projects: BTreeMap<String, RawProject>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub artifact: usize,
    pub reply: usize,
    pub request: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportCheck {
    pub cmd: Vec<String>,
    pub timeout: Duration,
    pub escalate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriticSpec {
    pub family: String,
    pub cmd: Vec<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verify {
    pub cmd: Vec<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub verify: Option<Verify>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub limits: Limits,
    pub score: u8,
    pub score_not_independent: u8,
    pub max_loops: u32,
    pub min_delta: i32,
    pub low_delta_streak: u32,
    pub export_check: Option<ExportCheck>,
    pub critics: Vec<CriticSpec>,
    pub projects: BTreeMap<String, Project>,
}

fn invalid(file: &str, why: impl std::fmt::Display) -> String {
    format!("config_invalid: {file}: {why}")
}

fn ranged(
    file: &str,
    key: &str,
    v: Option<i64>,
    default: i64,
    lo: i64,
    hi: i64,
) -> Result<i64, String> {
    let v = v.unwrap_or(default);
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(invalid(file, format!("{key} must be from {lo} to {hi}")))
    }
}

fn check_cmd(file: &str, key: &str, cmd: &[String]) -> Result<Vec<String>, String> {
    match cmd.first() {
        Some(first) if Path::new(first).is_absolute() => Ok(cmd.to_vec()),
        _ => Err(invalid(
            file,
            format!("{key}: the first part must be an absolute path"),
        )),
    }
}

fn secs(n: i64) -> Duration {
    Duration::from_secs(n.unsigned_abs())
}

impl Settings {
    /// The defaults of the contract: the Phase 1 behaviour.
    pub fn defaults() -> Self {
        Self {
            limits: Limits {
                artifact: 200_000,
                reply: 200_000,
                request: 260_000,
            },
            score: 88,
            score_not_independent: 88,
            max_loops: 3,
            min_delta: 3,
            low_delta_streak: 2,
            export_check: None,
            critics: Vec::new(),
            projects: BTreeMap::new(),
        }
    }

    /// Reads critics.toml and projects.toml of home. A file that is absent gives defaults.
    pub fn load(home: &Path) -> Result<Self, String> {
        let mut s = Self::defaults();
        if let Some(text) = read_optional(home, "critics.toml")? {
            let raw: CriticsFile =
                toml::from_str(&text).map_err(|e| invalid("critics.toml", e.message()))?;
            s.apply_critics(raw)?;
        }
        if let Some(text) = read_optional(home, "projects.toml")? {
            let raw: ProjectsFile =
                toml::from_str(&text).map_err(|e| invalid("projects.toml", e.message()))?;
            s.projects = projects(raw)?;
        }
        Ok(s)
    }

    fn apply_critics(&mut self, raw: CriticsFile) -> Result<(), String> {
        const F: &str = "critics.toml";
        if raw.version.is_some_and(|v| v != 1) {
            return Err(invalid(F, "version must be 1"));
        }
        self.limits = limits(&raw.limits)?;
        let score = ranged(F, "score", raw.pass.score, 88, 0, 100)?;
        self.score = score as u8;
        self.score_not_independent = ranged(
            F,
            "score_not_independent",
            raw.pass.score_not_independent,
            score,
            0,
            100,
        )? as u8;
        let lp = &raw.loop_section;
        self.max_loops = ranged(F, "max_loops", lp.max_loops, 3, 1, 10)? as u32;
        self.min_delta = ranged(F, "min_delta", lp.min_delta, 3, 0, 100)? as i32;
        self.low_delta_streak =
            ranged(F, "low_delta_streak", lp.low_delta_streak, 2, 1, 10)? as u32;
        self.export_check = raw.export_check.map(export_check).transpose()?;
        self.critics = raw.critics.iter().map(critic).collect::<Result<_, _>>()?;
        Ok(())
    }

    /// The loop rules of one call; the pass score depends on the independence of the critic.
    pub fn loop_config(&self, independent: bool) -> LoopConfig {
        let pass_score = if independent {
            self.score
        } else {
            self.score_not_independent
        };
        LoopConfig {
            max_loops: self.max_loops,
            pass_score,
            min_delta: self.min_delta,
            low_delta_limit: self.low_delta_streak,
        }
    }

    /// Notice of the contract: with max_loops not above low_delta_streak + 1, the low-delta
    /// rule cannot end an episode before the loop limit.
    pub fn low_delta_rule(&self) -> &'static str {
        if self.max_loops <= self.low_delta_streak + 1 {
            "same loop as the limit"
        } else {
            "separate"
        }
    }
}

/// Reads home/name if a file of that name is there (a dangling link counts as there).
pub(crate) fn read_optional(home: &Path, name: &str) -> Result<Option<String>, String> {
    if !trusted::present(&home.join(name)) {
        return Ok(None);
    }
    trusted::read(home, name, MAX_TRUSTED_BYTES)
        .map(Some)
        .map_err(|e| format!("config_invalid: {e}"))
}

fn limits(l: &RawLimits) -> Result<Limits, String> {
    const F: &str = "critics.toml";
    let get = |key: &str, v: Option<i64>| ranged(F, key, v, 0, 1000, 2_000_000).map(|n| n as usize);
    Ok(Limits {
        artifact: get("max_artifact_bytes", l.max_artifact_bytes.or(Some(200_000)))?,
        reply: get("max_reply_bytes", l.max_reply_bytes.or(Some(200_000)))?,
        request: get("max_request_bytes", l.max_request_bytes.or(Some(260_000)))?,
    })
}

fn export_check(raw: RawExport) -> Result<ExportCheck, String> {
    const F: &str = "critics.toml";
    let escalate = match raw.on_fail.as_deref().unwrap_or("report") {
        "report" => false,
        "escalate" => true,
        _ => {
            return Err(invalid(
                F,
                "export_check.on_fail must be report or escalate",
            ));
        }
    };
    Ok(ExportCheck {
        cmd: check_cmd(F, "export_check.cmd", &raw.cmd)?,
        timeout: secs(ranged(
            F,
            "export_check.timeout_sec",
            raw.timeout_sec,
            30,
            1,
            3600,
        )?),
        escalate,
    })
}

fn critic(raw: &RawCritic) -> Result<CriticSpec, String> {
    const F: &str = "critics.toml";
    let family = raw.family.trim().to_lowercase();
    let ok = (1..=32).contains(&family.len())
        && family
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !ok {
        return Err(invalid(
            F,
            "critics.family must be 1 to 32 letters, digits, '-' or '_'",
        ));
    }
    Ok(CriticSpec {
        family,
        cmd: check_cmd(F, "critics.cmd", &raw.cmd)?,
        timeout: secs(ranged(
            F,
            "critics.timeout_sec",
            raw.timeout_sec,
            120,
            1,
            3600,
        )?),
    })
}

fn projects(raw: ProjectsFile) -> Result<BTreeMap<String, Project>, String> {
    const F: &str = "projects.toml";
    if raw.version.is_some_and(|v| v != 1) {
        return Err(invalid(F, "version must be 1"));
    }
    let home = std::env::var_os("HOME").and_then(|h| Path::new(&h).canonicalize().ok());
    let mut out = BTreeMap::new();
    for (id, p) in raw.projects {
        if !valid_project_id(&id) {
            return Err(invalid(
                F,
                "a project id must match ^[a-z0-9][a-z0-9-]{1,62}$",
            ));
        }
        let root = project_root(&id, &p.root, home.as_deref())?;
        if p.verify_cmd.is_some() && p.verify_runs_project_code != Some(true) {
            return Err(invalid(
                F,
                format!(
                    "projects.{id}: a verify_cmd needs the line verify_runs_project_code = true"
                ),
            ));
        }
        let verify = match (p.verify_cmd, p.verify_timeout_sec) {
            (None, None) => None,
            (Some(cmd), Some(t)) => Some(Verify {
                cmd: check_cmd(F, &format!("projects.{id}.verify_cmd"), &cmd)?,
                timeout: secs(ranged(F, "verify_timeout_sec", Some(t), 0, 1, 3600)?),
            }),
            _ => {
                return Err(invalid(
                    F,
                    format!("projects.{id}: verify_cmd and verify_timeout_sec go together"),
                ));
            }
        };
        out.insert(id, Project { root, verify });
    }
    Ok(out)
}

/// The root rule of roots.txt, plus: the given path is not a symbolic link.
fn project_root(id: &str, raw: &str, home: Option<&Path>) -> Result<PathBuf, String> {
    const F: &str = "projects.toml";
    let bad = || invalid(F, format!("projects.{id}.root is not an allowed folder"));
    let path = Path::new(raw);
    if !path.is_absolute()
        || path
            .symlink_metadata()
            .map_or(true, |m| m.file_type().is_symlink())
    {
        return Err(bad());
    }
    let canonical = path.canonicalize().map_err(|_| bad())?;
    if !canonical.is_dir() || root_refused(&canonical, home) {
        return Err(bad());
    }
    Ok(canonical)
}

pub use crate::choice::{Choice, choose_critic, worker_family};
