//! Which of what happens to the breaks goes into the log.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Effect, Engine, Running, Slot, until};
use crate::activity::{Outcome, Record};
use crate::config::Timing;

/// A rest without input that has stood in for a break, as long as it is
/// known to have lasted.
#[derive(Debug, Clone, Copy)]
pub(super) struct NaturalBreak {
    pub(super) since: Timestamp,
    pub(super) length: Duration,
}

impl Engine {
    /// Adds a record of the break `name` that started at `at`, while the log
    /// is on.
    fn log(
        &self,
        name: String,
        at: Timestamp,
        length: Duration,
        outcome: Outcome,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        if !self.config.general.activity.log {
            return;
        }
        let whole_second = Timestamp::from_second(at.as_second()).unwrap_or(at);
        let start = whole_second.to_zoned_datetime(now.time_zone().clone());
        effects.push(Effect::Log(Record {
            name,
            start: start.datetime(),
            offset_secs: start.offset().seconds(),
            secs: u32::try_from(length.as_secs()).unwrap_or(u32::MAX),
            outcome,
        }));
    }

    /// The outcome of a break that leaves the screen for `how`.
    pub(super) fn outcome_of(ended: &Running, how: Timing, now: Timestamp) -> Outcome {
        match how {
            Timing::Skipped => Outcome::Skipped,
            Timing::Postponed => Outcome::Postponed,
            _ if now >= ended.ends => Outcome::Completed,
            _ => Outcome::EndedEarly,
        }
    }

    /// Logs the break that was on screen. One that does not stay is counted
    /// to its end at most, as the Mac may have slept past it.
    pub(super) fn log_ended(
        &self,
        ended: &Running,
        outcome: Outcome,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let stays = self
            .config
            .break_by_id(ended.id)
            .is_some_and(|entry| entry.stay_until_ended);
        let left = if stays {
            now.timestamp()
        } else {
            now.timestamp().min(ended.ends)
        };
        let shown = until(ended.started, left);
        self.log(
            ended.name.clone(),
            ended.started,
            shown,
            outcome,
            now,
            effects,
        );
    }

    /// Logs what happened to the break of `index` while it was not on screen.
    pub(super) fn log_unshown(
        &self,
        index: usize,
        outcome: Outcome,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let name = self.config.breaks[index].name.clone();
        let at = now.timestamp();
        self.log(name, at, Duration::ZERO, outcome, now, effects);
    }

    /// Logs the rest that stood in for breaks, once for all of them, under the
    /// name of the uppermost.
    pub(super) fn close_natural_break(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let mut closed = None;
        for (slot, entry) in self.slots.iter_mut().zip(&self.config.breaks) {
            if let Some(rest) = slot.stood_in.take() {
                closed.get_or_insert((entry.name.clone(), rest));
            }
        }
        if let Some((name, rest)) = closed {
            let outcome = Outcome::NaturalBreak;
            self.log(name, rest.since, rest.length, outcome, now, effects);
        }
    }

    pub(super) fn close_natural_break_if_over(
        &mut self,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let goes_on = |slot: &Slot| slot.stood_in.is_some() && slot.rest.is_some();
        if !self.slots.iter().any(goes_on) {
            self.close_natural_break(now, effects);
        }
    }

    /// The app is about to quit, which is taken in only once. A break that
    /// stayed on screen past its time has been completed.
    pub(super) fn quit(&mut self, now: &ZonedDateTime) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.close_natural_break(now, &mut effects);
        if self.awaits_end(now.timestamp())
            && let Some(index) = self.running_index()
        {
            self.record_completion(index, now);
            effects.push(Effect::SaveUsage(self.usage_file()));
        }
        if let Some(ended) = self.running.take() {
            let outcome = Self::outcome_of(&ended, Timing::End, now.timestamp());
            self.log_ended(&ended, outcome, now, &mut effects);
        }
        effects
    }
}
