//! Decides which agent of the chain runs. Pure: no process, no clock.

use chrono::{DateTime, Duration, Utc};

#[derive(Debug, Clone)]
pub struct Slot {
    pub agent: String,
    pub model: Option<String>,
    pub retry_after: Duration,
    pub blocked_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    First,
    /// The previous agent ran out of quota.
    Relay,
    /// A better ranked agent is available again.
    Return,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Start { slot: usize, reason: Reason },
    /// Every agent is exhausted.
    Wait { until: DateTime<Utc> },
}

#[derive(Debug)]
pub struct Relay {
    pub slots: Vec<Slot>,
    active: Option<usize>,
    started: bool,
    working: bool,
    typing: bool,
}

impl Relay {
    pub fn new(slots: Vec<Slot>) -> Self {
        assert!(!slots.is_empty(), "a relay needs at least one agent");
        Self { slots, active: None, started: false, working: false, typing: false }
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn working(&self) -> bool {
        self.working
    }

    /// The user has a draft in the terminal: do not take it away.
    pub fn set_typing(&mut self, typing: bool) {
        self.typing = typing;
    }

    pub fn turn_started(&mut self) {
        self.working = true;
        self.typing = false;
    }

    pub fn turn_ended(&mut self) {
        self.working = false;
    }

    /// Without a new turn: a draft stays a draft.
    pub fn set_working(&mut self, working: bool) {
        self.working = working;
    }

    /// Nothing runs any more and the next start is not due to a quota.
    pub fn stopped(&mut self) {
        self.active = None;
        self.started = false;
        self.working = false;
    }

    pub fn block(&mut self, slot: usize, until: Option<DateTime<Utc>>, now: DateTime<Utc>) {
        let slot = &mut self.slots[slot];
        // A missing or already past reset time would make us retry in a loop.
        slot.blocked_until = Some(until.filter(|u| *u > now).unwrap_or(now + slot.retry_after));
    }

    pub fn exhausted(&mut self, until: Option<DateTime<Utc>>, now: DateTime<Utc>) {
        if let Some(active) = self.active.take() {
            self.block(active, until, now);
            self.working = false;
        }
    }

    /// Next thing to do, if any. The caller confirms a start with `started`.
    pub fn next(&self, now: DateTime<Utc>) -> Option<Action> {
        let free = |s: &Slot| s.blocked_until.is_none_or(|u| u <= now);
        let best = self.slots.iter().position(free);
        match (self.active, best) {
            (Some(active), Some(slot)) if slot < active && !self.working && !self.typing => {
                Some(Action::Start { slot, reason: Reason::Return })
            }
            (Some(_), _) => None,
            (None, Some(slot)) => {
                let reason = if self.started { Reason::Relay } else { Reason::First };
                Some(Action::Start { slot, reason })
            }
            (None, None) => {
                let until = self.slots.iter().filter_map(|s| s.blocked_until).min()?;
                Some(Action::Wait { until })
            }
        }
    }

    pub fn started(&mut self, slot: usize, working: bool) {
        self.slots[slot].blocked_until = None;
        self.active = Some(slot);
        self.started = true;
        self.working = working;
        self.typing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay() -> (Relay, DateTime<Utc>) {
        let slot = |a: &str| Slot {
            agent: a.into(),
            model: None,
            retry_after: Duration::minutes(30),
            blocked_until: None,
        };
        (Relay::new(vec![slot("a"), slot("b")]), "2026-12-30T12:00:00Z".parse().unwrap())
    }

    fn start(slot: usize, reason: Reason) -> Option<Action> {
        Some(Action::Start { slot, reason })
    }

    #[test]
    fn relays_then_returns_at_turn_end() {
        let (mut r, t) = relay();
        assert_eq!(r.next(t), start(0, Reason::First));
        r.started(0, true);
        r.exhausted(Some(t + Duration::hours(1)), t);
        assert_eq!(r.next(t), start(1, Reason::Relay));
        r.started(1, true);
        let later = t + Duration::hours(2);
        assert_eq!(r.next(later), None, "never in the middle of a turn");
        r.turn_ended();
        assert_eq!(r.next(t), None, "not recharged yet");
        r.set_typing(true);
        assert_eq!(r.next(later), None, "the user is typing");
        r.set_typing(false);
        assert_eq!(r.next(later), start(0, Reason::Return));
    }

    #[test]
    fn waits_for_the_first_recharge() {
        let (mut r, t) = relay();
        r.started(0, true);
        r.exhausted(Some(t + Duration::hours(3)), t);
        r.started(1, true);
        r.exhausted(None, t);
        let until = t + Duration::minutes(30);
        assert_eq!(r.next(t), Some(Action::Wait { until }));
        assert_eq!(r.next(until), start(1, Reason::Relay));
    }

    #[test]
    fn past_reset_time_does_not_loop() {
        let (mut r, t) = relay();
        r.started(0, true);
        r.exhausted(Some(t - Duration::hours(1)), t);
        assert_eq!(r.next(t), start(1, Reason::Relay));
    }
}
