//! Technique router (Phase 2 contract section 2). The rules are data in
//! ULTRON_CRITICS_DIR/router.toml; the instruction of each technique is
//! ULTRON_CRITICS_DIR/techniques/<id>.md. With no ULTRON_CRITICS_DIR the Phase 1 behaviour
//! stays: DevilsAdvocate and PreMortem with built-in text. The same input always gives the
//! same selection: only ordered containers and file order are used.
use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::input::DOMAINS;
use crate::request::{PHASE1_TECHNIQUES, technique_text};
use crate::trusted::{self, MAX_TRUSTED_BYTES};

/// The first bytes of the content that content_words looks at.
const CONTENT_WORDS_BYTES: usize = 20_000;
/// Reserved for the findings that the core makes itself (verify run).
pub const SYSTEM_TECHNIQUE: &str = "System";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct DomainEntry {
    techniques: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Additions {
    milestone: Option<String>,
    domain_detail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    priority: i64,
    domain: String,
    #[serde(default)]
    path_suffix: Vec<String>,
    #[serde(default)]
    path_contains: Vec<String>,
    #[serde(default)]
    content_words: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouterFile {
    version: i64,
    fallback_domain: String,
    min_techniques: usize,
    max_techniques: usize,
    always: Vec<String>,
    domains: BTreeMap<String, DomainEntry>,
    #[serde(default)]
    additions: Additions,
    #[serde(default)]
    rules: Vec<Rule>,
}

/// A loaded and checked router.toml with the text of each technique it names.
#[derive(Debug, Clone)]
pub struct Router {
    file: RouterFile,
    texts: BTreeMap<String, String>,
}

/// What the core uses to choose techniques for one call.
#[derive(Debug, Clone)]
pub enum RouterMode {
    Builtin,
    File(Router),
}

/// The choice for one call: the domain (if any) and the techniques with their text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub domain: Option<String>,
    pub techniques: Vec<(String, String)>,
}

fn invalid(reason: impl std::fmt::Display) -> String {
    format!("router_invalid: {reason}")
}

impl RouterMode {
    pub fn load(critics_dir: Option<&Path>) -> Result<Self, String> {
        let Some(dir) = critics_dir else {
            return Ok(Self::Builtin);
        };
        let text = trusted::read(dir, "router.toml", MAX_TRUSTED_BYTES).map_err(invalid)?;
        let file: RouterFile =
            toml::from_str(&text).map_err(|e| invalid(format!("router.toml: {}", e.message())))?;
        let texts = check(&file, dir)?;
        let router = Router { file, texts };
        router.check_selections()?;
        Ok(Self::File(router))
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::File(_) => "file",
        }
    }

    /// Chooses the domain (input domain first, then the rules) and the techniques.
    pub fn choose(
        &self,
        input_domain: Option<&str>,
        path: Option<&str>,
        content: &str,
        milestone: bool,
        detail: bool,
    ) -> Result<Selection, String> {
        match self {
            Self::Builtin => Ok(Selection {
                domain: input_domain.map(str::to_owned),
                techniques: PHASE1_TECHNIQUES
                    .iter()
                    .map(|t| ((*t).to_owned(), technique_text(t)))
                    .collect(),
            }),
            Self::File(r) => {
                let domain = match input_domain {
                    Some(d) => d.to_owned(),
                    None => r.detect(path, content),
                };
                let ids = r.select(&domain, milestone, detail)?;
                let techniques = ids
                    .into_iter()
                    .map(|id| {
                        let t = r.texts[&id].clone();
                        (id, t)
                    })
                    .collect();
                Ok(Selection {
                    domain: Some(domain),
                    techniques,
                })
            }
        }
    }
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric())
        && id != SYSTEM_TECHNIQUE
}

/// The instruction without its front matter (between the first two lines "---").
fn body(text: &str) -> String {
    let rest = text
        .strip_prefix("---\n")
        .and_then(|t| t.find("\n---").map(|i| &t[i + 4..]));
    rest.unwrap_or(text).trim().to_owned()
}

fn named_ids(file: &RouterFile) -> Vec<String> {
    let mut ids: Vec<String> = file
        .domains
        .values()
        .flat_map(|d| d.techniques.iter().cloned())
        .collect();
    ids.extend(file.always.iter().cloned());
    ids.extend(file.additions.milestone.iter().cloned());
    ids.extend(file.additions.domain_detail.iter().cloned());
    ids.sort();
    ids.dedup();
    ids
}

