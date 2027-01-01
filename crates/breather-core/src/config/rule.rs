//! Rules that skip, put off or rest a break while a condition holds.

use serde::{Deserialize, Serialize};

use super::break_config::DELAY_MINUTES;
use super::{BreakId, Config};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RuleId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: RuleId,
    pub enabled: bool,
    pub condition: Condition,
    pub outcome: RuleOutcome,
    pub breaks: AppliesTo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    AppInFront {
        app: AppRef,
    },
    AppRunning {
        app: AppRef,
    },
    FullScreen,
    ScreenSaver,
    /// Holds while a Focus that has the filter of Breather is on.
    Focus,
    CalendarEvent {
        filter: CalendarFilter,
    },
    /// Holds when the script exits with 0.
    Script {
        path: String,
    },
}

/// What happens to a break that comes due while the condition holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleOutcome {
    Skip,
    Postpone {
        minutes: u32,
    },
    /// The time counts as a rest, as the break's natural break choice says.
    Rest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppliesTo {
    All,
    /// An empty list means no break, not every break.
    Only {
        breaks: Vec<BreakId>,
    },
}

/// An app with an empty bundle id is not chosen yet and matches nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRef {
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarFilter {
    /// Identifiers of calendars; empty means every calendar.
    pub calendars: Vec<String>,
    /// Comma separated; empty means every event.
    pub keywords: String,
}

impl AppRef {
    pub(crate) fn is_chosen(&self) -> bool {
        !self.bundle_id.is_empty()
    }
}

impl AppliesTo {
    pub fn includes(&self, id: BreakId) -> bool {
        match self {
            Self::All => true,
            Self::Only { breaks } => breaks.contains(&id),
        }
    }
}

impl Rule {
    pub(super) fn is_valid(&self) -> bool {
        match self.outcome {
            RuleOutcome::Postpone { minutes } => DELAY_MINUTES.contains(&minutes),
            RuleOutcome::Skip | RuleOutcome::Rest => true,
        }
    }
}

impl Config {
    /// Appends a rule that skips every break and returns its id.
    pub fn add_rule(&mut self, condition: Condition) -> RuleId {
        let highest = self.rules.iter().map(|rule| rule.id.0).max();
        let id = RuleId(highest.map_or(1, |id| id.saturating_add(1)));
        self.rules.push(Rule {
            id,
            enabled: true,
            condition,
            outcome: RuleOutcome::Skip,
            breaks: AppliesTo::All,
        });
        id
    }

    pub fn remove_rule(&mut self, id: RuleId) {
        self.rules.retain(|rule| rule.id != id);
    }

    /// Moves a rule so that it ends up at `index`, clamped to the last
    /// position. The upper rule wins.
    pub fn move_rule(&mut self, id: RuleId, index: usize) {
        let Some(from) = self.rules.iter().position(|rule| rule.id == id) else {
            return;
        };
        let moved = self.rules.remove(from);
        self.rules.insert(index.min(self.rules.len()), moved);
    }

    pub fn rule_by_id(&self, id: RuleId) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    pub fn rule_mut(&mut self, id: RuleId) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|rule| rule.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigError;

    fn ids(config: &Config) -> Vec<u64> {
        config.rules.iter().map(|rule| rule.id.0).collect()
    }

    fn only(breaks: &[u64]) -> AppliesTo {
        AppliesTo::Only {
            breaks: breaks.iter().copied().map(BreakId).collect(),
        }
    }

    #[test]
    fn rules_are_added_moved_and_removed() {
        let mut config = Config::default();
        let first = config.add_rule(Condition::FullScreen);
        let second = config.add_rule(Condition::ScreenSaver);

        config.move_rule(second, 0);
        assert_eq!(ids(&config), [2, 1]);
        config.move_rule(second, 9);
        assert_eq!(ids(&config), [1, 2]);
        config.remove_rule(first);
        assert_eq!(ids(&config), [2]);
        assert_eq!(config.add_rule(Condition::FullScreen), RuleId(3));
        assert!(config.rule_mut(first).is_none());
        assert_eq!(config.rule_by_id(second).map(|rule| rule.id), Some(second));
        assert_eq!(config.rule_by_id(first), None);
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn a_removed_break_leaves_the_rules_and_a_copy_joins_them() {
        let mut config = Config::default();
        let id = config.add_rule(Condition::FullScreen);
        config.rule_mut(id).unwrap().breaks = only(&[1]);

        let copy = config.duplicate_break(BreakId(1), "copy").unwrap();
        assert_eq!(config.rules[0].breaks, only(&[1, copy.0]));

        config.remove_break(BreakId(1));
        config.remove_break(copy);
        assert_eq!(config.rules[0].breaks, only(&[]));
        assert!(!config.rules[0].breaks.includes(BreakId(2)));
    }

    #[test]
    fn a_postponement_out_of_range_and_a_repeated_id_are_rejected() {
        let mut config = Config::default();
        let id = config.add_rule(Condition::FullScreen);
        config.rule_mut(id).unwrap().outcome = RuleOutcome::Postpone { minutes: 0 };
        assert_eq!(config.validate(), Err(ConfigError::RuleOutOfRange(id)));

        config.rule_mut(id).unwrap().outcome = RuleOutcome::Postpone { minutes: 1440 };
        assert_eq!(config.validate(), Ok(()));

        config.rules.push(config.rules[0].clone());
        assert_eq!(config.validate(), Err(ConfigError::DuplicateRuleId(id)));
    }

    #[test]
    fn a_rule_not_filled_in_yet_can_be_saved() {
        let mut config = Config::default();
        config.add_rule(Condition::AppInFront {
            app: AppRef::default(),
        });
        config.add_rule(Condition::Script {
            path: String::new(),
        });

        assert_eq!(config.validate(), Ok(()));
    }
}
