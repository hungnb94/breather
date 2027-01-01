//! Holding the countdowns and letting them go again.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Effect, Engine};

#[derive(Debug, Clone, Copy)]
pub(super) struct Pause {
    pub(super) since: Timestamp,
    pub(super) until: Option<Timestamp>,
}

impl Engine {
    pub(super) fn pause_for(
        &mut self,
        length: Option<Duration>,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        self.close_natural_break(now, effects);
        let now = now.timestamp();
        let since = self.pause.map_or(now, |pause| pause.since);
        let until = length.and_then(|length| now.checked_add(length).ok());
        self.pause = Some(Pause { since, until });
    }

    /// Resumes as of the pause's end, which may be long before `now` after a
    /// sleep: the time since then can count as a rest.
    pub(super) fn end_expired_pause(&mut self, now: &ZonedDateTime) {
        let ended = self
            .pause
            .and_then(|pause| pause.until)
            .filter(|end| *end <= now.timestamp());
        if let Some(end) = ended {
            self.resume(&end.to_zoned_datetime(now.time_zone().clone()));
        }
    }

    /// Countdowns continue where the pause froze them. Times of day are looked
    /// up again, so that none that passed during the pause fires late.
    pub(super) fn resume(&mut self, now: &ZonedDateTime) {
        let Some(pause) = self.pause.take() else {
            return;
        };
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            slot.end_rest(now.timestamp());
            if slot.counts_down(&self.config.breaks[index].schedule) {
                let frozen = now
                    .timestamp()
                    .duration_since(pause.since.max(slot.counted_at));
                slot.due = slot.due.and_then(|due| due.checked_add(frozen).ok());
            } else if slot.looks_up(now.timestamp()) {
                self.schedule(index, now);
            }
        }
    }
}
