mod actions;
mod away;
mod command;
mod menu_view;
mod pause;
mod record;
mod respond;
mod rules;
#[cfg(test)]
mod tests;
mod waiting;

use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::activity::{Outcome, Record};
use crate::conditions::Snapshot;
use crate::config::{
    ActionId, Anchor, Appearance, Background, BreakConfig, BreakId, Config, DEFAULT_COLOR, Minute,
    Rgb, RuleId, RuleOutcome, Schedule, Span, Timing,
};
use crate::idle::{AWAY_AFTER, Credit, Rest, credit, replaces_break};
use crate::limits::Usage;
use crate::schedule::{Rng, next_due, next_due_within};
use crate::theme::{Look, ThemeId};
use crate::usage_store::{BreakUsage, UsageFile};

pub use actions::ActionRun;
pub use command::Command;
pub use menu_view::{Hold, MenuView, PausedBreak, Status};
pub use rules::SCRIPT_LIMIT;
pub use waiting::PromptView;

const COUNTDOWN_STEP: Duration = Duration::from_secs(1);
const LONGEST_NAP: Duration = Duration::from_secs(15);
const FINE_GRAINED_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Tick {
        idle: Duration,
    },
    ConfigChanged(Config),
    Command(Command),
    /// The Mac is going to sleep, switched its screens off or was locked.
    Away,
    /// `slept` is how long the Mac was not running.
    Woke {
        slept: Duration,
    },
    /// The wall clock moved by `shift` against elapsed time, or the time zone
    /// changed.
    ClockChanged {
        shift: SignedDuration,
    },
    /// What the rules watch changed.
    Conditions(Snapshot),
    /// What the script of a rule said, to the run that `check` numbers.
    ScriptAnswered {
        rule: RuleId,
        check: u64,
        matched: bool,
    },
    /// The app is about to quit.
    Quitting,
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
    MenuChanged(MenuView),
    Save(Config),
    /// Today's counts changed and have to outlast a restart.
    SaveUsage(UsageFile),
    /// Something happened to a break that goes into the log.
    Log(Record),
    RunAction(ActionRun),
    /// The sounds that repeat for this break have to stop. It follows the
    /// actions of that moment, so that one of them can fade the sounds out.
    SilenceLoops(BreakId),
    /// Run the script of a rule, for at most `SCRIPT_LIMIT`, and answer with
    /// `Event::ScriptAnswered`.
    CheckScript {
        rule: RuleId,
        check: u64,
        path: String,
    },
    /// Ask whether a due break may start, or bring the question up to date.
    /// The answers are `StartNext`, `PostponeNext` and `SkipNext`.
    AskToStart(PromptView),
    /// The question is moot.
    EndPrompt,
}

/// How often the break was put off, skipped and run in full today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub postponed: u32,
    pub skipped: u32,
    pub completed: u32,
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
    /// `None` unless the break shows them.
    pub counts: Option<Counts>,
    pub look: Look,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Postponed {
    /// Put off while on screen: a length of time, which counts down.
    Length,
    /// A fixed time moved on, which stays a time of day.
    Time,
    /// Made due by the user after a length of time, which counts down and
    /// holds outside the active hours too.
    Asked,
}

#[derive(Debug, Clone)]
struct Slot {
    id: BreakId,
    due: Option<Timestamp>,
    /// When `due` was last counted; a pause only moves what was counting.
    counted_at: Timestamp,
    /// Lost its turn; counts again once the running break ends.
    deferred: bool,
    /// Came due but is kept off screen for now.
    held: bool,
    /// Since when it has been waiting for scripts to answer.
    asking_since: Option<Timestamp>,
    /// The script rule this break rests by.
    resting_on: Option<RuleId>,
    postponed: Option<Postponed>,
    /// Up to here fixed times were skipped, by the user or by a rest; nothing
    /// up to it is due again.
    skipped: Option<Timestamp>,
    postpones: Usage,
    skips: Usage,
    /// The runs that took their full time.
    completions: Usage,
    /// How often it has started.
    turns: u32,
    /// The theme of its last start.
    shown: Option<ThemeId>,
    /// The rest going on, as it counts for this break.
    rest: Option<Rest>,
    /// The rest without input that has stood in for this break, not yet
    /// logged.
    stood_in: Option<record::NaturalBreak>,
    /// A rest cannot reach back before this: a break or a pause ended here.
    rest_floor: Timestamp,
    /// This break alone is held; lost when the app quits.
    pause: Option<pause::Pause>,
}

