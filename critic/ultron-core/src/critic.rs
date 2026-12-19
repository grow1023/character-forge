//! Runs the critic program of ULTRON_CRITIC_CMD and checks its reply (critic contract).
//! Only that program is started. It gets a new empty work folder below ULTRON_HOME/tmp,
//! a reduced environment, the request on stdin, a time limit (crit.request-timeouts) and a
//! capped read of stdout (crit.input-size-cap). Its stderr goes to null so that neither the
//! protocol stream nor the log can receive artifact text (crit.stdout-clean). It runs in its
//! own process group; the group is stopped on the time limit and after the critic exits.
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::io::{AsyncRead, AsyncWriteExt};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};

use crate::config::ensure_child_dir;
use crate::procgroup::{RunGuard, read_into};
use crate::taxonomy::EpisodeTaxonomy;

pub const MAX_REPLY_BYTES: usize = 200_000;
const PASS_ENV: [&str; 4] = ["PATH", "HOME", "LANG", "LC_ALL"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    NotConfigured,
    Timeout,
    Exit,
    Malformed,
    /// Not in the contract: the program could not be started or its work folder made.
    Spawn,
}

impl FailReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "critic_not_configured",
            Self::Timeout => "critic_timeout",
            Self::Exit => "critic_exit",
            Self::Malformed => "critic_malformed",
            Self::Spawn => "critic_spawn",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Critical,
    Major,
    Minor,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "CRITICAL",
            Self::Major => "MAJOR",
            Self::Minor => "MINOR",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "CRITICAL" => Some(Self::Critical),
            "MAJOR" => Some(Self::Major),
            "MINOR" => Some(Self::Minor),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub technique: String,
    pub flaw_pattern: String,
    pub critique: String,
    pub proposal: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub score: u8,
    pub score_parts: [u8; 3],
    pub findings: Vec<Finding>,
    /// The category of each finding of the reply, by index (Phase 3 contract section 3). A
    /// finding that the core adds later (System) has no entry.
    pub categories: Vec<Option<String>>,
}

impl Reply {
    pub fn count(&self, severity: Severity) -> u32 {
        self.findings
            .iter()
            .filter(|f| f.severity == severity)
            .count() as u32
    }
}

pub struct CriticRun<'a> {
    pub cmd: Option<&'a [String]>,
    pub tmp_dir: &'a Path,
    pub work_name: &'a str,
    pub request: &'a str,
    pub limit: Duration,
    pub techniques: &'a [String],
    /// max_reply_bytes of the settings (default MAX_REPLY_BYTES).
    pub max_reply: usize,
}

/// After the direct child exits, other processes of the group may still hold stdout open.
/// The core reads what is there for this long, then stops the group.
const AFTER_EXIT_GRACE: Duration = Duration::from_millis(500);

pub async fn run(job: CriticRun<'_>) -> Result<Reply, FailReason> {
    let Some((program, args)) = job.cmd.and_then(|c| c.split_first()) else {
        return Err(FailReason::NotConfigured);
    };
    ensure_child_dir(job.tmp_dir).map_err(|_| FailReason::Spawn)?;
    let work = job.tmp_dir.join(job.work_name);
    std::fs::create_dir(&work).map_err(|_| FailReason::Spawn)?;
    let mut guard = RunGuard::new(work.clone());
    let result = spawn_and_read(
        program,
        args,
        &work,
        job.request,
        (job.limit, job.max_reply),
        &mut guard,
    )
    .await;
    drop(guard); // stops the whole group and removes the work folder
    parse_reply_max(&result?, job.techniques, job.max_reply)
}

fn command(program: &str, args: &[String], work: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args).current_dir(work).env_clear();
    for key in PASS_ENV {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("TMPDIR", work);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    cmd
}

async fn spawn_and_read(
    program: &str,
    args: &[String],
    work: &Path,
    request: &str,
    (limit, max_reply): (Duration, usize),
    guard: &mut RunGuard,
) -> Result<Vec<u8>, FailReason> {
    let deadline = Instant::now() + limit;
    let mut child = command(program, args, work)
        .spawn()
        .map_err(|_| FailReason::Spawn)?;
    guard.pgid = child.id();
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(FailReason::Spawn);
    };
    let bytes = request.as_bytes().to_vec();
    let writer = tokio::spawn(async move {
        // A critic that stops reading early must not block us; write errors are ignored.
        let _ = stdin.write_all(&bytes).await;
        let _ = stdin.shutdown().await;
    });
    let mut buf = Vec::new();
    let result = collect(&mut child, &mut stdout, &mut buf, (deadline, max_reply)).await;
    writer.abort();
    guard.stop_group();
    if result.is_err() {
        // Reap the direct child after the group kill; bounded so that no wait is endless.
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    }
    result.map(|()| buf)
}

