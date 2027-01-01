//! A break that is due and waits for a good moment to start.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Engine, until};
use crate::config::{BreakId, StartMode};

/// This long without input is a good moment.
const IDLE_ENOUGH: Duration = Duration::from_secs(15);
/// After this long the break starts whatever the user does.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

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

    fn left(&self, now: Timestamp) -> Duration {
        LONGEST_WAIT.saturating_sub(until(self.since, now))
    }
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
            StartMode::WhenIdle => idle < IDLE_ENOUGH && !waiting.left(now).is_zero(),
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

    /// How much longer the break waits at most, if it is the one waiting.
    pub(super) fn waits_at_most(&self, index: usize, now: Timestamp) -> Option<Duration> {
        self.waiting_since(index)?;
        Some(self.waiting?.left(now))
    }

    /// Ends the wait of a break that is no longer about to start: started,
    /// moved on, paused, or with the user away.
    pub(super) fn settle_waiting(&mut self, now: &ZonedDateTime) {
        let still = self.running.is_none()
            && self.pause.is_none()
            && self.away_since.is_none()
            && self
                .waiting_index()
                .is_some_and(|index| self.slots[index].is_due(now.timestamp()));
        if !still {
            self.waiting = None;
        }
    }
}
