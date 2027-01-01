//! Which rule acts on a break that comes due, and what its scripts said.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::{Effect, Engine, Postponed, Slot, until};
use crate::config::{
    BreakConfig, Condition, NaturalBreak, Rule, RuleId, RuleOutcome, Schedule, Span,
};

/// How long a rule's script may take; one that has not answered by then does
/// not match.
pub const SCRIPT_LIMIT: Duration = Duration::from_secs(5);
/// An answer that still matters is asked for again after this long.
const SCRIPT_ASK_AGAIN: Duration = Duration::from_secs(60);

/// What is known about the script of one rule.
#[derive(Debug, Clone, Copy)]
pub(super) struct Check {
    rule: RuleId,
    /// The last answer; `None` before the first one.
    answer: Option<bool>,
    /// The number of the run whose answer is awaited.
    pending: Option<u64>,
    asked: Timestamp,
}

impl Check {
    fn deadline(&self) -> Timestamp {
        after(self.asked, SCRIPT_LIMIT)
    }

    pub(super) fn shift(&mut self, by: SignedDuration) {
        self.asked = self.asked.checked_add(by).unwrap_or(self.asked);
    }
}

impl Engine {
    fn covering(&self, index: usize) -> impl Iterator<Item = &Rule> {
        let id = self.slots[index].id;
        let rules = self.config.rules.iter();
        rules.filter(move |rule| rule.enabled && rule.breaks.includes(id))
    }

    fn holds(&self, rule: &Rule, now: &ZonedDateTime) -> bool {
        match rule.condition {
            Condition::Script { .. } => self.answer(rule.id) == Some(true),
            _ => self.conditions.meets(&rule.condition, now.timestamp()),
        }
    }

    fn answer(&self, rule: RuleId) -> Option<bool> {
        self.checks.iter().find(|check| check.rule == rule)?.answer
    }

    /// The first rule that covers the break and holds now, as far as is known.
    pub(super) fn matching_rule(&self, index: usize, now: &ZonedDateTime) -> Option<&Rule> {
        self.covering(index).find(|rule| self.holds(rule, now))
    }

    /// The script rules that have a say about the break: those above the first
    /// rule known to hold, and that rule itself.
    fn consulted_scripts(&self, index: usize, now: &ZonedDateTime) -> impl Iterator<Item = &Rule> {
        let mut decided = false;
        self.covering(index)
            .take_while(move |rule| !std::mem::replace(&mut decided, self.holds(rule, now)))
            .filter(
                |rule| matches!(&rule.condition, Condition::Script { path } if !path.is_empty()),
            )
    }

    /// Whether a script the break goes by has been asked and has not answered
    /// yet. An answer being renewed does not count.
    pub(super) fn awaits_script(&self, index: usize, now: &ZonedDateTime) -> bool {
        self.consulted_scripts(index, now).any(|rule| {
            let unanswered = |check: &Check| check.rule == rule.id && check.answer.is_none();
            self.checks.iter().any(unanswered)
        })
    }

    /// Asks every script the break still needs an answer from, all at once so
    /// that none adds to the wait. Returns whether the break has to wait.
    pub(super) fn ask_scripts(
        &mut self,
        index: usize,
        now: &ZonedDateTime,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let unanswered: Vec<RuleId> = self
            .consulted_scripts(index, now)
            .map(|rule| rule.id)
            .filter(|&rule| self.answer(rule).is_none())
            .collect();
        if unanswered.is_empty() {
            return false;
        }
        let since = self.wait_for_scripts(index, now.timestamp());
        for rule in unanswered {
            match self.checks.iter_mut().find(|check| check.rule == rule) {
                // A run shared with another break keeps the earlier deadline.
                Some(check) => check.asked = check.asked.min(since),
                None => self.ask(rule, since, effects),
            }
        }
        true
    }

    /// The start of the break's wait for scripts, from which all of them have
    /// `SCRIPT_LIMIT`. A wait that ran out while a rule held the break is
    /// followed by a new one.
    fn wait_for_scripts(&mut self, index: usize, now: Timestamp) -> Timestamp {
        let slot = &mut self.slots[index];
        let current = slot
            .asking_since
            .filter(|&since| now < after(since, SCRIPT_LIMIT));
        let since = current.unwrap_or(now);
        slot.asking_since = Some(since);
        since
    }

    fn ask(&mut self, rule: RuleId, now: Timestamp, effects: &mut Vec<Effect>) {
        let found = self.config.rules.iter().find(|entry| entry.id == rule);
        let Some(Condition::Script { path }) = found.map(|entry| &entry.condition) else {
            return;
        };
        self.runs += 1;
        let check = self.runs;
        effects.push(Effect::CheckScript {
            rule,
            check,
            path: path.clone(),
        });
        match self.checks.iter_mut().find(|known| known.rule == rule) {
            Some(known) => {
                known.pending = Some(check);
                known.asked = now;
            }
            None => self.checks.push(Check {
                rule,
                answer: None,
                pending: Some(check),
                asked: now,
            }),
        }
    }

    /// Takes the answer of the run that is awaited; any other one is too late.
    pub(super) fn script_answered(
        &mut self,
        rule: RuleId,
        run: u64,
        matched: bool,
        now: Timestamp,
    ) {
        let awaited = |known: &&mut Check| known.rule == rule && known.pending == Some(run);
        if let Some(known) = self.checks.iter_mut().find(awaited) {
            known.answer = Some(matched && now < known.deadline());
            known.pending = None;
        }
    }

