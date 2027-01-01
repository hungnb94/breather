use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::{Button, Effect, Engine, Postponed};
use crate::activity::Outcome;
use crate::config::{BreakId, HotkeyAction, Schedule, Span, Timing};
use crate::schedule::next_due_within;
use crate::url::Request;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// The three buttons of the running break.
    Postpone,
    Skip,
    EndEarly,
    /// The next break, or the first enabled one when none is scheduled.
    StartNext,
    Start(BreakId),
    PostponeNext,
    SkipNext,
    /// `None` pauses until `Resume`.
    Pause(Option<Duration>),
    Resume,
    /// Pauses until resumed, or resumes.
    TogglePause,
    /// Holds one break; `None` until it is resumed.
    PauseBreak {
        id: BreakId,
        length: Option<Duration>,
    },
    ResumeBreak(BreakId),
    ResetBreak(BreakId),
    /// Counts every break again from now.
    Reset,
    /// The break comes due after this long, whatever its schedule and its
    /// active hours say. It uses no postpone.
    DueIn {
        id: BreakId,
        minutes: u32,
    },
    /// Postpones the running break, or else the next one, by this long and
    /// under the same limit.
    PostponeFor {
        minutes: u32,
    },
}

impl Engine {
    /// What a URL asks of the break rules now. `None` for the Settings
    /// window, and for a name that no enabled break has.
    pub fn command_asked(&self, request: &Request) -> Option<Command> {
        Some(match request {
            Request::Start { name: None } => Command::StartNext,
            Request::Start { name: Some(name) } => {
                let named = |b: &&crate::config::BreakConfig| b.enabled && b.name == *name;
                Command::Start(self.config.breaks.iter().find(named)?.id)
            }
            Request::Postpone => self.command_for(HotkeyAction::Postpone),
            Request::Skip => self.command_for(HotkeyAction::Skip),
            Request::Pause { minutes } => {
                Command::Pause(minutes.map(|minutes| Duration::from_secs(u64::from(minutes) * 60)))
            }
            Request::Resume => Command::Resume,
            Request::Reset => Command::Reset,
            Request::Settings => return None,
        })
    }

    /// What a press of the shortcut for `action` means now: the button of the
    /// running break, or else the next one.
    pub fn command_for(&self, action: HotkeyAction) -> Command {
        match (action, self.running.is_some()) {
            (HotkeyAction::StartNext, _) => Command::StartNext,
            (HotkeyAction::Postpone, true) => Command::Postpone,
            (HotkeyAction::Postpone, false) => Command::PostponeNext,
            (HotkeyAction::Skip, true) => Command::Skip,
            (HotkeyAction::Skip, false) => Command::SkipNext,
            (HotkeyAction::Pause, _) => Command::TogglePause,
        }
    }

    /// A running break takes only its own buttons; every other command is
    /// ignored then, wherever it comes from. No break is started while the
    /// user is away.
    pub(super) fn command(
        &mut self,
        command: Command,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let running = self.running.is_some();
        match command {
            Command::Postpone | Command::Skip | Command::EndEarly => {
                self.press(command, now, effects);
            }
            Command::PostponeFor { .. } if running => self.press(command, now, effects),
            _ if running => {}
            Command::StartNext | Command::Start(_) if self.away_since.is_some() => {}
            Command::StartNext => {
                let first_enabled = || self.config.breaks.iter().position(|b| b.enabled);
                if let Some(index) = self.next_index().or_else(first_enabled) {
                    self.start(index, now, effects);
                }
            }
            Command::Start(id) => {
                let startable = |b: &crate::config::BreakConfig| b.id == id && b.enabled;
                if let Some(index) = self.config.breaks.iter().position(startable) {
                    self.start(index, now, effects);
                }
            }
            Command::PostponeNext => self.postpone_next(None, now, effects),
            Command::PostponeFor { minutes } => self.postpone_next(Some(minutes), now, effects),
            Command::DueIn { id, minutes } => self.due_in(id, minutes, now),
            Command::SkipNext => self.skip_next(now, effects),
            Command::Pause(length) => self.pause_for(length, now, effects),
            Command::Resume => self.resume(now),
            Command::TogglePause if self.pause.is_some() => self.resume(now),
            Command::TogglePause => self.pause_for(None, now, effects),
            Command::PauseBreak { id, length } => self.pause_break(id, length, now, effects),
            Command::ResumeBreak(id) => {
                if let Some(index) = self.slot_index(id) {
                    self.resume_break(index, now);
                }
            }
            Command::Reset => {
                for index in 0..self.slots.len() {
                    self.reset(index, now);
                }
            }
            Command::ResetBreak(id) => {
                if let Some(index) = self.slot_index(id) {
                    self.reset(index, now);
                }
            }
        }
    }

    fn reset(&mut self, index: usize, now: &ZonedDateTime) {
        self.slots[index].skipped = None;
        self.slots[index].next_occurrence();
        self.schedule(index, now);
    }

