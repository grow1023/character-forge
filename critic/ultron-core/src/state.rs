//! Loop state of one critique episode (PRD section 6).
//! The state is one enum. The loop data next to it (loop number, last score, streak of low
//! deltas) feeds the evaluation rules; no boolean flag encodes a state.
//! The allowed edges are exactly the edges of the PRD diagram:
//! Idle->Snapshot->Critique, Critique->AwaitRefine, Critique->CriticFailed,
//! AwaitRefine->Evaluate, Evaluate->{Passed, Critique, Escalated},
//! {Passed, Escalated, CriticFailed}->Recorded.
use std::fmt;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum LoopState {
    Idle,
    Snapshot,
    Critique,
    AwaitRefine,
    Evaluate,
    Passed,
    Escalated,
    CriticFailed,
    Recorded,
}

impl LoopState {
    pub const ALL: [LoopState; 9] = [
        Self::Idle,
        Self::Snapshot,
        Self::Critique,
        Self::AwaitRefine,
        Self::Evaluate,
        Self::Passed,
        Self::Escalated,
        Self::CriticFailed,
        Self::Recorded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Snapshot => "Snapshot",
            Self::Critique => "Critique",
            Self::AwaitRefine => "AwaitRefine",
            Self::Evaluate => "Evaluate",
            Self::Passed => "Passed",
            Self::Escalated => "Escalated",
            Self::CriticFailed => "CriticFailed",
            Self::Recorded => "Recorded",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }
}

/// Settings of the evaluation rules (PRD section 6, step 4 and 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopConfig {
    pub max_loops: u32,
    pub pass_score: u8,
    /// A delta below this value is a low delta.
    pub min_delta: i32,
    /// This many low deltas in sequence give Escalated.
    pub low_delta_limit: u32,
}

impl Default for LoopConfig {
    fn default() -> Self {
        Self {
            max_loops: 3,
            pass_score: 88,
            min_delta: 3,
            low_delta_limit: 2,
        }
    }
}

impl LoopConfig {
    /// The rules of Evaluate before a critic reply of the loop exists (contract section 4b):
    /// no pass (no score reaches 101) and no low-delta end; only Continue or the loop limit.
    pub fn before_critic(&self) -> Self {
        Self {
            pass_score: 101,
            low_delta_limit: u32::MAX,
            ..*self
        }
    }
}

/// The state and the loop data that the rules read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    pub state: LoopState,
    /// 1-based number of the current loop; 0 before the first critique.
    pub loop_no: u32,
    pub score: Option<u8>,
    pub delta: Option<i32>,
    pub critical: u32,
    pub low_streak: u32,
}

impl Machine {
    pub fn idle() -> Self {
        Self {
            state: LoopState::Idle,
            loop_no: 0,
            score: None,
            delta: None,
            critical: 0,
            low_streak: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Begin,
    Snapshotted,
    CriticReplied {
        score: u8,
        critical: u32,
    },
    CriticFailed,
    Evaluate,
    Decide,
    /// Evaluate -> Escalated for a reason outside the loop data: a failed export check
    /// with on_fail = "escalate" (Phase 2 contract section 3). Uses the existing edge.
    Escalate,
    Record,
}

/// What Evaluate decides for the current loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    LoopLimit,
    LowDeltas,
    /// The loop limit is reached in a loop where the low-delta streak is also complete
    /// (Phase 2 contract section 5, issue I-1).
    LoopLimitAndLowDelta,
    Continue,
}

impl Verdict {
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::LoopLimit => Some("loop_limit"),
            Self::LowDeltas => Some("low_delta"),
            Self::LoopLimitAndLowDelta => Some("loop_limit_and_low_delta"),
            Self::Pass | Self::Continue => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionError {
    pub state: LoopState,
    pub event: Event,
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no edge from {} on {:?}",
            self.state.as_str(),
            self.event
        )
    }
}

impl std::error::Error for TransitionError {}

/// Pass: no CRITICAL and score at or above the pass score. The score is advisory: it never
/// passes alone (Phase 1 has no verify command; the record says verified_by_exit_code false).
pub fn verdict(cfg: &LoopConfig, m: &Machine) -> Verdict {
    let passed = m.critical == 0 && m.score.is_some_and(|s| s >= cfg.pass_score);
    if passed {
        Verdict::Pass
    } else if m.loop_no >= cfg.max_loops && m.low_streak >= cfg.low_delta_limit {
        Verdict::LoopLimitAndLowDelta
    } else if m.loop_no >= cfg.max_loops {
        Verdict::LoopLimit
    } else if m.low_streak >= cfg.low_delta_limit {
        Verdict::LowDeltas
    } else {
        Verdict::Continue
    }
}

/// The one transition function. Pure: same input, same output; no I/O.
pub fn transition(cfg: &LoopConfig, m: &Machine, event: Event) -> Result<Machine, TransitionError> {
    use LoopState as S;
    let to = |state| Machine { state, ..*m };
    match (m.state, event) {
        (S::Idle, Event::Begin) => Ok(to(S::Snapshot)),
        (S::Snapshot, Event::Snapshotted) => Ok(Machine {
            state: S::Critique,
            loop_no: 1,
            ..*m
        }),
        (S::Critique, Event::CriticReplied { score, critical }) => {
            Ok(replied(cfg, m, score, critical))
        }
        (S::Critique, Event::CriticFailed) => Ok(to(S::CriticFailed)),
        (S::AwaitRefine, Event::Evaluate) => Ok(to(S::Evaluate)),
        (S::Evaluate, Event::Decide) => Ok(decide(cfg, m)),
        (S::Evaluate, Event::Escalate) => Ok(to(S::Escalated)),
        (S::Passed | S::Escalated | S::CriticFailed, Event::Record) => Ok(to(S::Recorded)),
        (state, event) => Err(TransitionError { state, event }),
    }
}

fn replied(cfg: &LoopConfig, m: &Machine, score: u8, critical: u32) -> Machine {
    let delta = m.score.map(|prev| i32::from(score) - i32::from(prev));
    let low_streak = match delta {
        Some(d) if d < cfg.min_delta => m.low_streak + 1,
        Some(_) => 0,
        None => m.low_streak,
    };
    Machine {
        state: LoopState::AwaitRefine,
        score: Some(score),
        delta,
        critical,
        low_streak,
        ..*m
    }
}

fn decide(cfg: &LoopConfig, m: &Machine) -> Machine {
    match verdict(cfg, m) {
        Verdict::Pass => Machine {
            state: LoopState::Passed,
            ..*m
        },
        Verdict::LoopLimit | Verdict::LowDeltas | Verdict::LoopLimitAndLowDelta => Machine {
            state: LoopState::Escalated,
            ..*m
        },
        Verdict::Continue => Machine {
            state: LoopState::Critique,
            loop_no: m.loop_no + 1,
            ..*m
        },
    }
}

/// Applies events in order and keeps the list of visited states.
pub fn walk(
    cfg: &LoopConfig,
    start: Machine,
    events: &[Event],
    path: &mut Vec<LoopState>,
) -> Result<Machine, TransitionError> {
    let mut m = start;
    for &event in events {
        m = transition(cfg, &m, event)?;
        path.push(m.state);
    }
    Ok(m)
}