    pub(super) fn give_up_on_late_scripts(&mut self, now: Timestamp) {
        for check in &mut self.checks {
            if check.pending.is_some() && now >= check.deadline() {
                check.pending = None;
                check.answer = Some(false);
            }
        }
    }

    /// When the first awaited script runs out of time.
    pub(super) fn script_deadline(&self) -> Option<Timestamp> {
        let pending = self.checks.iter().filter(|check| check.pending.is_some());
        pending.map(Check::deadline).min()
    }

    /// Nothing is asked while the user is away or the breaks are paused, and
    /// what was said before says nothing about the time after.
    pub(super) fn forget_scripts(&mut self) {
        self.checks.clear();
        for slot in &mut self.slots {
            slot.resting_on = None;
            slot.asking_since = None;
        }
    }

    /// Keeps the answers that a held or resting break still needs, and asks
    /// for the old ones among them again. Those in `kept` are not asked anew.
    pub(super) fn settle_scripts(
        &mut self,
        wanted: &[RuleId],
        kept: &[RuleId],
        now: Timestamp,
        effects: &mut Vec<Effect>,
    ) {
        let checks = &self.checks;
        for slot in &mut self.slots {
            slot.resting_on = slot.resting_on.filter(|&rule| {
                checks
                    .iter()
                    .any(|check| check.rule == rule && check.answer == Some(true))
            });
        }
        let slots = &self.slots;
        self.checks.retain(|check| {
            let resting = |slot: &Slot| slot.resting_on == Some(check.rule);
            let needed = wanted.contains(&check.rule) || kept.contains(&check.rule);
            needed || slots.iter().any(resting)
        });
        let old: Vec<RuleId> = self
            .checks
            .iter()
            .filter(|check| check.pending.is_none() && until(check.asked, now) >= SCRIPT_ASK_AGAIN)
            .filter(|check| wanted.contains(&check.rule) || !kept.contains(&check.rule))
            .map(|check| check.rule)
            .collect();
        for rule in old {
            self.ask(rule, now, effects);
        }
    }

    /// Keeps a due break off screen for now and notes the scripts it waits on.
    pub(super) fn hold(&mut self, index: usize, now: &ZonedDateTime, wanted: &mut Vec<RuleId>) {
        wanted.extend(self.consulted_scripts(index, now).map(|rule| rule.id));
        self.slots[index].held = true;
    }

    /// Like `hold`, for a break that waits to start: it goes by what its
    /// scripts said when it came due.
    pub(super) fn hold_waiting(
        &mut self,
        index: usize,
        now: &ZonedDateTime,
        kept: &mut Vec<RuleId>,
    ) {
        self.hold(index, now, kept);
    }

    /// A rest that a script started goes on until the script says otherwise,
    /// also once the break is no longer due.
    pub(super) fn remember_resting_script(&mut self, index: usize, now: &ZonedDateTime) {
        let script = self
            .matching_rule(index, now)
            .filter(|rule| matches!(rule.condition, Condition::Script { .. }))
            .map(|rule| rule.id);
        self.slots[index].resting_on = script;
    }

    /// What the first rule that covers the break and holds now asks for.
    pub(super) fn rule_outcome(&self, index: usize, now: &ZonedDateTime) -> Option<RuleOutcome> {
        self.matching_rule(index, now).map(|rule| rule.outcome)
    }

    /// Whether a rule makes the break rest now.
    pub(super) fn rests_by_rule(&self, index: usize, now: &ZonedDateTime) -> bool {
        self.rule_outcome(index, now) == Some(RuleOutcome::Rest)
            && can_rest(&self.config.breaks[index])
    }

    /// Whether a rule will keep the break off screen, so that it is not
    /// announced.
    pub(super) fn ruled_out(&self, index: usize, now: &ZonedDateTime) -> bool {
        match self.rule_outcome(index, now) {
            Some(RuleOutcome::Skip | RuleOutcome::Postpone { .. }) => true,
            Some(RuleOutcome::Rest) => can_rest(&self.config.breaks[index]),
            None => false,
        }
    }

    /// The break counts as over, but not as a skip of the user's: no limit is
    /// used and no action runs.
    pub(super) fn pass_over(&mut self, index: usize, now: &ZonedDateTime) {
        let slot = &mut self.slots[index];
        slot.remember_skipped(&self.config.breaks[index].schedule, slot.due);
        slot.next_occurrence();
        self.schedule(index, now);
    }

    pub(super) fn postpone_by_rule(&mut self, index: usize, minutes: u32, now: &ZonedDateTime) {
        let delay = Span::from_minutes(minutes).duration();
        let slot = &mut self.slots[index];
        slot.set_due(now.timestamp().checked_add(delay).ok(), now.timestamp());
        slot.postponed = Some(Postponed::Time);
    }
}

pub(super) fn after(at: Timestamp, length: Duration) -> Timestamp {
    at.checked_add(length).unwrap_or(at)
}

/// Whether a rest by rule holds the break back. A repeating break follows its
/// natural break choice; one without that choice waits for the rule to end.
pub(super) fn can_rest(entry: &BreakConfig) -> bool {
    match entry.schedule {
        Schedule::Every { .. } | Schedule::Random { .. } => {
            entry.natural_break != NaturalBreak::Ignore
        }
        // An hourly mark cannot move, so only a reset does anything for it.
        Schedule::Hourly { .. } => {
            matches!(entry.natural_break, NaturalBreak::ResetAfter { .. })
        }
        Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. } => true,
    }
}
