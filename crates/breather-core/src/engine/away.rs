use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::{Effect, Engine, Slot, until};
use crate::config::Schedule;

// A clock set back further than this is a new time, not a correction, and what
// was skipped before says nothing about it.
const LARGEST_CORRECTION: SignedDuration = SignedDuration::from_secs(3600);

impl Engine {
    pub(super) fn go_away(&mut self, now: &ZonedDateTime) {
        self.away_since.get_or_insert(now.timestamp());
        self.forget_scripts();
    }

    /// The whole absence is a rest. An hourly or event mark that passed during
    /// it is missed, while a one-time break stays due for the user who is back.
    pub(super) fn wake(&mut self, now: &ZonedDateTime, slept: Duration, effects: &mut Vec<Effect>) {
        let now_at = now.timestamp();
        let absent = self
            .away_since
            .take()
            .map_or(Duration::ZERO, |since| until(since, now_at))
            .max(slept);
        self.finish_if_over(now, effects);
        self.end_expired_pause(now);
        self.follow_rest(now, absent, effects);
        for slot in &mut self.slots {
            slot.end_rest(now_at);
        }
        self.close_natural_break(now, effects);
        self.look_up_fixed_times(now, |_, schedule, due| {
            due <= now_at && !matches!(schedule, Schedule::Once { .. })
        });
    }

    /// Countdowns keep their length when the clock is set to another time.
    /// Fixed times follow the new clock and time zone.
    pub(super) fn clock_changed(&mut self, now: &ZonedDateTime, shift: SignedDuration) {
        let moved = |at: Timestamp| at.checked_add(shift).unwrap_or(at);
        for (slot, entry) in self.slots.iter_mut().zip(&self.config.breaks) {
            if shift < -LARGEST_CORRECTION {
                slot.skipped = None;
            }
            if slot.counts_down(&entry.schedule) {
                slot.due = slot.due.map(moved);
                slot.counted_at = moved(slot.counted_at);
            }
            if let Some(rest) = &mut slot.rest {
                rest.shift(shift);
            }
            if let Some(stood_in) = &mut slot.stood_in {
                stood_in.since = moved(stood_in.since);
            }
            slot.rest_floor = moved(slot.rest_floor);
            slot.asking_since = slot.asking_since.map(moved);
            if let Some(pause) = &mut slot.pause {
                pause.shift(shift);
            }
        }
        for check in &mut self.checks {
            check.shift(shift);
        }
        if let Some(waiting) = &mut self.waiting {
            waiting.shift(shift);
        }
        if let Some(running) = &mut self.running {
            running.started = moved(running.started);
            running.ends = moved(running.ends);
        }
        if let Some(pause) = &mut self.pause {
            pause.shift(shift);
        }
        self.away_since = self.away_since.map(moved);
        let now_at = now.timestamp();
        let away = self.away_since.is_some();
        let before_the_change = now_at.checked_sub(shift).unwrap_or(now_at);
        self.look_up_fixed_times(now, |slot, schedule, due| {
            // A one-time break that already came due still has to show. macOS
            // can report the clock before it reports the wake.
            let still_to_show = matches!(schedule, Schedule::Once { .. })
                && (due <= before_the_change || (away && due <= now_at));
            !still_to_show && !slot.counts_down(schedule) && slot.looks_up(now_at)
        });
    }

    fn look_up_fixed_times(
        &mut self,
        now: &ZonedDateTime,
        stale: impl Fn(&Slot, &Schedule, Timestamp) -> bool,
    ) {
        for index in 0..self.slots.len() {
            let schedule = &self.config.breaks[index].schedule;
            let fixed = matches!(
                schedule,
                Schedule::Once { .. } | Schedule::Hourly { .. } | Schedule::Calendar { .. }
            );
            let slot = &self.slots[index];
            if fixed && slot.due.is_some_and(|due| stale(slot, schedule, due)) {
                self.schedule(index, now);
            }
        }
    }
}