#[derive(Debug, Clone)]
struct Running {
    id: BreakId,
    /// Of the break when it started.
    name: String,
    started: Timestamp,
    ends: Timestamp,
    look: Look,
}

/// The break rules. It never reads a clock: every call brings the time.
#[derive(Debug)]
pub struct Engine {
    config: Config,
    /// One per break, in the order of `config.breaks`.
    slots: Vec<Slot>,
    running: Option<Running>,
    pause: Option<pause::Pause>,
    away_since: Option<Timestamp>,
    menu: Option<MenuView>,
    rng: Rng,
    unsaved: bool,
    usage_changed: bool,
    /// The actions before a start that ran for the time now ahead.
    warned: Vec<(BreakId, ActionId)>,
    conditions: Snapshot,
    checks: Vec<rules::Check>,
    waiting: Option<waiting::Waiting>,
    /// The question on screen.
    prompt: Option<PromptView>,
    /// Numbers the script runs, so that a late answer is not taken.
    runs: u64,
}

impl Engine {
    pub fn new(config: Config, now: &ZonedDateTime, seed: u64) -> Self {
        let slots = config
            .breaks
            .iter()
            .map(|b| Slot::idle(b.id, now.timestamp()))
            .collect();
        let mut engine = Self {
            config,
            slots,
            running: None,
            pause: None,
            away_since: None,
            menu: None,
            rng: Rng::new(seed),
            unsaved: false,
            usage_changed: false,
            warned: Vec::new(),
            conditions: Snapshot::default(),
            checks: Vec::new(),
            waiting: None,
            prompt: None,
            runs: 0,
        };
        for index in 0..engine.slots.len() {
            engine.schedule(index, now);
        }
        engine
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Takes over the counts saved before the app was closed. Call before the
    /// first event.
    pub fn restore_usage(&mut self, saved: &UsageFile) {
        for slot in &mut self.slots {
            if let Some(kept) = saved.breaks.iter().find(|kept| kept.id == slot.id) {
                slot.postpones = kept.postpones;
                slot.skips = kept.skips;
                slot.completions = kept.completions;
                slot.turns = kept.turns;
                slot.shown.clone_from(&kept.shown);
            }
        }
    }

    fn usage_file(&self) -> UsageFile {
        let breaks = self
            .slots
            .iter()
            .map(|slot| BreakUsage {
                id: slot.id,
                postpones: slot.postpones,
                skips: slot.skips,
                completions: slot.completions,
                turns: slot.turns,
                shown: slot.shown.clone(),
            })
            .collect();
        UsageFile { breaks }
    }

    pub fn handle(&mut self, now: &ZonedDateTime, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            Event::Tick { idle } => self.tick(now, idle, &mut effects),
            Event::ConfigChanged(config) => self.reconfigure(config, now, &mut effects),
            Event::Command(command) => self.command(command, now, &mut effects),
            Event::Away => self.go_away(now),
            Event::Woke { slept } => self.wake(now, slept, &mut effects),
            Event::ClockChanged { shift } => self.clock_changed(now, shift),
            Event::Conditions(conditions) => self.follow_conditions(conditions, now),
            Event::ScriptAnswered {
                rule,
                check,
                matched,
            } => self.script_answered(rule, check, matched, now.timestamp()),
            Event::Quitting => return self.quit(now),
        }
        self.settle(now, &mut effects);
        effects
    }

    /// Brings what follows from the state up to date, and reports what of it
    /// changed.
    fn settle(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        self.settle_waiting(now);
        self.warn(now, effects);
        self.follow_prompt(now, effects);
        if std::mem::take(&mut self.unsaved) {
            effects.push(Effect::Save(self.config.clone()));
        }
        if std::mem::take(&mut self.usage_changed) {
            effects.push(Effect::SaveUsage(self.usage_file()));
        }
        let menu = self.menu_view(now);
        if self.menu.as_ref() != Some(&menu) {
            self.menu = Some(menu.clone());
            effects.push(Effect::MenuChanged(menu));
        }
    }

