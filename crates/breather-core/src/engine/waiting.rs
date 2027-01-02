//! A break that is due and waits for a good moment to start.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Button, COUNTDOWN_STEP, Effect, Engine, Hold, button, until};
use crate::config::{BreakId, StartMode};

/// This long without input is a good moment.
const IDLE_ENOUGH: Duration = Duration::from_secs(15);
/// After this long the break starts whatever the user does.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// What the panel shows that asks whether a break may start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptView {
    pub id: BreakId,
    pub name: String,
    /// The break starts by itself after this long.
    pub remaining: Duration,
    pub postpone: Button,
    pub skip: Button,
}

/// Only one break waits at a time.
#[derive(Debug, Clone, Copy)]
pub(super) struct Waiting {
    id: BreakId,
    since: Timestamp,
}

impl Waiting {
    pub(super) fn shift(&mut self, by: jiff::SignedDuration) {
        self.since = self.since.checked_add(by).unwrap_or(self.since);
    }

    /// Until the seconds shown of the wait change.
    pub(super) fn to_next_second(self, now: Timestamp) -> Duration {
        let into_second = until(self.since, now).subsec_nanos();
        COUNTDOWN_STEP - Duration::from_nanos(u64::from(into_second))
    }

    fn left_of(&self, longest: Duration, now: Timestamp) -> Duration {
        longest.saturating_sub(until(self.since, now))
    }
}

fn ask_for(secs: u32) -> Duration {
    Duration::from_secs(u64::from(secs))
}

impl Engine {
    /// Whether the break that won its turn has to wait, which it then does.
    pub(super) fn waits(&mut self, index: usize, now: Timestamp, idle: Duration) -> bool {
        let since = self.waiting_since(index).unwrap_or(now);
        let waiting = Waiting {
            id: self.slots[index].id,
            since,
        };
        let waits = match self.config.breaks[index].start {
            StartMode::Now => false,
            StartMode::WhenIdle => {
                idle < IDLE_ENOUGH && !waiting.left_of(LONGEST_WAIT, now).is_zero()
            }
            StartMode::Ask { secs } => !waiting.left_of(ask_for(secs), now).is_zero(),
        };
        self.waiting = waits.then_some(waiting);
        waits
    }

    fn waiting_since(&self, index: usize) -> Option<Timestamp> {
        let id = self.slots[index].id;
        let waiting = self.waiting.filter(|waiting| waiting.id == id)?;
        Some(waiting.since)
    }

    /// Whether the break would wait rather than start while none is shown.
    pub(super) fn may_wait(&self, index: usize) -> bool {
        self.running.is_none() && self.config.breaks[index].start != StartMode::Now
    }

    pub(super) fn waiting_index(&self) -> Option<usize> {
        let id = self.waiting?.id;
        self.slots.iter().position(|slot| slot.id == id)
    }

    /// What the break waits for, if it is the one waiting.
    pub(super) fn wait_of(&self, index: usize, now: Timestamp) -> Option<Hold> {
        self.waiting_since(index)?;
        match self.config.breaks[index].start {
            StartMode::Now => None,
            StartMode::WhenIdle => Some(Hold::WaitingForIdle {
                at_most: self.waiting?.left_of(LONGEST_WAIT, now),
            }),
            StartMode::Ask { .. } => Some(Hold::Asking),
        }
    }

    /// The question to show, while a break waits for its answer.
    pub(super) fn prompt_view(&self, now: &ZonedDateTime) -> Option<PromptView> {
        let index = self.waiting_index()?;
        let entry = &self.config.breaks[index];
        let StartMode::Ask { secs } = entry.start else {
            return None;
        };
        let controls = &entry.controls;
        Some(PromptView {
            id: entry.id,
            name: entry.name.clone(),
            remaining: self.waiting?.left_of(ask_for(secs), now.timestamp()),
            postpone: button(controls.show_postpone, self.may_postpone(index, now)),
            skip: button(controls.show_skip, self.may_skip(index, now)),
        })
    }

    /// Shows, updates or closes the question.
    pub(super) fn follow_prompt(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let view = self.prompt_view(now);
        if view == self.prompt {
            return;
        }
        effects.push(view.clone().map_or(Effect::EndPrompt, Effect::AskToStart));
        self.prompt = view;
    }

    /// Ends the wait of a break that is no longer about to start: started,
    /// moved on, paused, or with the user away.
    pub(super) fn settle_waiting(&mut self, now: &ZonedDateTime) {
        let still = self.running.is_none()
            && self.pause.is_none()
            && self.away_since.is_none()
            && self.waiting_index().is_some_and(|index| {
                let slot = &self.slots[index];
                slot.pause.is_none() && slot.is_due(now.timestamp())
            });
        if !still {
            self.waiting = None;
        }
    }
}
