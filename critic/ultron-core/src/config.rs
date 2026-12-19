//! Runtime configuration, read once from the environment.
//! ULTRON_HOME must name an existing folder. The core never creates it (PRD section 7):
//! if the D drive is gone, writing to the internal disk instead would be wrong.
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default critic time limit (critic contract: 120000 ms).
pub const DEFAULT_CRITIC_TIMEOUT_MS: u64 = 120_000;
const MAX_CRITIC_TIMEOUT_MS: u64 = 3_600_000;

#[derive(Debug, Clone)]
pub struct Config {
    pub home: PathBuf,
    /// Program and arguments of ULTRON_CRITIC_CMD, split on spaces. None: not configured.
    pub critic_cmd: Option<Vec<String>>,
    pub critic_timeout: Duration,
    /// ULTRON_CRITICS_DIR: folder with router.toml and techniques/<id>.md. Optional.
    pub critics_dir: Option<PathBuf>,
    /// ULTRON_CRITIC_FAMILY: family of the ULTRON_CRITIC_CMD critic (default "env").
    pub critic_family: String,
}

/// Messages never contain the value of a variable.
#[derive(Debug)]
pub enum ConfigError {
    HomeNotSet,
    HomeMissing,
    Subdir(&'static str, io::Error),
    BadTimeout,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HomeNotSet => write!(f, "ULTRON_HOME is not set"),
            Self::HomeMissing => write!(
                f,
                "ULTRON_HOME is not an absolute path of an existing folder; it is not created"
            ),
            Self::Subdir(name, err) => {
                write!(f, "cannot prepare {name}/ in ULTRON_HOME: {err}")
            }
            Self::BadTimeout => write!(
                f,
                "ULTRON_CRITIC_TIMEOUT_MS must be an integer from 1 to 3600000"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let home = std::env::var_os("ULTRON_HOME")
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::HomeNotSet)?;
        let critic_cmd = std::env::var("ULTRON_CRITIC_CMD")
            .ok()
            .and_then(|s| split_cmd(&s));
        let critic_timeout = match std::env::var("ULTRON_CRITIC_TIMEOUT_MS") {
            Ok(v) => parse_timeout(&v)?,
            Err(_) => Duration::from_millis(DEFAULT_CRITIC_TIMEOUT_MS),
        };
        let critics_dir = std::env::var_os("ULTRON_CRITICS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let family = std::env::var("ULTRON_CRITIC_FAMILY").unwrap_or_default();
        Ok(
            Self::new(PathBuf::from(home), critic_cmd, critic_timeout, critics_dir)?
                .with_family(&family),
        )
    }

    /// Sets the family of the environment critic; empty text keeps "env".
    pub fn with_family(mut self, family: &str) -> Self {
        let f = family.trim().to_lowercase();
        if !f.is_empty() {
            self.critic_family = f;
        }
        self
    }

    /// Checks the home folder and creates store/, exports/ and tmp/ one level deep inside it.
    pub fn new(
        home: PathBuf,
        critic_cmd: Option<Vec<String>>,
        critic_timeout: Duration,
        critics_dir: Option<PathBuf>,
    ) -> Result<Self, ConfigError> {
        if !home.is_absolute() || !home.is_dir() {
            return Err(ConfigError::HomeMissing);
        }
        for sub in ["store", "exports", "tmp"] {
            ensure_child_dir(&home.join(sub)).map_err(|e| ConfigError::Subdir(sub, e))?;
        }
        Ok(Self {
            home,
            critic_cmd,
            critic_timeout,
            critics_dir,
            critic_family: "env".to_owned(),
        })
    }

    pub fn store_path(&self) -> PathBuf {
        self.home.join("store").join("ultron.sqlite")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.home.join("exports")
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.home.join("tmp")
    }
}

/// Creates one folder level. A missing parent fails, so a vanished ULTRON_HOME is never
/// rebuilt. A symbolic link is refused, judged by the metadata of the link itself, so that
/// no write is sent outside ULTRON_HOME (review MINOR 1).
pub fn ensure_child_dir(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "is a symbolic link; refused",
        )),
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "exists and is not a folder",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => ensure_child_dir(path),
            other => other,
        },
        Err(e) => Err(e),
    }
}

pub fn split_cmd(raw: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = raw.split_whitespace().map(str::to_owned).collect();
    if parts.is_empty() { None } else { Some(parts) }
}

fn parse_timeout(raw: &str) -> Result<Duration, ConfigError> {
    match raw.trim().parse::<u64>() {
        Ok(ms) if (1..=MAX_CRITIC_TIMEOUT_MS).contains(&ms) => Ok(Duration::from_millis(ms)),
        _ => Err(ConfigError::BadTimeout),
    }
}