    /// A calendar break follows its events while its time is still ahead. One
    /// that is due or was put off stays as it is.
    fn follow_conditions(&mut self, conditions: Snapshot, now: &ZonedDateTime) {
        let events_changed = conditions.events != self.conditions.events;
        self.conditions = conditions;
        if !events_changed {
            return;
        }
        let running = self.running_index();
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            let follows = !slot.is_due(now.timestamp())
                && !slot.deferred
                && slot.postponed.is_none()
                && running != Some(index)
                && matches!(
                    self.config.breaks[index].schedule,
                    Schedule::Calendar { .. }
                );
            if follows {
                self.set_next_due(index, now);
            }
        }
    }

    /// How long the caller may sleep before the next `Tick`. `None` when only
    /// an event can change anything.
    pub fn next_wakeup(&self, now: &ZonedDateTime) -> Option<Duration> {
        // A running break ends on time with nobody there to see it, but one
        // that stays has nothing left to count.
        let held_up = self.awaits_end(now.timestamp());
        if self.away_since.is_some() && (self.running.is_none() || held_up) {
            return None;
        }
        let zoned = now;
        let now = now.timestamp();
        if let Some(running) = self.running.as_ref().filter(|_| !held_up) {
            return Some(to_next_second(until(now, running.ends)));
        }
        if let Some(waiting) = &self.waiting {
            return Some(waiting.to_next_second(now));
        }
        let resume_by = self
            .next_pause_end()
            .map(|end| until(now, end).min(LONGEST_NAP));
        if let Some(pause) = self.pause {
            let end = pause.until.map(|end| until(now, end).min(LONGEST_NAP));
            return end.into_iter().chain(resume_by).min();
        }
        let nap = self.nap_until_due(zoned);
        let answer_by = self.script_deadline().map(|at| until(now, at));
        nap.into_iter().chain(answer_by).chain(resume_by).min()
    }

    fn nap_until_due(&self, zoned: &ZonedDateTime) -> Option<Duration> {
        let now = zoned.timestamp();
        // A held break is due in the past and would keep the timer spinning.
        let held = |slot: &Slot| slot.held && slot.is_due(now);
        let counting = self.slots.iter().filter(|slot| !held(slot));
        let Some(due) = counting.filter_map(Slot::coming_due).min() else {
            return self.slots.iter().any(held).then_some(LONGEST_NAP);
        };
        let left = until(
            now,
            self.next_warning(zoned)
                .map_or(due, |warning| due.min(warning)),
        );
        Some(if left <= FINE_GRAINED_WINDOW {
            to_next_second(left)
        } else {
            (left - FINE_GRAINED_WINDOW).min(LONGEST_NAP)
        })
    }

    fn tick(&mut self, now: &ZonedDateTime, idle: Duration, effects: &mut Vec<Effect>) {
        self.finish_if_over(now, effects);
        self.end_expired_pause(now);
        self.give_up_on_late_scripts(now.timestamp());
        let shown_before = self.running.as_ref().map(|running| running.id);
        let absent = self
            .away_since
            .map_or(Duration::ZERO, |since| until(since, now.timestamp()));
        self.follow_rest(now, idle.max(absent), effects);
        if self.pause.is_none() && self.away_since.is_none() {
            self.start_due(now, idle, effects);
        } else {
            self.forget_scripts();
        }
        if shown_before.is_some()
            && shown_before == self.running.as_ref().map(|running| running.id)
            && let Some(view) = self.break_view(now)
        {
            effects.push(Effect::UpdateBreak(view));
        }
    }

    /// Credits time without input, counted back to the last input, and time
    /// under a rest rule to the countdowns. A running break or a pause is not
    /// such a rest, and neither is time without input for a break that has
    /// come due and waits to start.
    fn follow_rest(&mut self, now: &ZonedDateTime, idle: Duration, effects: &mut Vec<Effect>) {
        if self.running.is_some() || self.pause.is_some() {
            for slot in &mut self.slots {
                slot.rest = None;
                slot.resting_on = None;
            }
            self.close_natural_break(now, effects);
            return;
        }
        let waiting = self.waiting_index();
        for index in 0..self.slots.len() {
            if self.slots[index].pause.is_some() {
                self.slots[index].rest = None;
                self.slots[index].resting_on = None;
                continue;
            }
            let ruled = self.rests_by_rule(index, now);
            let idle = if waiting == Some(index) {
                if !ruled {
                    self.slots[index].end_rest(now.timestamp());
                    continue;
                }
                Duration::ZERO
            } else {
                idle
            };
            if let Some(rested) = self.slots[index].follow_rest(now.timestamp(), idle, ruled) {
                // A rest by rule alone is not the user's own.
                let natural = !ruled || idle >= AWAY_AFTER;
                let since = self.slots[index].rest_since(now.timestamp(), rested.1);
                self.credit_rest(index, rested, natural.then_some(since), now);
            }
        }
        self.close_natural_break_if_over(now, effects);
    }

    /// `since` is the start of a rest that is the user's own, `None` for one a
    /// rule asks for.
    fn credit_rest(
        &mut self,
        index: usize,
        rested: (Duration, Duration),
        since: Option<Timestamp>,
        now: &ZonedDateTime,
    ) {
        let stood_in = match self.config.breaks[index].schedule {
            Schedule::Every { interval, .. } => self.credit_countdown(index, interval, rested, now),
            Schedule::Random { max, .. } => self.credit_countdown(index, max, rested, now),
            Schedule::Hourly { .. } => {
                // The mark is dropped once; the rest may go on long after.
                self.drop_close_mark(index, rested.1, now) || self.slots[index].stood_in.is_some()
            }
            Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. } => false,
        };
        if let Some(since) = since.filter(|_| stood_in) {
            let length = rested.1;
            self.slots[index].stood_in = Some(record::NaturalBreak { since, length });
        }
    }

    fn credit_countdown(
        &mut self,
        index: usize,
        cycle: Span,
        rested: (Duration, Duration),
        now: &ZonedDateTime,
    ) -> bool {
        let Some(due) = self.slots[index].due else {
            return false;
        };
        let mode = self.config.breaks[index].natural_break;
        let cycle = Duration::from_secs(u64::from(cycle.as_secs()));
        match credit(mode, due, cycle, rested, now.timestamp()) {
            Credit::Due(moved) => {
                self.slots[index].due = Some(moved);
                false
            }
            Credit::CountAgain => {
                self.slots[index].next_occurrence();
                self.schedule(index, now);
                true
            }
        }
    }

    /// A rest that stands for the break also drops the fixed times that would
    /// follow it closely. Returns whether one was dropped.
    fn drop_close_mark(&mut self, index: usize, total: Duration, now: &ZonedDateTime) -> bool {
        let entry = &self.config.breaks[index];
        let Schedule::Hourly { minutes } = &entry.schedule else {
            return false;
        };
        if !replaces_break(entry.natural_break, total) {
            return false;
        }
        let Some(earliest) = half_a_gap_after(minutes, now) else {
            return false;
        };
        let slot = &mut self.slots[index];
        if slot.due.is_none_or(|due| due >= earliest.timestamp()) {
            return false;
        }
        slot.skipped = Some(earliest.timestamp());
        slot.next_occurrence();
        self.schedule(index, now);
        true
    }

    /// The upper break wins a clash. It also replaces a running break below it,
    /// so that a short break never costs a long one. A break a rule keeps off
    /// screen takes no part in a clash, and one that waits for a good moment
    /// makes those below it wait as well.
    fn start_due(&mut self, now: &ZonedDateTime, idle: Duration, effects: &mut Vec<Effect>) {
        let mut winner = None;
        // A break that waits for its scripts lets none below it start.
        let mut asking = false;
        let mut wanted = Vec::new();
        for index in 0..self.slots.len() {
            self.slots[index].held = false;
            if !self.slots[index].is_due(now.timestamp()) || self.slots[index].pause.is_some() {
                continue;
            }
            let asked = self.slots[index].postponed == Some(Postponed::Asked);
            if !asked && !self.config.breaks[index].active_hours.contains(now) {
                self.schedule(index, now);
                continue;
            }
            if self.running_index().is_some_and(|running| index >= running) {
                self.defer(index);
                continue;
            }
            if self.gives_way(index, now.timestamp(), now) {
                self.pass_over(index, now);
                continue;
            }
            if self.ask_scripts(index, now, effects) {
                asking = true;
                self.hold(index, now, &mut wanted);
                continue;
            }
            match self.rule_outcome(index, now) {
                Some(RuleOutcome::Skip) => {
                    self.log_unshown(index, Outcome::SkippedByRule, now, effects);
                    self.pass_over(index, now);
                }
                Some(RuleOutcome::Postpone { minutes }) => {
                    self.postpone_by_rule(index, minutes, now);
                }
                Some(RuleOutcome::Rest) if self.rests_by_rule(index, now) => {
                    self.remember_resting_script(index, now);
                    self.hold(index, now, &mut wanted);
                }
                Some(RuleOutcome::Rest) | None if asking => self.hold(index, now, &mut wanted),
                Some(RuleOutcome::Rest) | None => match winner {
                    None => winner = Some(index),
                    // It keeps its turn while the one above may still give up.
                    Some(upper) if self.may_wait(upper) => self.hold(index, now, &mut wanted),
                    Some(_) => self.defer(index),
                },
            }
        }
        // A break on screen is replaced at once, as the user rests already.
        let waiting = winner
            .filter(|&index| self.running.is_none() && self.waits(index, now.timestamp(), idle));
        // One that a rule now keeps off screen, say, waits no longer.
        if waiting.is_none() {
            self.waiting = None;
        }
        let mut kept = Vec::new();
        if let Some(index) = waiting {
            self.hold(index, now, &mut kept);
        }
        self.settle_scripts(&wanted, &kept, now.timestamp(), effects);
        let Some(winner) = winner.filter(|_| waiting.is_none()) else {
            return;
        };
        if let Some(replaced) = self.running_index() {
            self.replace(replaced, now, effects);
        }
        self.start(winner, now, effects);
    }

    /// Whether the break, due at `at`, is to be passed over because one above
    /// it comes soon after. One that a rule keeps off screen is not coming.
    fn gives_way(&self, index: usize, at: Timestamp, now: &ZonedDateTime) -> bool {
        let Some(minutes) = self.config.breaks[index].skip_before_upper else {
            return false;
        };
        let soon = rules::after(at, Span::from_minutes(minutes).duration().unsigned_abs());
        (0..index).any(|upper| {
            let coming = self.slots[upper].coming_due();
            coming.is_some_and(|due| due <= soon) && !self.ruled_out(upper, now)
        })
    }

    /// Counts the breaks below `ended` again that ask for it.
    fn restart_below(&mut self, ended: usize, now: &ZonedDateTime) {
        for index in ended + 1..self.slots.len() {
            let entry = &self.config.breaks[index];
            let repeats = matches!(
                entry.schedule,
                Schedule::Every { .. } | Schedule::Random { .. }
            );
            if entry.restart_after_upper && repeats {
                self.schedule(index, now);
            }
        }
    }

    /// Takes the running break off screen to make room for one above it.
    fn replace(&mut self, index: usize, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        effects.push(Effect::EndBreak(self.slots[index].id));
        if let Some(ended) = self.running.take() {
            let outcome = Self::outcome_of(&ended, Timing::End, now.timestamp());
            self.log_ended(&ended, outcome, now, effects);
            self.running = Some(ended);
        }
        // Only one that stayed on screen has had its time when it is replaced.
        if self.awaits_end(now.timestamp()) {
            self.record_completion(index, now);
        }
        self.run_actions(index, Timing::End, effects);
        self.silence_loops(index, effects);
        self.defer(index);
    }

    fn start(&mut self, index: usize, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        self.close_natural_break(now, effects);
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
            } => next_due_within(
                &entry.schedule,
                &entry.active_hours,
                now,
                &mut self.rng,
                &self.conditions.events,
            ),
            _ => None,
        };
        let look = draw_look(entry, &mut self.slots[index], &mut self.rng);
        self.usage_changed = true;
        self.slots[index].set_due(due, started);
        self.running = Some(Running {
            id,
            name: self.config.breaks[index].name.clone(),
            started,
            ends,
            look,
        });
        self.forget_warnings(id);
        if let Some(view) = self.break_view(now) {
            effects.push(Effect::ShowBreak(view));
        }
        self.run_actions(index, Timing::Start, effects);
    }

    /// Whether the time of the break on screen is up and it stays until the
    /// user ends it.
    fn awaits_end(&self, now: Timestamp) -> bool {
        let over = self
            .running
            .as_ref()
            .is_some_and(|running| now >= running.ends);
        over && self
            .running_index()
            .is_some_and(|index| self.config.breaks[index].stay_until_ended)
    }

    fn finish_if_over(&mut self, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let at = now.timestamp();
        if self
            .running
            .as_ref()
            .is_some_and(|running| at >= running.ends)
            && !self.awaits_end(at)
        {
            self.finish(now, Timing::End, effects);
        }
    }

    /// Takes the break off screen and runs its actions for `how` it ended.
    fn finish(&mut self, now: &ZonedDateTime, how: Timing, effects: &mut Vec<Effect>) {
        let Some(ended) = self.running.take() else {
            return;
        };
        effects.push(Effect::EndBreak(ended.id));
        let outcome = Self::outcome_of(&ended, how, now.timestamp());
        self.log_ended(&ended, outcome, now, effects);
        for slot in &mut self.slots {
            slot.rest_floor = now.timestamp();
        }
        let mut over = None;
        if let Some(index) = self.slots.iter().position(|slot| slot.id == ended.id) {
            if how == Timing::End && now.timestamp() >= ended.ends {
                self.record_completion(index, now);
            }
            self.run_actions(index, how, effects);
            self.silence_loops(index, effects);
            self.slots[index].next_occurrence();
            over = (how == Timing::End).then_some(index);
        }
        self.count_again(ended.id, now);
        if let Some(index) = over {
            self.restart_below(index, now);
        }
    }

    fn record_completion(&mut self, index: usize, now: &ZonedDateTime) {
        self.slots[index].completions.record(now);
        self.usage_changed = true;
    }

    /// Restarts the countdowns that waited for `ended` to be over.
    fn count_again(&mut self, ended: BreakId, now: &ZonedDateTime) {
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            let ran_out = slot.id == ended && slot.due.is_none_or(|due| due <= now.timestamp());
            if slot.deferred || ran_out {
                self.schedule(index, now);
            }
        }
    }

    fn reconfigure(&mut self, config: Config, now: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let old = std::mem::replace(&mut self.config, config);
        if old.rules != self.config.rules {
            self.forget_scripts();
        }
        let old_slots = std::mem::take(&mut self.slots);
        self.unsaved = true;
        // The counts of a removed break leave the file.
        if old
            .breaks
            .iter()
            .any(|b| self.config.break_by_id(b.id).is_none())
        {
            self.usage_changed = true;
        }
        for index in 0..self.config.breaks.len() {
            let entry = &mut self.config.breaks[index];
            let previous = old_slots
                .iter()
                .zip(&old.breaks)
                .find(|(_, before)| before.id == entry.id);
            if previous.is_some_and(|(_, before)| moved_ahead_again(before, entry, now)) {
                entry.enabled = true;
            }
            let mut slot = previous.map_or_else(
                || Slot::idle(entry.id, now.timestamp()),
                |(slot, _)| slot.clone(),
            );
            if !entry.enabled {
                slot.pause = None;
            }
            let keeps_countdown = previous.is_some_and(|(_, before)| same_timing(before, entry));
            if !keeps_countdown {
                slot.set_due(None, now.timestamp());
                slot.skipped = None;
            }
            self.slots.push(slot);
            if !keeps_countdown
                && self
                    .running
                    .as_ref()
                    .is_none_or(|running| running.id != entry.id)
            {
                // A time being typed may pass through the past, so an edit
                // never switches a break off.
                self.set_next_due(index, now);
            }
        }
        let Some(running) = &self.running else {
            return;
        };
        match self.config.break_by_id(running.id) {
            Some(entry) if entry.enabled => {
                if let Some(view) = self.break_view(now) {
                    effects.push(Effect::UpdateBreak(view));
                }
            }
            _ => self.finish(now, Timing::End, effects),
        }
    }

    /// Sets the next due time counted from `now`, and switches off a one-time
    /// break whose moment has passed. Its pause ends with it.
    fn schedule(&mut self, index: usize, now: &ZonedDateTime) {
        if self.set_next_due(index, now) {
            self.config.breaks[index].enabled = false;
            self.slots[index].pause = None;
            self.unsaved = true;
        }
    }

    /// Returns whether the break is an enabled one-time break whose moment has
    /// passed.
    fn set_next_due(&mut self, index: usize, now: &ZonedDateTime) -> bool {
        let from = match self.slots[index].skipped {
            Some(skipped) if skipped > now.timestamp() => {
                skipped.to_zoned_datetime(now.time_zone().clone())
            }
            _ => now.clone(),
        };
        let entry = &self.config.breaks[index];
        let mut due = None;
        let mut passed = false;
        if entry.enabled {
            due = next_due_within(
                &entry.schedule,
                &entry.active_hours,
                &from,
                &mut self.rng,
                &self.conditions.events,
            );
            passed = due.is_none()
                && matches!(entry.schedule, Schedule::Once { .. })
                && next_due(&entry.schedule, now, &mut self.rng, &[]).is_none();
        }
        self.slots[index].set_due(due, now.timestamp());
        passed
    }

    fn defer(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        slot.due = None;
        slot.postponed = None;
        slot.deferred = true;
    }

    fn slot_index(&self, id: BreakId) -> Option<usize> {
        self.slots.iter().position(|slot| slot.id == id)
    }

    fn running_index(&self) -> Option<usize> {
        let running = self.running.as_ref()?;
        self.slot_index(running.id)
    }

    fn break_view(&self, now: &ZonedDateTime) -> Option<BreakView> {
        let running = self.running.as_ref()?;
        let index = self.running_index()?;
        let (entry, slot) = (&self.config.breaks[index], &self.slots[index]);
        let controls = &entry.controls;
        let unlocks = running
            .started
            .checked_add(Span::from_secs(controls.lock_seconds).duration())
            .unwrap_or(running.started);
        // The screen that stays can be left at once, whatever is still locked.
        let stays_over = self.awaits_end(now.timestamp());
        let lock_remaining = if stays_over {
            Duration::ZERO
        } else {
            until(now.timestamp(), unlocks)
        };
        let locked = !lock_remaining.is_zero();
        let end_early = if entry.stay_until_ended {
            button(true, stays_over || (controls.allow_end_early && !locked))
        } else {
            button(controls.allow_end_early, !locked)
        };
        Some(BreakView {
            id: entry.id,
            name: entry.name.clone(),
            duration: entry.duration,
            remaining: until(now.timestamp(), running.ends),
            appearance: shown_appearance(entry.appearance, running.look.color),
            postpone: button(
                controls.show_postpone && !stays_over,
                !locked && slot.postpones.allows(&controls.postpone_limit, now),
            ),
            skip: button(
                controls.show_skip && !stays_over,
                !locked && slot.skips.allows(&controls.skip_limit, now),
            ),
            end_early,
            lock_remaining,
            counts: entry.show_counts.then(|| Counts {
                postponed: slot.postpones.today(now),
                skipped: slot.skips.today(now),
                completed: slot.completions.today(now),
            }),
            look: running.look.clone(),
        })
    }
}

