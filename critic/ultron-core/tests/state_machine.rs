//! The transition function: each edge of the PRD diagram, the loop limit, the rule of two
//! low deltas, and refusal of every other edge.
use ultron_core::state::{
    Event, LoopConfig, LoopState as S, Machine, Verdict, transition, verdict,
};

fn at(state: S) -> Machine {
    Machine {
        state,
        ..Machine::idle()
    }
}

fn step(cfg: &LoopConfig, m: Machine, e: Event) -> Machine {
    transition(cfg, &m, e).expect("edge exists")
}

/// From Critique: one critic reply, then Evaluate and Decide when the verdict is not terminal.
fn loop_once(cfg: &LoopConfig, m: Machine, score: u8, critical: u32) -> Machine {
    let m = step(cfg, m, Event::CriticReplied { score, critical });
    let m = step(cfg, m, Event::Evaluate);
    step(cfg, m, Event::Decide)
}

fn critique_at_loop_one(cfg: &LoopConfig) -> Machine {
    let m = step(cfg, Machine::idle(), Event::Begin);
    step(cfg, m, Event::Snapshotted)
}

#[test]
fn each_edge_of_the_diagram() {
    let cfg = LoopConfig::default();
    assert_eq!(step(&cfg, at(S::Idle), Event::Begin).state, S::Snapshot);
    assert_eq!(
        step(&cfg, at(S::Snapshot), Event::Snapshotted).state,
        S::Critique
    );
    let replied = step(
        &cfg,
        at(S::Critique),
        Event::CriticReplied {
            score: 60,
            critical: 1,
        },
    );
    assert_eq!(replied.state, S::AwaitRefine);
    assert_eq!(
        step(&cfg, at(S::Critique), Event::CriticFailed).state,
        S::CriticFailed
    );
    assert_eq!(step(&cfg, replied, Event::Evaluate).state, S::Evaluate);
    let pass = Machine {
        state: S::Evaluate,
        loop_no: 1,
        score: Some(93),
        ..Machine::idle()
    };
    assert_eq!(step(&cfg, pass, Event::Decide).state, S::Passed);
    let again = Machine {
        state: S::Evaluate,
        loop_no: 1,
        score: Some(60),
        critical: 1,
        ..Machine::idle()
    };
    let next = step(&cfg, again, Event::Decide);
    assert_eq!((next.state, next.loop_no), (S::Critique, 2));
    let stop = Machine {
        state: S::Evaluate,
        loop_no: 3,
        score: Some(60),
        critical: 1,
        ..Machine::idle()
    };
    assert_eq!(step(&cfg, stop, Event::Decide).state, S::Escalated);
    for end in [S::Passed, S::Escalated, S::CriticFailed] {
        assert_eq!(step(&cfg, at(end), Event::Record).state, S::Recorded);
    }
}

/// Phase 2: a failed export check with on_fail = "escalate" uses the Evaluate -> Escalated edge.
#[test]
fn escalate_uses_the_evaluate_to_escalated_edge() {
    let cfg = LoopConfig::default();
    assert_eq!(
        step(&cfg, at(S::Evaluate), Event::Escalate).state,
        S::Escalated
    );
}

#[test]
fn every_other_edge_is_refused() {
    let cfg = LoopConfig::default();
    let events = [
        Event::Begin,
        Event::Snapshotted,
        Event::CriticReplied {
            score: 90,
            critical: 0,
        },
        Event::CriticFailed,
        Event::Evaluate,
        Event::Decide,
        Event::Escalate,
        Event::Record,
    ];
    let mut allowed = Vec::new();
    for state in S::ALL {
        for event in events {
            if transition(&cfg, &at(state), event).is_ok() {
                allowed.push((state, event));
            }
        }
    }
    let expected = vec![
        (S::Idle, Event::Begin),
        (S::Snapshot, Event::Snapshotted),
        (
            S::Critique,
            Event::CriticReplied {
                score: 90,
                critical: 0,
            },
        ),
        (S::Critique, Event::CriticFailed),
        (S::AwaitRefine, Event::Evaluate),
        (S::Evaluate, Event::Decide),
        (S::Evaluate, Event::Escalate),
        (S::Passed, Event::Record),
        (S::Escalated, Event::Record),
        (S::CriticFailed, Event::Record),
    ];
    assert_eq!(allowed, expected);
    assert!(transition(&cfg, &at(S::Critique), Event::Evaluate).is_err());
    assert!(transition(&cfg, &at(S::Recorded), Event::Record).is_err());
}

#[test]
fn clean_first_loop_passes_and_records() {
    let cfg = LoopConfig::default();
    let m = loop_once(&cfg, critique_at_loop_one(&cfg), 93, 0);
    assert_eq!(m.state, S::Passed);
    assert_eq!(step(&cfg, m, Event::Record).state, S::Recorded);
}

