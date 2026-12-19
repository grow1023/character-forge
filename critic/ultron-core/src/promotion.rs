//! The operator file promotion.toml in ULTRON_HOME (Phase 3 contract section 2), read with
//! the care of the other operator files (Phase 2 contract section 3). With no file the
//! defaults below apply. An unknown key, a wrong type or a wrong value gives config_invalid.
use std::path::Path;

use serde::Deserialize;

use crate::input::DOMAINS;
use crate::settings::read_optional;

const F: &str = "promotion.toml";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPromotion {
    version: Option<i64>,
    category_domains: Option<Vec<String>>,
    min_projects: Option<i64>,
    require_not_recurring: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionSettings {
    /// Domains whose episodes get a taxonomy. Empty: categories are off.
    pub category_domains: Vec<String>,
    pub min_projects: u32,
    pub require_not_recurring: bool,
}

fn invalid(why: impl std::fmt::Display) -> String {
    format!("config_invalid: {F}: {why}")
}

impl PromotionSettings {
    pub fn defaults() -> Self {
        Self {
            category_domains: ["architecture", "code", "prompt-agent"]
                .map(str::to_owned)
                .to_vec(),
            min_projects: 2,
            require_not_recurring: true,
        }
    }

    pub fn load(home: &Path) -> Result<Self, String> {
        let Some(text) = read_optional(home, F)? else {
            return Ok(Self::defaults());
        };
        let raw: RawPromotion = toml::from_str(&text).map_err(|e| invalid(e.message()))?;
        if raw.version.is_some_and(|v| v != 1) {
            return Err(invalid("version must be 1"));
        }
        let mut s = Self::defaults();
        if let Some(domains) = raw.category_domains {
            if let Some(d) = domains.iter().find(|d| !DOMAINS.contains(&d.as_str())) {
                return Err(invalid(format!("category_domains: unknown domain {d}")));
            }
            s.category_domains = domains;
        }
        if let Some(n) = raw.min_projects {
            if !(2..=100).contains(&n) {
                return Err(invalid("min_projects must be from 2 to 100"));
            }
            s.min_projects = n as u32;
        }
        if let Some(r) = raw.require_not_recurring {
            s.require_not_recurring = r;
        }
        Ok(s)
    }

    /// True when categories are on and the domain is in category_domains.
    pub fn categories_on(&self, domain: Option<&str>) -> bool {
        domain.is_some_and(|d| self.category_domains.iter().any(|c| c == d))
    }

    /// False when category_domains is empty: nothing is requested, stored or listed.
    pub fn enabled(&self) -> bool {
        !self.category_domains.is_empty()
    }
}