    /// Applies to the running break, and only while its button is enabled.
    fn press(&mut self, command: Command, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let (Some(view), Some(index)) = (self.break_view(now), self.running_index()) else {
            return;
        };
        let button = match command {
            Command::Postpone | Command::PostponeFor { .. } => view.postpone,
            Command::Skip => view.skip,
            _ => view.end_early,
        };
        if button != Button::Enabled {
            return;
        }
        match command {
            Command::Postpone => self.postpone_running(index, None, now, effects),
            Command::PostponeFor { minutes } => {
                self.postpone_running(index, Some(minutes), now, effects);
            }
            Command::Skip => {
                self.slots[index].skips.record(now);
                self.usage_changed = true;
                self.finish(now, Timing::Skipped, effects);
            }
            _ => self.finish(now, Timing::End, effects),
        }
    }

    fn postpone_running(
        &mut self,
        index: usize,
        minutes: Option<u32>,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(ended) = self.running.take() {
            self.log_ended(&ended, Outcome::Postponed, now, effects);
        }
        let delay = self.postpone_delay(index, minutes);
        self.record_postpone(index, now);
        let slot = &mut self.slots[index];
        let due = now.timestamp().checked_add(delay).ok();
        slot.set_due(due, now.timestamp());
        slot.postponed = Some(Postponed::Length);
        let id = slot.id;
        effects.push(Effect::EndBreak(id));
        self.run_actions(index, Timing::Postponed, effects);
        self.silence_loops(index, effects);
        self.count_again(id, now);
    }

    /// `None` takes the minutes of the break.
    fn postpone_delay(&self, index: usize, minutes: Option<u32>) -> SignedDuration {
        let own = self.config.breaks[index].controls.postpone_minutes;
        Span::from_minutes(minutes.unwrap_or(own)).duration()
    }

    /// Ignored while all breaks are paused, which would freeze the new time.
    fn due_in(&mut self, id: BreakId, minutes: u32, now: &ZonedDateTime) {
        let enabled = self.config.break_by_id(id).is_some_and(|b| b.enabled);
        let (true, None, Some(index)) = (enabled, self.pause, self.slot_index(id)) else {
            return;
        };
        let at = now.timestamp();
        let slot = &mut self.slots[index];
        slot.pause = None;
        let due = at.checked_add(Span::from_minutes(minutes).duration()).ok();
        slot.set_due(due, at);
        slot.postponed = Some(Postponed::Asked);
    }

    fn record_postpone(&mut self, index: usize, now: &ZonedDateTime) {
        self.slots[index].postpones.record(now);
        self.usage_changed = true;
    }

    /// The break that waits to start, or else the one due first.
    pub(super) fn next_index(&self) -> Option<usize> {
        if let Some(waiting) = self.waiting_index() {
            return Some(waiting);
        }
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| slot.coming_due().map(|due| (due, index)))
            .min()
            .map(|(_, index)| index)
    }

    pub(super) fn may_postpone(&self, index: usize, now: &ZonedDateTime) -> bool {
        let limit = &self.config.breaks[index].controls.postpone_limit;
        self.slots[index].postpones.allows(limit, now)
    }

    pub(super) fn may_skip(&self, index: usize, now: &ZonedDateTime) -> bool {
        let limit = &self.config.breaks[index].controls.skip_limit;
        self.slots[index].skips.allows(limit, now)
    }

    fn postpone_next(
        &mut self,
        minutes: Option<u32>,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) {
        let Some(index) = self.next_index() else {
            return;
        };
        if !self.may_postpone(index, now) {
            return;
        }
        let delay = self.postpone_delay(index, minutes);
        let from = self.counted_up_to(now);
        self.record_postpone(index, now);
        let schedule = &self.config.breaks[index].schedule;
        let slot = &mut self.slots[index];
        if !slot.counts_down(schedule) {
            slot.postponed = Some(Postponed::Time);
        }
        slot.due = slot
            .due
            .and_then(|due| due.max(from).checked_add(delay).ok());
        self.log_unshown(index, Outcome::Postponed, now, effects);
        self.run_actions(index, Timing::Postponed, effects);
    }

    /// The moment the countdowns have reached. A due time before it belongs to
    /// a held break, which is moved on from here.
    fn counted_up_to(&self, now: &ZonedDateTime) -> Timestamp {
        self.pause.map_or(now.timestamp(), |pause| pause.since)
    }

    /// Treats the next break as taken at its due time.
    fn skip_next(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let Some(index) = self.next_index() else {
            return;
        };
        if !self.may_skip(index, now) {
            return;
        }
        let from = self.counted_up_to(now);
        let Some(due) = self.slots[index].due.map(|due| due.max(from)) else {
            return;
        };
        self.log_unshown(index, Outcome::Skipped, now, effects);
        let slot = &mut self.slots[index];
        slot.skips.record(now);
        self.usage_changed = true;
        slot.next_occurrence();
        slot.postponed = None;
        let entry = &mut self.config.breaks[index];
        slot.remember_skipped(&entry.schedule, Some(due));
        let skipped = due.to_zoned_datetime(now.time_zone().clone());
        slot.due = next_due_within(
            &entry.schedule,
            &entry.active_hours,
            &skipped,
            &mut self.rng,
            &self.conditions.events,
        );
        if matches!(entry.schedule, Schedule::Once { .. }) {
            entry.enabled = false;
            self.unsaved = true;
        }
        self.run_actions(index, Timing::Skipped, effects);
    }
}
