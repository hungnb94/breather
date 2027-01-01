//! Which rule acts on a break that comes due.

use jiff::{SignedDuration, ZonedDateTime};

use super::{Engine, Postponed};
use crate::config::{BreakConfig, NaturalBreak, RuleOutcome, Schedule, Span};

impl Engine {
    /// What the first rule that covers the break and holds now asks for.
    pub(super) fn rule_outcome(&self, index: usize, now: &ZonedDateTime) -> Option<RuleOutcome> {
        let id = self.slots[index].id;
        self.config
            .rules
            .iter()
            .find(|rule| {
                rule.enabled
                    && rule.breaks.includes(id)
                    && self.conditions.meets(&rule.condition, now.timestamp())
            })
            .map(|rule| rule.outcome)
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
    pub(super) fn skip_by_rule(&mut self, index: usize, now: &ZonedDateTime) {
        let slot = &mut self.slots[index];
        if matches!(self.config.breaks[index].schedule, Schedule::Hourly { .. }) {
            slot.skipped = slot.due;
        }
        slot.next_occurrence();
        self.schedule(index, now);
    }

    pub(super) fn postpone_by_rule(&mut self, index: usize, minutes: u32, now: &ZonedDateTime) {
        let delay: SignedDuration = Span::from_minutes(minutes).duration();
        let slot = &mut self.slots[index];
        slot.set_due(now.timestamp().checked_add(delay).ok(), now.timestamp());
        slot.postponed = Some(Postponed::Time);
    }
}

/// Whether a rest by rule holds the break back. A repeating break follows its
/// natural break choice; one without that choice waits for the rule to end.
fn can_rest(entry: &BreakConfig) -> bool {
    match entry.schedule {
        Schedule::Every { .. } | Schedule::Random { .. } => {
            entry.natural_break != NaturalBreak::Ignore
        }
        // An hourly mark cannot move, so only a reset does anything for it.
        Schedule::Hourly { .. } => {
            matches!(entry.natural_break, NaturalBreak::ResetAfter { .. })
        }
        Schedule::Once { .. } | Schedule::Manual => true,
    }
}
