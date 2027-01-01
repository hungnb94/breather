use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Engine, until};
use crate::config::{BreakId, Condition, RuleOutcome, Schedule, Span};

const LONG_BREAK: Span = Span::from_minutes(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The list of breaks is empty.
    NoBreaks,
    /// `None` until the user resumes.
    Paused {
        remaining: Option<Duration>,
    },
    OnBreak {
        name: String,
        remaining: Duration,
    },
    Next {
        name: String,
        remaining: Duration,
    },
    /// No enabled break has a time ahead.
    NothingScheduled,
}

/// Why the next break does not simply start when its time has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    /// A rule that holds now acts on it.
    Rule {
        condition: Condition,
        outcome: RuleOutcome,
    },
    /// It is due and waits for the scripts of rules to answer.
    CheckingScript,
    /// The time without input counts as a rest for it.
    Resting,
    /// It starts when the user pauses, or after this long.
    WaitingForIdle { at_most: Duration },
    /// A panel asks whether it may start.
    Asking,
}

/// A break that is held by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PausedBreak {
    pub id: BreakId,
    pub name: String,
    /// `None` until it is resumed.
    pub remaining: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuView {
    pub status: Status,
    /// The breaks that can be started now, in list order.
    pub startable: Vec<(BreakId, String)>,
    pub can_postpone_next: bool,
    pub can_skip_next: bool,
    pub hold: Option<Hold>,
    /// In list order.
    pub paused: Vec<PausedBreak>,
    /// The break of a minute or longer that is on screen, or else the one that
    /// comes next, and its time left. `None` while that one is held past its
    /// time.
    pub next_long: Option<(String, Duration)>,
}

impl Engine {
    pub(super) fn menu_view(&self, now: &ZonedDateTime) -> MenuView {
        let next = self.next_index().filter(|_| self.running.is_none());
        MenuView {
            status: self.status(now),
            startable: self
                .config
                .breaks
                .iter()
                .filter(|entry| entry.enabled && self.running.is_none())
                .map(|entry| (entry.id, entry.name.clone()))
                .collect(),
            can_postpone_next: next.is_some_and(|index| self.may_postpone(index, now)),
            can_skip_next: next.is_some_and(|index| self.may_skip(index, now)),
            hold: next
                .filter(|_| self.pause.is_none())
                .and_then(|index| self.hold_on(index, now)),
            paused: self.paused_breaks(now.timestamp()),
            next_long: self.next_long(now.timestamp()),
        }
    }

    fn next_long(&self, now: Timestamp) -> Option<(String, Duration)> {
        let is_long = |index: &usize| self.config.breaks[*index].duration >= LONG_BREAK;
        let named = |index: usize, at| (self.config.breaks[index].name.clone(), until(now, at));
        if let Some(running) = &self.running
            && let Some(index) = self.running_index().filter(is_long)
        {
            return Some(named(index, running.ends));
        }
        if self.pause.is_some() {
            return None;
        }
        let (due, index) = (0..self.slots.len())
            .filter(is_long)
            .filter_map(|index| Some((self.slots[index].coming_due()?, index)))
            .min()?;
        (due > now).then(|| named(index, due))
    }

    fn paused_breaks(&self, now: Timestamp) -> Vec<PausedBreak> {
        (self.config.breaks.iter().zip(&self.slots))
            .filter_map(|(entry, slot)| {
                let pause = slot.pause?;
                Some(PausedBreak {
                    id: entry.id,
                    name: entry.name.clone(),
                    remaining: pause.until.map(|end| until(now, end)),
                })
            })
            .collect()
    }

    fn hold_on(&self, index: usize, now: &ZonedDateTime) -> Option<Hold> {
        let slot = &self.slots[index];
        if let Some(wait) = self.wait_of(index, now.timestamp()) {
            return Some(wait);
        }
        if slot.is_due(now.timestamp()) && self.awaits_script(index, now) {
            return Some(Hold::CheckingScript);
        }
        if self.ruled_out(index, now) {
            let rule = self.matching_rule(index, now)?;
            return Some(Hold::Rule {
                condition: rule.condition.clone(),
                outcome: rule.outcome,
            });
        }
        let entry = &self.config.breaks[index];
        let rest_counts = !matches!(
            entry.schedule,
            Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. }
        ) && super::rules::can_rest(entry);
        (slot.rest.is_some() && rest_counts).then_some(Hold::Resting)
    }

    fn status(&self, now: &ZonedDateTime) -> Status {
        let now = now.timestamp();
        if self.config.breaks.is_empty() {
            return Status::NoBreaks;
        }
        if let Some(running) = &self.running
            && let Some(entry) = self.config.break_by_id(running.id)
        {
            return Status::OnBreak {
                name: entry.name.clone(),
                remaining: until(now, running.ends),
            };
        }
        if let Some(pause) = self.pause {
            return Status::Paused {
                remaining: pause.until.map(|end| until(now, end)),
            };
        }
        self.next_index()
            .and_then(|index| {
                let due = self.slots[index].due?;
                Some(Status::Next {
                    name: self.config.breaks[index].name.clone(),
                    remaining: until(now, due),
                })
            })
            .unwrap_or(Status::NothingScheduled)
    }
}