/// The five domains are present, every named domain is known, and each rule can match.
fn check_domains(file: &RouterFile) -> Result<(), String> {
    for d in DOMAINS {
        if !file.domains.contains_key(d) {
            return Err(invalid(format!("router.toml: domain {d} is missing")));
        }
    }
    let known = |d: &str| DOMAINS.contains(&d);
    if let Some(d) = file.domains.keys().find(|d| !known(d)) {
        return Err(invalid(format!("router.toml: unknown domain {d}")));
    }
    if !known(&file.fallback_domain) {
        return Err(invalid("router.toml: unknown fallback_domain"));
    }
    for (i, r) in file.rules.iter().enumerate() {
        if !known(&r.domain) {
            return Err(invalid(format!(
                "router.toml: rule {} names an unknown domain",
                i + 1
            )));
        }
        if r.path_suffix.is_empty() && r.path_contains.is_empty() && r.content_words.is_empty() {
            return Err(invalid(format!(
                "router.toml: rule {} has no match list",
                i + 1
            )));
        }
    }
    Ok(())
}

/// The limits of contract section 2: 2 <= min_techniques <= max_techniques <= 4, and always
/// holds DevilsAdvocate (the PRD always selects it).
fn check_limits(file: &RouterFile) -> Result<(), String> {
    if file.min_techniques < 2 {
        return Err(invalid("router.toml: min_techniques must be 2 or more"));
    }
    if file.max_techniques > 4 {
        return Err(invalid("router.toml: max_techniques must be 4 or less"));
    }
    if file.min_techniques > file.max_techniques {
        return Err(invalid(
            "router.toml: min_techniques is above max_techniques",
        ));
    }
    if !file.always.iter().any(|t| t == "DevilsAdvocate") {
        return Err(invalid("router.toml: always must hold DevilsAdvocate"));
    }
    Ok(())
}

/// Checks the file and reads each technique it names. Returns id -> instruction text.
fn check(file: &RouterFile, dir: &Path) -> Result<BTreeMap<String, String>, String> {
    if file.version != 1 {
        return Err(invalid("router.toml: version must be 1"));
    }
    check_limits(file)?;
    check_domains(file)?;
    let mut texts = BTreeMap::new();
    for id in named_ids(file) {
        if !valid_id(&id) {
            return Err(invalid(format!(
                "router.toml: technique id {id} is not allowed"
            )));
        }
        let text = trusted::read_below(dir, "techniques", &format!("{id}.md"), MAX_TRUSTED_BYTES)
            .map_err(|e| invalid(format!("technique {id}: {e}")))?;
        let text = body(&text);
        if text.is_empty() {
            return Err(invalid(format!("technique {id}: the instruction is empty")));
        }
        texts.insert(id, text);
    }
    Ok(texts)
}

impl Router {
    fn check_selections(&self) -> Result<(), String> {
        for d in DOMAINS {
            for (m, x) in [(false, false), (true, false), (false, true), (true, true)] {
                self.select(d, m, x)?;
            }
        }
        Ok(())
    }

    /// The rule with the lowest priority number that matches; equal numbers: file order.
    pub fn detect(&self, path: Option<&str>, content: &str) -> String {
        let path = path.map(str::to_lowercase);
        let mut cut = CONTENT_WORDS_BYTES.min(content.len());
        while !content.is_char_boundary(cut) {
            cut -= 1;
        }
        let head = content[..cut].to_lowercase();
        let hit = |r: &Rule| {
            let p = path.as_deref();
            r.path_suffix
                .iter()
                .any(|s| p.is_some_and(|p| p.ends_with(&s.to_lowercase())))
                || r.path_contains
                    .iter()
                    .any(|s| p.is_some_and(|p| p.contains(&s.to_lowercase())))
                || r.content_words
                    .iter()
                    .any(|w| head.contains(&w.to_lowercase()))
        };
        let mut best: Option<&Rule> = None;
        for r in self.file.rules.iter().filter(|r| hit(r)) {
            if best.is_none_or(|b| r.priority < b.priority) {
                best = Some(r);
            }
        }
        best.map_or_else(|| self.file.fallback_domain.clone(), |r| r.domain.clone())
    }

    /// Techniques of the domain in table order, then each added technique, then each missing
    /// name of always. Above max, table techniques go from the end; always and added stay.
    pub fn select(
        &self,
        domain: &str,
        milestone: bool,
        detail: bool,
    ) -> Result<Vec<String>, String> {
        let entry = self
            .file
            .domains
            .get(domain)
            .ok_or_else(|| invalid(format!("unknown domain {domain}")))?;
        let add = &self.file.additions;
        let mut keep: Vec<String> = self.file.always.clone();
        keep.extend(add.milestone.iter().filter(|_| milestone).cloned());
        keep.extend(add.domain_detail.iter().filter(|_| detail).cloned());
        let mut out: Vec<String> = Vec::new();
        for id in entry.techniques.iter().chain(keep.iter()) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        while out.len() > self.file.max_techniques {
            let Some(pos) = out.iter().rposition(|id| !keep.contains(id)) else {
                return Err(invalid(format!(
                    "domain {domain} cannot give at most {} techniques",
                    self.file.max_techniques
                )));
            };
            out.remove(pos);
        }
        if out.len() < self.file.min_techniques {
            return Err(invalid(format!(
                "domain {domain} gives fewer than {} techniques",
                self.file.min_techniques
            )));
        }
        Ok(out)
    }
}
