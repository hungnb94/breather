use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::{Effect, Engine, until};
use crate::config::Schedule;

impl Engine {
    pub(super) fn go_away(&mut self, now: &ZonedDateTime) {
        self.away_since.get_or_insert(now.timestamp());
    }

    /// The whole absence is a rest. A fixed time that passed during it is
    /// missed rather than fired late.
    pub(super) fn wake(&mut self, now: &ZonedDateTime, slept: Duration, effects: &mut Vec<Effect>) {
        let now_at = now.timestamp();
        let absent = self
            .away_since
            .take()
            .map_or(Duration::ZERO, |since| until(since, now_at))
            .max(slept);
        if self.running.is_some_and(|running| now_at >= running.ends) {
            self.finish(now, effects);
        }
        self.follow_rest(now, absent);
        self.rest = None;
        self.rest_floor = now_at;
        self.look_up_fixed_times(now, |due| due <= now_at);
    }

    /// Countdowns keep their length when the clock is set to another time.
    /// Fixed times follow the new clock and time zone.
    pub(super) fn clock_changed(&mut self, now: &ZonedDateTime, shift: SignedDuration) {
        let moved = |at: Timestamp| at.checked_add(shift).unwrap_or(at);
        for (slot, entry) in self.slots.iter_mut().zip(&self.config.breaks) {
            if matches!(
                entry.schedule,
                Schedule::Every { .. } | Schedule::Random { .. }
            ) {
                slot.due = slot.due.map(moved);
                slot.counted_at = moved(slot.counted_at);
            }
        }
        if let Some(running) = &mut self.running {
            running.started = moved(running.started);
            running.ends = moved(running.ends);
        }
        if let Some(pause) = &mut self.pause {
            pause.since = moved(pause.since);
            pause.until = pause.until.map(moved);
        }
        if let Some(rest) = &mut self.rest {
            rest.shift(shift);
        }
        self.rest_floor = moved(self.rest_floor);
        self.away_since = self.away_since.map(moved);
        self.look_up_fixed_times(now, |_| true);
    }

    fn look_up_fixed_times(&mut self, now: &ZonedDateTime, stale: impl Fn(Timestamp) -> bool) {
        for index in 0..self.slots.len() {
            let fixed = matches!(
                self.config.breaks[index].schedule,
                Schedule::Once { .. } | Schedule::Hourly { .. }
            );
            if fixed && self.slots[index].due.is_some_and(&stale) {
                self.schedule(index, now);
            }
        }
    }
}
