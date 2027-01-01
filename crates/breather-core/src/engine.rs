#[cfg(test)]
mod tests;

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use crate::config::{Anchor, Appearance, BreakConfig, BreakId, Config, Schedule, Span};
use crate::limits::Usage;
use crate::schedule::{Rng, next_due, next_due_within};

const COUNTDOWN_STEP: Duration = Duration::from_secs(1);
const LONGEST_NAP: Duration = Duration::from_secs(15);
const FINE_GRAINED_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Tick { idle: Duration },
    ConfigChanged(Config),
    Command(Command),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Postpone,
    Skip,
    EndEarly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Hidden,
    /// Still locked, or no uses left.
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    ShowBreak(BreakView),
    UpdateBreak(BreakView),
    EndBreak(BreakId),
    Save(Config),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakView {
    pub id: BreakId,
    pub name: String,
    pub duration: Span,
    pub remaining: Duration,
    pub appearance: Appearance,
    pub postpone: Button,
    pub skip: Button,
    pub end_early: Button,
    pub lock_remaining: Duration,
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    id: BreakId,
    due: Option<Timestamp>,
    /// Lost its turn; counts again once the running break ends.
    deferred: bool,
    postpones: Usage,
    skips: Usage,
}

#[derive(Debug, Clone, Copy)]
struct Running {
    id: BreakId,
    started: Timestamp,
    ends: Timestamp,
}

/// The break rules. It never reads a clock: every call brings the time.
#[derive(Debug)]
pub struct Engine {
    config: Config,
    /// One per break, in the order of `config.breaks`.
    slots: Vec<Slot>,
    running: Option<Running>,
    rng: Rng,
    unsaved: bool,
}

impl Engine {
    pub fn new(config: Config, now: &ZonedDateTime, seed: u64) -> Self {
        let slots = config.breaks.iter().map(|b| Slot::idle(b.id)).collect();
        let mut engine = Self {
            config,
            slots,
            running: None,
            rng: Rng::new(seed),
            unsaved: false,
        };
        for index in 0..engine.slots.len() {
            engine.schedule(index, now);
        }
        engine
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn handle(&mut self, now: &ZonedDateTime, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            Event::Tick { .. } => self.tick(now, &mut effects),
            Event::ConfigChanged(config) => self.reconfigure(config, now, &mut effects),
            Event::Command(command) => self.command(command, now, &mut effects),
        }
        if std::mem::take(&mut self.unsaved) {
            effects.push(Effect::Save(self.config.clone()));
        }
        effects
    }

    /// How long the caller may sleep before the next `Tick`. `None` when only
    /// an event can change anything.
    pub fn next_wakeup(&self, now: &ZonedDateTime) -> Option<Duration> {
        let now = now.timestamp();
        if let Some(running) = self.running {
            return Some(until(now, running.ends).min(COUNTDOWN_STEP));
        }
        let left = until(now, self.slots.iter().filter_map(|slot| slot.due).min()?);
        Some(if left <= FINE_GRAINED_WINDOW {
            left.min(COUNTDOWN_STEP)
        } else {
            (left - FINE_GRAINED_WINDOW).min(LONGEST_NAP)
        })
    }

    fn tick(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        if self
            .running
            .is_some_and(|running| now.timestamp() >= running.ends)
        {
            self.finish(now, effects);
        }
        let shown_before = self.running.map(|running| running.id);
        self.start_due(now, effects);
        if shown_before.is_some()
            && shown_before == self.running.map(|running| running.id)
            && let Some(view) = self.break_view(now)
        {
            effects.push(Effect::UpdateBreak(view));
        }
    }

    /// The upper break wins a clash. It also replaces a running break below it,
    /// so that a short break never costs a long one.
    fn start_due(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let mut winner = None;
        for index in 0..self.slots.len() {
            if self.slots[index]
                .due
                .is_none_or(|due| due > now.timestamp())
            {
                continue;
            }
            if !self.config.breaks[index].active_hours.contains(now) {
                self.schedule(index, now);
                continue;
            }
            let outranks_running = self.running_index().is_none_or(|running| index < running);
            if winner.is_none() && outranks_running {
                winner = Some(index);
            } else {
                self.defer(index);
            }
        }
        let Some(winner) = winner else {
            return;
        };
        if let Some(replaced) = self.running_index() {
            effects.push(Effect::EndBreak(self.slots[replaced].id));
            self.defer(replaced);
        }
        self.start(winner, now, effects);
    }

    fn start(&mut self, index: usize, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let entry = &self.config.breaks[index];
        let id = entry.id;
        let started = now.timestamp();
        let ends = started
            .checked_add(entry.duration.duration())
            .unwrap_or(started);
        let due = match entry.schedule {
            Schedule::Every {
                from: Anchor::BreakStart,
                ..
            }
            | Schedule::Random {
                from: Anchor::BreakStart,
                ..
            } => next_due_within(&entry.schedule, &entry.active_hours, now, &mut self.rng),
            _ => None,
        };
        self.slots[index].set_due(due);
        self.running = Some(Running { id, started, ends });
        if let Some(view) = self.break_view(now) {
            effects.push(Effect::ShowBreak(view));
        }
    }

