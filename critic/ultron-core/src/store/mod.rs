//! Append-only SQLite store (PRD section 7). One connection, used from blocking threads.
//! Every connection turns foreign keys on (crit.foreign-keys-on) and runs a quick check at
//! open (crit.sync-not-proof): a damaged file stops the core instead of a silent rebuild.
//! The core never copies, moves or removes the database or its journal files
//! (crit.journal-files-kept).
mod promote;
mod query;
pub mod schema;
mod write;

use std::path::{Path, PathBuf};

use rusqlite::Connection;

pub use promote::{CategoryScore, CategoryState};
pub use query::{EpisodeHead, FindingRow, StateCount};
pub use write::{
    CategoryRecord, LoopExtra, LoopRow, NewEpisode, ResultRecord, SavedCall, SavedSnapshot,
    Snapshot,
};

pub struct Store {
    conn: Connection,
    path: PathBuf,
    /// Set when a rollback or a commit failed (contract section 4c): each later write is
    /// refused, because the connection can be inside an open transaction.
    failed: bool,
    /// Depth of Store::precheck, so that a nested write is not taken for an open transaction.
    precheck_depth: u32,
}

#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    Damaged(String),
    /// Contract section 4c.
    Failed,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sql(e) => write!(f, "sqlite: {e}"),
            Self::Damaged(r) => write!(f, "store integrity check failed: {r}"),
            Self::Failed => write!(
                f,
                "store_failed: an earlier rollback or commit of the store failed; no write is accepted until the server restarts"
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl StoreError {
    /// A description for the log with no path and no value in it: only the SQLite result
    /// code or the error class. The Display text can carry the file path, which contains
    /// the value of ULTRON_HOME.
    pub fn log_kind(&self) -> String {
        match self {
            Self::Sql(rusqlite::Error::SqliteFailure(e, _)) => format!("sqlite error {:?}", e.code),
            Self::Sql(_) => "sqlite error".to_owned(),
            Self::Damaged(r) => format!("store refused: {r}"),
            Self::Failed => "store_failed".to_owned(),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(StoreError::Damaged(
                "the store file is a symbolic link; refused".into(),
            ));
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(StoreError::Damaged(check));
        }
        let mut ddl = String::from(schema::CREATE);
        for table in schema::TABLES {
            ddl.push_str(&schema::guard_triggers(table));
        }
        conn.execute_batch(&ddl)?;
        schema::add_phase2_columns(&conn)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
            failed: false,
            precheck_depth: 0,
        })
    }

    /// True after a failed rollback or commit (contract section 4c).
    pub fn is_failed(&self) -> bool {
        self.failed
    }

    /// Refuses a write when the store is marked failed.
    fn writable(&self) -> Result<(), StoreError> {
        if self.failed {
            Err(StoreError::Failed)
        } else {
            Ok(())
        }
    }

    /// After a write at the top level the connection must be out of any transaction; if it
    /// is not (a failed rollback or commit), the store is marked failed.
    fn settle<T>(&mut self, result: Result<T, StoreError>) -> Result<T, StoreError> {
        if self.precheck_depth == 0 && !self.conn.is_autocommit() {
            self.failed = true;
            return Err(StoreError::Failed);
        }
        result
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Raw connection, for read queries in other modules and for tests.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}
