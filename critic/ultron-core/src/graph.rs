//! In-memory graph of one project (or of all projects): episodes, findings and flaw patterns
//! in petgraph. ultron_status takes its counts from it, and the critique request takes its
//! KNOWN FLAW PATTERNS from it: for the same project only, as pattern names with counts and
//! no free text of a critic (review M4).
//!
//! Cap: MAX_NODES nodes. Above the cap the loader stops adding nodes and sets truncated:
//! the counts in ultron_status become lower bounds (it reports graph_truncated true), and
//! KNOWN FLAW PATTERNS lists only the loaded patterns. Patterns load first and the newest
//! episodes next, so the request keeps the most useful part. Each query also has a LIMIT,
//! so memory stays bounded (crit.memory-unbounded). Phase 3 replaces this with paging.
use std::collections::HashMap;

use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use rusqlite::params;

use crate::store::{Store, StoreError};

pub const MAX_NODES: usize = 5000;
const ROW_LIMIT: i64 = MAX_NODES as i64 + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Episode,
    Finding,
    FlawPattern,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub key: String,
    /// For a finding: the number of accepted resolutions of it. 0 for other nodes.
    pub accepted: u32,
}

/// One line of KNOWN FLAW PATTERNS: a validated pattern name and two counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPattern {
    pub name: String,
    pub seen: usize,
    pub accepted: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rel {
    Found,
    InstanceOf,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub episodes: usize,
    pub findings: usize,
    pub flaw_patterns: usize,
}

pub struct ProjectGraph {
    pub graph: DiGraph<Node, Rel>,
    pub truncated: bool,
    index: HashMap<String, NodeIndex>,
}

impl ProjectGraph {
    fn add(&mut self, kind: NodeKind, key: String, accepted: u32) -> bool {
        if self.graph.node_count() >= MAX_NODES {
            self.truncated = true;
            return false;
        }
        let id = format!("{kind:?}:{key}");
        let idx = self.graph.add_node(Node {
            kind,
            key,
            accepted,
        });
        self.index.insert(id, idx);
        true
    }

    fn link(&mut self, from: (NodeKind, &str), to: (NodeKind, &str), rel: Rel) {
        let a = self.index.get(&format!("{:?}:{}", from.0, from.1)).copied();
        let b = self.index.get(&format!("{:?}:{}", to.0, to.1)).copied();
        if let (Some(a), Some(b)) = (a, b) {
            self.graph.add_edge(a, b, rel);
        }
    }

    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for n in self.graph.node_weights() {
            match n.kind {
                NodeKind::Episode => c.episodes += 1,
                NodeKind::Finding => c.findings += 1,
                NodeKind::FlawPattern => c.flaw_patterns += 1,
            }
        }
        c
    }

    /// Loaded flaw patterns with the number of findings (seen) and of accepted
    /// resolutions of those findings, most seen first.
    pub fn known_patterns(&self, limit: usize) -> Vec<KnownPattern> {
        let mut list: Vec<KnownPattern> = self
            .graph
            .node_indices()
            .filter(|&i| self.graph[i].kind == NodeKind::FlawPattern)
            .map(|i| {
                let findings: Vec<NodeIndex> = self
                    .graph
                    .neighbors_directed(i, Direction::Incoming)
                    .collect();
                KnownPattern {
                    name: self.graph[i].key.clone(),
                    seen: findings.len(),
                    accepted: findings.iter().map(|&f| self.graph[f].accepted).sum(),
                }
            })
            .collect();
        list.sort_by(|a, b| b.seen.cmp(&a.seen).then_with(|| a.name.cmp(&b.name)));
        list.truncate(limit);
        list
    }
}

pub fn load(store: &Store, project: Option<&str>) -> Result<ProjectGraph, StoreError> {
    let mut g = ProjectGraph {
        graph: DiGraph::new(),
        truncated: false,
        index: HashMap::new(),
    };
    let conn = store.conn();
    let mut stmt = conn.prepare(
        "SELECT DISTINCT p.name FROM flaw_patterns p JOIN findings f ON f.flaw_pattern = p.name
         JOIN episodes e ON e.id = f.episode_id WHERE ?1 IS NULL OR e.project_id = ?1 ORDER BY p.name LIMIT ?2",
    )?;
    for row in stmt.query_map(params![project, ROW_LIMIT], |r| r.get::<_, String>(0))? {
        g.add(NodeKind::FlawPattern, row?, 0);
    }
    let mut stmt = conn.prepare(
        "SELECT id FROM episodes WHERE ?1 IS NULL OR project_id = ?1 ORDER BY created_at DESC, id LIMIT ?2",
    )?;
    for row in stmt.query_map(params![project, ROW_LIMIT], |r| r.get::<_, String>(0))? {
        g.add(NodeKind::Episode, row?, 0);
    }
    let mut stmt = conn.prepare(
        "SELECT f.id, f.episode_id, f.flaw_pattern,
                (SELECT COUNT(*) FROM resolutions r WHERE r.finding_id = f.id AND r.decision = 'accepted')
         FROM findings f JOIN episodes e ON e.id = f.episode_id
         WHERE ?1 IS NULL OR e.project_id = ?1 ORDER BY f.id DESC LIMIT ?2",
    )?;
    for row in stmt.query_map(params![project, ROW_LIMIT], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })? {
        let (id, episode, pattern, accepted): (i64, String, String, u32) = row?;
        let key = id.to_string();
        if g.add(NodeKind::Finding, key.clone(), accepted) {
            g.link(
                (NodeKind::Episode, &episode),
                (NodeKind::Finding, &key),
                Rel::Found,
            );
            g.link(
                (NodeKind::Finding, &key),
                (NodeKind::FlawPattern, &pattern),
                Rel::InstanceOf,
            );
        }
    }
    Ok(g)
}