impl Slot {
    fn idle(id: BreakId, now: Timestamp) -> Self {
        Self {
            id,
            due: None,
            counted_at: now,
            deferred: false,
            held: false,
            asking_since: None,
            resting_on: None,
            postponed: None,
            skipped: None,
            postpones: Usage::default(),
            skips: Usage::default(),
            completions: Usage::default(),
            turns: 0,
            shown: None,
            rest: None,
            stood_in: None,
            rest_floor: now,
            pause: None,
        }
    }

    /// Returns the part of the rest not yet credited and its total, if there
    /// is a rest to credit. A rest by rule counts from now, not from the last
    /// input.
    fn follow_rest(
        &mut self,
        now: Timestamp,
        idle: Duration,
        ruled: bool,
    ) -> Option<(Duration, Duration)> {
        let last_input = now.checked_sub(idle).unwrap_or(now);
        let idle_long = idle >= AWAY_AFTER;
        let mut rest = match self.rest.take() {
            Some(rest) => rest,
            None if idle_long => Rest::starting(last_input.max(self.rest_floor)),
            None if ruled => Rest::starting(now.max(self.rest_floor)),
            None => return None,
        };
        let goes_on = idle_long || ruled;
        let rested = rest.extend_to(if goes_on { now } else { last_input });
        if goes_on {
            self.rest = Some(rest);
        } else {
            // A rest that starts later must not count these seconds again.
            self.rest_floor = self.rest_floor.max(rest.credited_until());
        }
        Some(rested)
    }

