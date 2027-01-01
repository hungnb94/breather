//! Holding the countdowns and letting them go again.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::{Effect, Engine};
use crate::config::BreakId;

#[derive(Debug, Clone, Copy)]
pub(super) struct Pause {
    pub(super) since: Timestamp,
    pub(super) until: Option<Timestamp>,
}

impl Pause {
    pub(super) fn shift(&mut self, by: SignedDuration) {
        for at in [Some(&mut self.since), self.until.as_mut()]
            .into_iter()
            .flatten()
        {
            *at = at.checked_add(by).unwrap_or(*at);
        }
    }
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

    /// Holds one break. Inside a pause of all breaks its own time is already
    /// frozen, so it counts from there.
    pub(super) fn pause_break(
        &mut self,
        id: BreakId,
        length: Option<Duration>,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let Some(index) = self.slot_index(id) else {
            return;
        };
        if !self.config.breaks[index].enabled {
            return;
        }
        let at = now.timestamp();
        let slot = &mut self.slots[index];
        let since = slot.pause.or(self.pause).map_or(at, |pause| pause.since);
        let until = length.and_then(|length| at.checked_add(length).ok());
        slot.pause = Some(Pause { since, until });
        slot.rest = None;
        slot.resting_on = None;
        slot.asking_since = None;
        self.close_natural_break_if_over(now, effects);
    }

    /// Ends the pauses whose time is up, each as of its own end, which may be
    /// long before `now` after a sleep: the time since then can count as a
    /// rest. They end in the order of their ends, so that no time is counted
    /// twice.
    pub(super) fn end_expired_pause(&mut self, now: &ZonedDateTime) {
        let over = |pause: Option<Pause>| {
            pause
                .and_then(|pause| pause.until)
                .filter(|end| *end <= now.timestamp())
        };
        loop {
            let all = over(self.pause).map(|end| (end, None));
            let single = (self.slots.iter().enumerate())
                .filter_map(|(index, slot)| over(slot.pause).map(|end| (end, Some(index))));
            let Some((end, index)) = all.into_iter().chain(single).min() else {
                return;
            };
            let end = end.to_zoned_datetime(now.time_zone().clone());
            match index {
                Some(index) => self.resume_break(index, &end),
                None => self.end_pause_of_all(&end),
            }
        }
    }

    /// A break paused by itself stays paused.
    fn end_pause_of_all(&mut self, now: &ZonedDateTime) {
        let Some(all) = self.pause.take() else {
            return;
        };
        for index in 0..self.slots.len() {
            if self.slots[index].pause.is_none() {
                self.count_on(index, all.since, now);
            }
        }
    }

    /// The user's resume lets every break go, also those paused by
    /// themselves.
    pub(super) fn resume(&mut self, now: &ZonedDateTime) {
        let all = self.pause.take();
        for index in 0..self.slots.len() {
            if let Some(pause) = self.slots[index].pause.take().or(all) {
                self.count_on(index, pause.since, now);
            }
        }
    }

    pub(super) fn resume_break(&mut self, index: usize, now: &ZonedDateTime) {
        if let Some(pause) = self.slots[index].pause.take() {
            self.count_on(index, pause.since, now);
        }
    }

    /// Countdowns continue where the pause froze them. Times of day are looked
    /// up again, so that none that passed during the pause fires late.
    fn count_on(&mut self, index: usize, since: Timestamp, now: &ZonedDateTime) {
        let slot = &mut self.slots[index];
        slot.end_rest(now.timestamp());
        if slot.counts_down(&self.config.breaks[index].schedule) {
            let frozen = now.timestamp().duration_since(since.max(slot.counted_at));
            slot.due = slot.due.and_then(|due| due.checked_add(frozen).ok());
            // A pause of all breaks that ends later adds only what follows.
            slot.counted_at = now.timestamp();
        } else if slot.looks_up(now.timestamp()) {
            self.schedule(index, now);
        }
    }

    /// When the first pause of a single break ends.
    pub(super) fn next_pause_end(&self) -> Option<Timestamp> {
        let pauses = self.slots.iter().filter_map(|slot| slot.pause);
        pauses.filter_map(|pause| pause.until).min()
    }
}
