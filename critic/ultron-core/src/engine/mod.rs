//! The engine behind the three tools. Store work runs on blocking threads
//! (crit.blocking-work-limit); the critic runs as an async child process.
mod categories;
mod critique;
mod guards;
mod plan;
mod promote;
mod record;
mod report;
mod rules;
mod status;
mod steps;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::config::Config;
use crate::input;
use crate::store::{Store, StoreError};

pub use plan::Plan;

/// A tool-level error; the server returns it as an error result. It changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError(pub String);

impl From<input::InputError> for ToolError {
    fn from(e: input::InputError) -> Self {
        Self(e.0)
    }
}

impl From<StoreError> for ToolError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Failed => Self(e.to_string()),
            other => Self(format!("store error: {other}")),
        }
    }
}

pub struct Engine {
    cfg: Config,
    store: Arc<Mutex<Store>>,
    /// Episodes with a critique running in this process (review M3).
    running: Arc<Mutex<HashSet<String>>>,
}

impl Engine {
    pub fn open(cfg: Config) -> Result<Self, StoreError> {
        let store = Store::open(&cfg.store_path())?;
        Ok(Self {
            cfg,
            store: Arc::new(Mutex::new(store)),
            running: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Runs f with the store on a blocking thread.
    async fn with_store<T, F>(&self, f: F) -> Result<T, ToolError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, ToolError> + Send + 'static,
    {
        let store = Arc::clone(&self.store);
        let joined = tokio::task::spawn_blocking(move || {
            let mut guard = store
                .lock()
                .map_err(|_| ToolError(StoreError::Failed.to_string()))?;
            f(&mut guard)
        })
        .await;
        // A panic in store work: the connection can be inside a transaction (contract 4c).
        joined.map_err(|_| ToolError(StoreError::Failed.to_string()))?
    }
}