    /// When the rest of `length` that ends by `now` began.
    fn rest_since(&self, now: Timestamp, length: Duration) -> Timestamp {
        self.rest
            .map(|rest| rest.since())
            .or_else(|| now.checked_sub(length).ok())
            .unwrap_or(now)
    }

    /// Drops the rest; the next one cannot reach back before `at`.
    fn end_rest(&mut self, at: Timestamp) {
        self.rest = None;
        self.rest_floor = at;
    }

    /// The time it comes due, which a paused break does not.
    fn coming_due(&self) -> Option<Timestamp> {
        self.due.filter(|_| self.pause.is_none())
    }

    /// Whether the time to start has come.
    fn is_due(&self, now: Timestamp) -> bool {
        self.due.is_some_and(|due| due <= now)
    }

    /// A skipped mark of the hour or of an event must not be looked up again.
    fn remember_skipped(&mut self, schedule: &Schedule, mark: Option<Timestamp>) {
        if matches!(
            schedule,
            Schedule::Hourly { .. } | Schedule::Calendar { .. }
        ) {
            self.skipped = mark;
        }
    }

    /// The break was taken or skipped, so its per-break counts start over.
    fn next_occurrence(&mut self) {
        self.postpones.next_occurrence();
        self.skips.next_occurrence();
    }