    /// Applies to the running break, and only while its button is enabled.
    fn command(&mut self, command: Command, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let (Some(view), Some(index)) = (self.break_view(now), self.running_index()) else {
            return;
        };
        let button = match command {
            Command::Postpone => view.postpone,
            Command::Skip => view.skip,
            Command::EndEarly => view.end_early,
        };
        if button != Button::Enabled {
            return;
        }
        match command {
            Command::Postpone => self.postpone_running(index, now, effects),
            Command::Skip => {
                self.slots[index].skips.record(now);
                self.finish(now, effects);
            }
            Command::EndEarly => self.finish(now, effects),
        }
    }

    fn postpone_running(&mut self, index: usize, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        self.running = None;
        let delay = Span::from_minutes(self.config.breaks[index].controls.postpone_minutes);
        let slot = &mut self.slots[index];
        slot.postpones.record(now);
        slot.set_due(now.timestamp().checked_add(delay.duration()).ok());
        let id = slot.id;
        effects.push(Effect::EndBreak(id));
        self.count_again(id, now);
    }

    fn finish(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let Some(ended) = self.running.take() else {
            return;
        };
        effects.push(Effect::EndBreak(ended.id));
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.id == ended.id) {
            slot.postpones.next_occurrence();
            slot.skips.next_occurrence();
        }
        self.count_again(ended.id, now);
    }

    /// Restarts the countdowns that waited for `ended` to be over.
    fn count_again(&mut self, ended: BreakId, now: &ZonedDateTime) {
        for index in 0..self.slots.len() {
            let slot = self.slots[index];
            let ran_out = slot.id == ended && slot.due.is_none_or(|due| due <= now.timestamp());
            if slot.deferred || ran_out {
                self.schedule(index, now);
            }
        }
    }

    fn reconfigure(&mut self, config: Config, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let old = std::mem::replace(&mut self.config, config);
        let old_slots = std::mem::take(&mut self.slots);
        self.unsaved = true;
        for index in 0..self.config.breaks.len() {
            let entry = &self.config.breaks[index];
            let previous = old_slots
                .iter()
                .zip(&old.breaks)
                .find(|(_, before)| before.id == entry.id);
            let mut slot = previous.map_or_else(|| Slot::idle(entry.id), |(slot, _)| *slot);
            let keeps_countdown = previous.is_some_and(|(_, before)| same_timing(before, entry));
            if !keeps_countdown {
                slot.set_due(None);
            }
            self.slots.push(slot);
            if !keeps_countdown && self.running.is_none_or(|running| running.id != entry.id) {
                self.schedule(index, now);
            }
        }
        let Some(running) = self.running else {
            return;
        };
        match self.config.break_by_id(running.id) {
            Some(entry) if entry.enabled => {
                if let Some(view) = self.break_view(now) {
                    effects.push(Effect::UpdateBreak(view));
                }
            }
            _ => self.finish(now, effects),
        }
    }

    /// Sets the next due time counted from `now`, and switches off a one-time
    /// break whose moment has passed.
    fn schedule(&mut self, index: usize, now: &ZonedDateTime) {
        let entry = &mut self.config.breaks[index];
        let mut due = None;
        if entry.enabled {
            due = next_due_within(&entry.schedule, &entry.active_hours, now, &mut self.rng);
            let passed = due.is_none()
                && matches!(entry.schedule, Schedule::Once { .. })
                && next_due(&entry.schedule, now, &mut self.rng).is_none();
            if passed {
                entry.enabled = false;
                self.unsaved = true;
            }
        }
        self.slots[index].set_due(due);
    }

    fn defer(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        slot.due = None;
        slot.deferred = true;
    }

    fn running_index(&self) -> Option<usize> {
        let running = self.running?;
        self.slots.iter().position(|slot| slot.id == running.id)
    }

    fn break_view(&self, now: &ZonedDateTime) -> Option<BreakView> {
        let running = self.running?;
        let index = self.running_index()?;
        let (entry, slot) = (&self.config.breaks[index], &self.slots[index]);
        let controls = &entry.controls;
        let unlocks = running
            .started
            .checked_add(Span::from_secs(controls.lock_seconds).duration())
            .unwrap_or(running.started);
        let lock_remaining = until(now.timestamp(), unlocks);
        let locked = !lock_remaining.is_zero();
        Some(BreakView {
            id: entry.id,
            name: entry.name.clone(),
            duration: entry.duration,
            remaining: until(now.timestamp(), running.ends),
            appearance: entry.appearance,
            postpone: button(
                controls.show_postpone,
                !locked && slot.postpones.allows(&controls.postpone_limit, now),
            ),
            skip: button(
                controls.show_skip,
                !locked && slot.skips.allows(&controls.skip_limit, now),
            ),
            end_early: button(controls.allow_end_early, !locked),
            lock_remaining,
        })
    }
}

impl Slot {
    fn idle(id: BreakId) -> Self {
        Self {
            id,
            due: None,
            deferred: false,
            postpones: Usage::default(),
            skips: Usage::default(),
        }
    }

    fn set_due(&mut self, due: Option<Timestamp>) {
        self.due = due;
        self.deferred = false;
    }
}

fn button(shown: bool, usable: bool) -> Button {
    match (shown, usable) {
        (false, _) => Button::Hidden,
        (true, false) => Button::Disabled,
        (true, true) => Button::Enabled,
    }
}

fn same_timing(before: &BreakConfig, after: &BreakConfig) -> bool {
    before.enabled == after.enabled
        && before.schedule == after.schedule
        && before.active_hours == after.active_hours
}

/// Zero when `to` is not ahead of `from`.
fn until(from: Timestamp, to: Timestamp) -> Duration {
    if to > from {
        to.duration_since(from).unsigned_abs()
    } else {
        Duration::ZERO
    }
}
