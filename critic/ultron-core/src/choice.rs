//! Critic choice (Phase 2 contract section 3): the family of the worker and the first critic
//! of another family.
use crate::settings::CriticSpec;

/// Family of the worker from worker_agent (contract section 3), with no case difference.
pub fn worker_family(agent: &str) -> &'static str {
    let a = agent.to_lowercase();
    if a.contains("claude") {
        "claude"
    } else if a.contains("codex") || a.contains("gpt") {
        "openai"
    } else if ["antigravity", "agy", "gemini"]
        .iter()
        .any(|w| a.contains(w))
    {
        "gemini"
    } else {
        "unknown"
    }
}

/// The critic of one call and whether it is independent of the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub critic: CriticSpec,
    pub independent: bool,
}

/// The known families of contract section 3.
pub const KNOWN_FAMILIES: [&str; 3] = ["claude", "openai", "gemini"];

/// Independent only when both families are known families and they differ (review F2). A
/// critic with another family name, "env" included, is never independent; an unknown worker
/// family is never independent.
pub fn independent_of(critic_family: &str, worker_family: &str) -> bool {
    KNOWN_FAMILIES.contains(&critic_family)
        && KNOWN_FAMILIES.contains(&worker_family)
        && critic_family != worker_family
}

/// The first critic that is independent of the worker; else the first critic, not independent.
pub fn choose_critic(critics: &[CriticSpec], worker_agent: &str) -> Option<Choice> {
    let worker = worker_family(worker_agent);
    if let Some(c) = critics.iter().find(|c| independent_of(&c.family, worker)) {
        return Some(Choice {
            critic: c.clone(),
            independent: true,
        });
    }
    critics.first().map(|c| Choice {
        critic: c.clone(),
        independent: false,
    })
}