    fn set_due(&mut self, due: Option<Timestamp>, now: Timestamp) {
        self.due = due;
        self.counted_at = now;
        self.deferred = false;
        self.held = false;
        self.asking_since = None;
        self.postponed = None;
    }

    /// Whether `due` is a length of time left rather than a time of day.
    fn counts_down(&self, schedule: &Schedule) -> bool {
        matches!(self.postponed, Some(Postponed::Length | Postponed::Asked))
            || matches!(schedule, Schedule::Every { .. } | Schedule::Random { .. })
    }

    /// Whether a time of day has to be taken from the schedule again.
    fn looks_up(&self, now: Timestamp) -> bool {
        self.postponed != Some(Postponed::Time) || self.due.is_none_or(|due| due <= now)
    }
}

/// Draws what the break shows this time and moves its turn on.
fn draw_look(entry: &BreakConfig, slot: &mut Slot, rng: &mut Rng) -> Look {
    let (theme, round) = entry.themes.pick(slot.turns, slot.shown.as_ref(), rng);
    slot.turns = slot.turns.wrapping_add(1);
    slot.shown = Some(theme.clone());
    let color = (entry.appearance.background == Background::RandomColor).then(|| random_color(rng));
    Look {
        theme,
        round,
        color,
    }
}

fn random_color(rng: &mut Rng) -> Rgb {
    Rgb::of_hue(u16::try_from(rng.below(360)).unwrap_or(0))
}

