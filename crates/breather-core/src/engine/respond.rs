//! Answers what another app asks, and says why when nothing can be done.

use std::ops::RangeInclusive;
use std::time::Duration;

use jiff::ZonedDateTime;

use super::{Button, Command, Effect, Engine};
use crate::ask::{Answer, Ask, BreakStatus, Refusal};
use crate::config::BreakId;

const ASKED_MINUTES: RangeInclusive<u32> = 1..=7 * 24 * 60;

/// The buttons of the break on screen that can be asked for.
#[derive(Debug, Clone, Copy)]
enum Pressed {
    Postpone,
    Skip,
}

impl Engine {
    /// Does what is asked through the commands of the menu, so that the same
    /// limits hold. A refused request changes nothing.
    pub fn respond(
        &mut self,
        now: &ZonedDateTime,
        ask: Ask,
    ) -> (Result<Answer, Refusal>, Vec<Effect>) {
        let command = match ask {
            Ask::Breaks => return (Ok(self.listed_breaks()), Vec::new()),
            Ask::Status { id } => return (self.status_of(id), Vec::new()),
            Ask::Start { id } => self.asked_start(id),
            Ask::Postpone { minutes } => self.asked_postpone(minutes, now),
            Ask::Skip => self.pressable(Pressed::Skip, now).map(|()| Command::Skip),
            Ask::Pause { id, minutes } => self.asked_pause(id, minutes),
            Ask::Resume { id } => self.asked_resume(id),
            Ask::Reset { id } => self.asked_of(id, Command::Reset, Command::ResetBreak),
            Ask::DueIn { id, minutes } => self.asked_due_in(id, minutes),
        };
        let mut effects = Vec::new();
        let answer = command.map(|command| {
            self.command(command, now, &mut effects);
            self.settle(now, &mut effects);
            Answer::Done
        });
        (answer, effects)
    }

    fn listed_breaks(&self) -> Answer {
        let named = self.config.breaks.iter();
        Answer::Breaks(named.map(|b| (b.id, b.name.clone())).collect())
    }

    fn status_of(&self, id: BreakId) -> Result<Answer, Refusal> {
        let index = self.slot_index(id).ok_or(Refusal::BreakGone)?;
        let (entry, slot) = (&self.config.breaks[index], &self.slots[index]);
        let paused = self.pause.is_some() || slot.pause.is_some();
        Ok(Answer::Status(BreakStatus {
            name: entry.name.clone(),
            enabled: entry.enabled,
            paused,
            shown: self.running_index() == Some(index),
            due: slot.due.filter(|_| !paused),
        }))
    }

    fn asked_start(&self, id: Option<BreakId>) -> Result<Command, Refusal> {
        if let Some(id) = id {
            self.usable(id)?;
        }
        self.nothing_on_screen()?;
        if self.away_since.is_some() {
            return Err(Refusal::UserAway);
        }
        if !self.config.breaks.iter().any(|b| b.enabled) {
            return Err(Refusal::NothingScheduled);
        }
        Ok(id.map_or(Command::StartNext, Command::Start))
    }

    fn asked_postpone(&self, minutes: u32, now: &ZonedDateTime) -> Result<Command, Refusal> {
        in_range(minutes)?;
        if self.running.is_some() {
            self.pressable(Pressed::Postpone, now)?;
        } else {
            let index = self.next_index().ok_or(Refusal::NothingScheduled)?;
            if !self.may_postpone(index, now) {
                return Err(Refusal::NoneLeft);
            }
        }
        Ok(Command::PostponeFor { minutes })
    }

    fn asked_pause(&self, id: Option<BreakId>, minutes: Option<u32>) -> Result<Command, Refusal> {
        minutes.map_or(Ok(()), in_range)?;
        let length = minutes.map(|minutes| Duration::from_secs(u64::from(minutes) * 60));
        let one = |id| Command::PauseBreak { id, length };
        self.asked_of(id, Command::Pause(length), one)
    }

    /// One break alone cannot go on while all are paused.
    fn asked_resume(&self, id: Option<BreakId>) -> Result<Command, Refusal> {
        let command = self.asked_of(id, Command::Resume, Command::ResumeBreak)?;
        if id.is_some() {
            self.not_all_paused()?;
        }
        Ok(command)
    }

    /// `all` without an id, or else what `one` makes of it.
    fn asked_of(
        &self,
        id: Option<BreakId>,
        all: Command,
        one: impl FnOnce(BreakId) -> Command,
    ) -> Result<Command, Refusal> {
        if let Some(id) = id {
            self.usable(id)?;
        }
        self.nothing_on_screen()?;
        Ok(id.map_or(all, one))
    }

    fn asked_due_in(&self, id: BreakId, minutes: u32) -> Result<Command, Refusal> {
        in_range(minutes)?;
        self.usable(id)?;
        self.nothing_on_screen()?;
        self.not_all_paused()?;
        Ok(Command::DueIn { id, minutes })
    }

    fn not_all_paused(&self) -> Result<(), Refusal> {
        match self.pause {
            Some(_) => Err(Refusal::Paused),
            None => Ok(()),
        }
    }

    fn usable(&self, id: BreakId) -> Result<(), Refusal> {
        let entry = self.config.break_by_id(id).ok_or(Refusal::BreakGone)?;
        if entry.enabled {
            Ok(())
        } else {
            Err(Refusal::BreakOff)
        }
    }

    fn nothing_on_screen(&self) -> Result<(), Refusal> {
        match self.running {
            Some(_) => Err(Refusal::BreakOnScreen),
            None => Ok(()),
        }
    }

    fn pressable(&self, pressed: Pressed, now: &ZonedDateTime) -> Result<(), Refusal> {
        let view = self.break_view(now).ok_or(Refusal::NoBreakShown)?;
        let button = match pressed {
            Pressed::Postpone => view.postpone,
            Pressed::Skip => view.skip,
        };
        match button {
            Button::Enabled => Ok(()),
            Button::Hidden => Err(Refusal::NotOffered),
            Button::Disabled if view.lock_remaining.is_zero() => Err(Refusal::NoneLeft),
            Button::Disabled => Err(Refusal::Locked),
        }
    }
}

fn in_range(minutes: u32) -> Result<(), Refusal> {
    if ASKED_MINUTES.contains(&minutes) {
        Ok(())
    } else {
        Err(Refusal::MinutesOutOfRange)
    }
}
