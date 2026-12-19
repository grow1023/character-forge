//! Tables of PRD section 7. Rows are never removed or changed: a trigger on every table
//! aborts each UPDATE and each row removal with SQLITE_CONSTRAINT (crit.append-only-trigger).
//! Retirement is a new row with a status value.

pub const TABLES: [&str; 10] = [
    "projects",
    "artifacts",
    "episodes",
    "loops",
    "findings",
    "resolutions",
    "flaw_patterns",
    "promotions",
    "finding_categories",
    "category_promotions",
];

pub const CREATE: &str = "
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS artifacts (
    id INTEGER PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    kind TEXT NOT NULL CHECK (kind IN ('path', 'diff')),
    path TEXT,
    sha256 TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    content TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS episodes (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    prd_intent TEXT NOT NULL,
    worker_agent TEXT NOT NULL,
    domain TEXT,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS loops (
    id INTEGER PRIMARY KEY,
    episode_id TEXT NOT NULL REFERENCES episodes(id),
    seq INTEGER NOT NULL,
    loop_no INTEGER NOT NULL,
    artifact_id INTEGER NOT NULL REFERENCES artifacts(id),
    state TEXT NOT NULL,
    outcome TEXT,
    reason TEXT,
    score INTEGER,
    delta INTEGER,
    critical INTEGER NOT NULL,
    low_streak INTEGER NOT NULL,
    techniques TEXT NOT NULL,
    path TEXT NOT NULL,
    verified_by_exit_code INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE (episode_id, seq)
);
CREATE TABLE IF NOT EXISTS flaw_patterns (
    name TEXT PRIMARY KEY,
    norm TEXT NOT NULL UNIQUE,
    rule TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS findings (
    id INTEGER PRIMARY KEY,
    loop_id INTEGER NOT NULL REFERENCES loops(id),
    episode_id TEXT NOT NULL REFERENCES episodes(id),
    severity TEXT NOT NULL CHECK (severity IN ('CRITICAL', 'MAJOR', 'MINOR')),
    technique TEXT NOT NULL,
    flaw_pattern TEXT NOT NULL REFERENCES flaw_patterns(name),
    flaw_name TEXT NOT NULL,
    critique TEXT NOT NULL,
    proposal TEXT NOT NULL,
    target TEXT,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS resolutions (
    id INTEGER PRIMARY KEY,
    finding_id INTEGER NOT NULL REFERENCES findings(id),
    episode_id TEXT NOT NULL REFERENCES episodes(id),
    decision TEXT NOT NULL CHECK (decision IN ('accepted', 'rejected')),
    reason TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS promotions (
    id INTEGER PRIMARY KEY,
    flaw_pattern TEXT NOT NULL REFERENCES flaw_patterns(name),
    rule TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS finding_categories (
    finding_id INTEGER PRIMARY KEY REFERENCES findings(id),
    taxonomy TEXT NOT NULL,
    version TEXT NOT NULL,
    category TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS category_promotions (
    id INTEGER PRIMARY KEY,
    taxonomy TEXT NOT NULL,
    category TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('promoted', 'retired')),
    projects INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS finding_categories_key ON finding_categories(taxonomy, category);
CREATE INDEX IF NOT EXISTS category_promotions_key ON category_promotions(taxonomy, category, id);
CREATE INDEX IF NOT EXISTS loops_episode ON loops(episode_id, seq);
CREATE INDEX IF NOT EXISTS findings_episode ON findings(episode_id);
CREATE INDEX IF NOT EXISTS findings_pattern ON findings(flaw_pattern);
CREATE INDEX IF NOT EXISTS resolutions_finding ON resolutions(finding_id);
CREATE INDEX IF NOT EXISTS episodes_project ON episodes(project_id);
";

/// Columns that Phase 2 adds to loops (contract sections 3 to 6). A store of Phase 1 gets
/// them by ALTER TABLE ADD COLUMN at open; existing rows keep NULL. No row changes.
pub const PHASE2_COLUMNS: [(&str, &str); 5] = [
    ("outcome_code", "TEXT"),
    ("critic_family", "TEXT"),
    ("independent", "INTEGER"),
    ("known_patterns_dropped", "INTEGER"),
    ("export_check", "TEXT"),
];

/// Column that the review of Phase 2 adds to episodes (contract section 4b): the deciding
/// values of the episode as JSON. Episodes of an older store keep NULL.
pub const EPISODE_COLUMNS: [(&str, &str); 1] = [("rules", "TEXT")];

/// Adds each missing column; a second open finds them and adds nothing.
pub fn add_phase2_columns(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    add_columns(conn, "loops", &PHASE2_COLUMNS)?;
    add_columns(conn, "episodes", &EPISODE_COLUMNS)
}

fn add_columns(
    conn: &rusqlite::Connection,
    table: &str,
    columns: &[(&str, &str)],
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?;
    let have: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for (name, kind) in columns {
        if !have.iter().any(|h| h == name) {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {name} {kind};"))?;
        }
    }
    Ok(())
}

/// Two guard triggers for one table. The word after BEFORE names the guarded operation;
/// the source holds no statement that removes rows or tables.
pub fn guard_triggers(table: &str) -> String {
    let mut out = String::new();
    for (suffix, op) in [("no_update", "UPDATE"), ("no_delete", "DELETE")] {
        out.push_str(&format!(
            "CREATE TRIGGER IF NOT EXISTS {table}_{suffix} BEFORE {op} ON {table} \
             BEGIN SELECT RAISE(ABORT, 'ultron store is append-only'); END;\n"
        ));
    }
    out
}