/// Waits for the reply until the deadline. The reply ends at end of file, or, when the
/// direct child exits first, after a short grace read of what is already there.
async fn collect(
    child: &mut Child,
    stdout: &mut ChildStdout,
    buf: &mut Vec<u8>,
    (deadline, max_reply): (Instant, usize),
) -> Result<(), FailReason> {
    let read = read_into(stdout, buf, max_reply);
    tokio::pin!(read);
    let mut eof: Option<std::io::Result<bool>> = None;
    let status = tokio::select! {
        r = &mut read => { eof = Some(r); None }
        st = child.wait() => Some(st),
        _ = sleep_until(deadline) => return Err(FailReason::Timeout),
    };
    if let Some(r) = &eof {
        match r {
            Ok(true) => return Err(FailReason::Malformed),
            Err(_) => return Err(FailReason::Exit),
            Ok(false) => {}
        }
    }
    let status = match status {
        Some(st) => st,
        None => timeout_at(deadline, child.wait())
            .await
            .map_err(|_| FailReason::Timeout)?,
    };
    if eof.is_none() {
        match timeout(AFTER_EXIT_GRACE, &mut read).await {
            Ok(Ok(true)) => return Err(FailReason::Malformed),
            Ok(Err(_)) => return Err(FailReason::Exit),
            Ok(Ok(false)) | Err(_) => {}
        }
    }
    match status {
        Ok(st) if st.success() => Ok(()),
        _ => Err(FailReason::Exit),
    }
}

/// Reads at most limit bytes. Returns None when the source has more than limit bytes.
pub async fn read_capped<R: AsyncRead + Unpin>(
    src: &mut R,
    limit: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    let over = read_into(src, &mut buf, limit).await?;
    Ok(if over { None } else { Some(buf) })
}

/// Checks a reply against the contract rules. Any break gives critic_malformed.
pub fn parse_reply(bytes: &[u8], techniques: &[String]) -> Result<Reply, FailReason> {
    parse_reply_max(bytes, techniques, MAX_REPLY_BYTES)
}

/// parse_reply with the reply limit of the settings.
pub fn parse_reply_max(
    bytes: &[u8],
    techniques: &[String],
    max: usize,
) -> Result<Reply, FailReason> {
    use FailReason::Malformed;
    if bytes.len() > max {
        return Err(Malformed);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Malformed)?;
    let value: Value = serde_json::from_str(text.trim()).map_err(|_| Malformed)?;
    let obj = value.as_object().ok_or(Malformed)?;
    let score = percent(obj.get("score"))?;
    let parts = obj
        .get("score_parts")
        .and_then(Value::as_object)
        .ok_or(Malformed)?;
    let mut score_parts = [0u8; 3];
    for (slot, key) in score_parts
        .iter_mut()
        .zip(["prd_alignment", "robustness", "completeness"])
    {
        *slot = percent(parts.get(key))?;
    }
    let list = obj
        .get("findings")
        .and_then(Value::as_array)
        .ok_or(Malformed)?;
    let findings = list
        .iter()
        .map(|f| parse_finding(f, techniques))
        .collect::<Result<Vec<_>, _>>()?;
    let categories = list
        .iter()
        .map(|f| f.get("category").and_then(Value::as_str).map(str::to_owned))
        .collect();
    Ok(Reply {
        score,
        score_parts,
        findings,
        categories,
    })
}

/// The category check of Phase 3 (contract section 3). With the stored list of an episode,
/// each finding must carry a category equal to one id or to one whole line "<id>: <name>" of
/// the list; the id is kept. Each other value gives critic_malformed. With no taxonomy the
/// categories of the reply are ignored and dropped, so nothing of them is stored.
pub fn check_categories(
    mut reply: Reply,
    list: Option<&EpisodeTaxonomy>,
) -> Result<Reply, FailReason> {
    let Some(list) = list else {
        reply.categories.clear();
        return Ok(reply);
    };
    if reply.categories.len() != reply.findings.len() {
        return Err(FailReason::Malformed);
    }
    let ids = reply
        .categories
        .iter()
        .map(|c| {
            c.as_deref()
                .and_then(|v| list.category_id(v))
                .map(|id| Some(id.to_owned()))
                .ok_or(FailReason::Malformed)
        })
        .collect::<Result<Vec<_>, _>>()?;
    reply.categories = ids;
    Ok(reply)
}

fn percent(v: Option<&Value>) -> Result<u8, FailReason> {
    match v.and_then(Value::as_u64) {
        Some(n) if n <= 100 => Ok(n as u8),
        _ => Err(FailReason::Malformed),
    }
}

fn text_field(obj: &Map<String, Value>, key: &str) -> Result<String, FailReason> {
    match obj.get(key).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.to_owned()),
        _ => Err(FailReason::Malformed),
    }
}

/// ^[A-Z][A-Za-z0-9]{2,63}$
pub fn valid_flaw_pattern(name: &str) -> bool {
    let b = name.as_bytes();
    (3..=64).contains(&b.len())
        && b[0].is_ascii_uppercase()
        && b.iter().all(u8::is_ascii_alphanumeric)
}

fn parse_finding(v: &Value, techniques: &[String]) -> Result<Finding, FailReason> {
    use FailReason::Malformed;
    let obj = v.as_object().ok_or(Malformed)?;
    let severity = obj
        .get("severity")
        .and_then(Value::as_str)
        .and_then(Severity::parse)
        .ok_or(Malformed)?;
    let technique = text_field(obj, "technique")?;
    // System is reserved for the findings of the core (Phase 2 contract section 4).
    if technique == crate::router::SYSTEM_TECHNIQUE || !techniques.contains(&technique) {
        return Err(Malformed);
    }
    let flaw_pattern = text_field(obj, "flaw_pattern")?;
    if !valid_flaw_pattern(&flaw_pattern) {
        return Err(Malformed);
    }
    let target = match obj.get("target") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err(Malformed),
    };
    Ok(Finding {
        severity,
        technique,
        flaw_pattern,
        critique: text_field(obj, "critique")?,
        proposal: text_field(obj, "proposal")?,
        target,
    })
}