#[test]
fn defect_then_fix_records_delta_33() {
    let cfg = LoopConfig::default();
    let m = loop_once(&cfg, critique_at_loop_one(&cfg), 60, 1);
    assert_eq!((m.state, m.loop_no), (S::Critique, 2));
    let m = step(
        &cfg,
        m,
        Event::CriticReplied {
            score: 93,
            critical: 0,
        },
    );
    assert_eq!(m.delta, Some(33));
    assert_eq!(verdict(&cfg, &m), Verdict::Pass);
}

#[test]
fn critical_blocks_a_pass_and_score_alone_never_passes() {
    let cfg = LoopConfig::default();
    let crit = Machine {
        loop_no: 1,
        score: Some(99),
        critical: 1,
        ..Machine::idle()
    };
    assert_eq!(verdict(&cfg, &crit), Verdict::Continue);
    let low = Machine {
        loop_no: 1,
        score: Some(87),
        critical: 0,
        ..Machine::idle()
    };
    assert_eq!(verdict(&cfg, &low), Verdict::Continue);
    let edge = Machine {
        loop_no: 1,
        score: Some(88),
        critical: 0,
        ..Machine::idle()
    };
    assert_eq!(verdict(&cfg, &edge), Verdict::Pass);
}

#[test]
fn loop_limit_escalates_at_loop_three() {
    let cfg = LoopConfig::default();
    let mut m = critique_at_loop_one(&cfg);
    for score in [40, 55] {
        m = loop_once(&cfg, m, score, 1);
        assert_eq!(m.state, S::Critique);
    }
    let m = step(
        &cfg,
        m,
        Event::CriticReplied {
            score: 70,
            critical: 1,
        },
    );
    assert_eq!((m.loop_no, m.low_streak), (3, 0));
    assert_eq!(verdict(&cfg, &m), Verdict::LoopLimit);
    let m = step(&cfg, step(&cfg, m, Event::Evaluate), Event::Decide);
    assert_eq!(m.state, S::Escalated);
}

/// With the shipped settings (max_loops 3) two low deltas exist only at loop 3, where the
/// loop limit also fires. Phase 2 contract section 5 (issue I-1): the reason is then
/// loop_limit_and_low_delta.
#[test]
fn shipped_settings_low_deltas_at_loop_three_give_loop_limit_and_low_delta() {
    let cfg = LoopConfig::default();
    assert_eq!(
        (cfg.max_loops, cfg.min_delta, cfg.low_delta_limit),
        (3, 3, 2)
    );
    let mut m = critique_at_loop_one(&cfg);
    for score in [60, 61] {
        m = loop_once(&cfg, m, score, 1);
        assert_eq!(m.state, S::Critique, "one low delta continues at loop 2");
    }
    let m = step(
        &cfg,
        m,
        Event::CriticReplied {
            score: 62,
            critical: 1,
        },
    );
    assert_eq!((m.loop_no, m.low_streak), (3, 2));
    assert_eq!(verdict(&cfg, &m), Verdict::LoopLimitAndLowDelta);
    assert_eq!(verdict(&cfg, &m).reason(), Some("loop_limit_and_low_delta"));
    let m = step(&cfg, step(&cfg, m, Event::Evaluate), Event::Decide);
    assert_eq!(m.state, S::Escalated);
}

#[test]
fn two_low_deltas_in_sequence_escalate() {
    let cfg = LoopConfig {
        max_loops: 10,
        ..LoopConfig::default()
    };
    let mut m = critique_at_loop_one(&cfg);
    for score in [60, 61] {
        m = loop_once(&cfg, m, score, 1);
        assert_eq!(m.state, S::Critique, "one low delta continues");
    }
    let m = step(
        &cfg,
        m,
        Event::CriticReplied {
            score: 62,
            critical: 1,
        },
    );
    assert_eq!(m.low_streak, 2);
    assert_eq!(verdict(&cfg, &m), Verdict::LowDeltas);
    assert_eq!(
        verdict(&cfg, &m).reason(),
        Some("low_delta"),
        "contract section 5"
    );
}

#[test]
fn a_large_delta_resets_the_low_streak() {
    let cfg = LoopConfig {
        max_loops: 10,
        ..LoopConfig::default()
    };
    let mut m = critique_at_loop_one(&cfg);
    for score in [60, 61, 70, 71] {
        m = loop_once(&cfg, m, score, 1);
        assert_eq!(m.state, S::Critique);
    }
    assert_eq!(m.low_streak, 1);
    let m = step(
        &cfg,
        m,
        Event::CriticReplied {
            score: 72,
            critical: 1,
        },
    );
    assert_eq!((m.loop_no, verdict(&cfg, &m)), (5, Verdict::LowDeltas));
}