/// The appearance to draw: a random background is the color drawn for the
/// break. One chosen while the break is on screen has none drawn yet.
fn shown_appearance(mut appearance: Appearance, drawn: Option<Rgb>) -> Appearance {
    if appearance.background == Background::RandomColor {
        appearance.background = Background::Color {
            color: drawn.unwrap_or(DEFAULT_COLOR),
        };
    }
    appearance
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

/// Whether the user moved a one-time break that was over to a time ahead.
fn moved_ahead_again(before: &BreakConfig, after: &BreakConfig, now: &ZonedDateTime) -> bool {
    let (Schedule::Once { at: old }, Schedule::Once { at: new }) =
        (&before.schedule, &after.schedule)
    else {
        return false;
    };
    let now = now.datetime();
    !before.enabled && !after.enabled && *old <= now && *new > now
}

/// `now` plus half the average time between two of the hourly `minutes`.
fn half_a_gap_after(minutes: &[Minute], now: &ZonedDateTime) -> Option<ZonedDateTime> {
    let marks = u64::try_from(minutes.len()).ok()?;
    let half_gap = Duration::from_secs(3600_u64.checked_div(marks)? / 2);
    now.checked_add(SignedDuration::try_from(half_gap).ok()?)
        .ok()
}

/// Zero when `to` is not ahead of `from`.
/// Until the seconds shown of `left` change. Counting a whole second from a
/// moment between two of them would fall behind and in time skip one.
fn to_next_second(left: Duration) -> Duration {
    match left.subsec_nanos() {
        0 => left.min(COUNTDOWN_STEP),
        nanos => Duration::from_nanos(u64::from(nanos)),
    }
}

fn until(from: Timestamp, to: Timestamp) -> Duration {
    if to > from {
        to.duration_since(from).unsigned_abs()
    } else {
        Duration::ZERO
    }
}
