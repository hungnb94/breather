mod action;
mod background;
mod break_config;
mod break_list;
mod hotkey;
mod options;
mod rule;
mod setup;

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::i18n::Language;

pub use action::{Action, ActionId, ActionKind, SoundSource, Timing};
pub use background::{
    Background, DEFAULT_COLOR, GradientPreset, PRESET_COLORS, Rgb, dimmed, luminance,
};
pub use break_config::{
    Anchor, Appearance, BreakConfig, BreakId, Controls, EventEdge, Limit, Minute, NaturalBreak,
    Schedule, ScreenScope, Span, StartMode,
};
pub use hotkey::{Hotkey, HotkeyAction, Hotkeys, Modifiers};
pub use options::{BreakOption, Level, Tab};
pub use rule::{AppRef, AppliesTo, CalendarFilter, Condition, Rule, RuleId, RuleOutcome};
pub use setup::Samples;

pub const CONFIG_VERSION: u32 = 6;

/// The ids of the two breaks of a first run.
const NORMAL: BreakId = BreakId(1);
const MICRO: BreakId = BreakId(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    pub breaks: Vec<BreakConfig>,
    pub general: General,
    /// The upper rule wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// A shortcut made for a removed break must not reach a newer one, so no
    /// id up to this one is given out again. Zero in a file that never said.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub highest_id: u64,
    /// The assistant of the first run was not shown yet, as a shortcut may
    /// have started the app, which must not open a window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup_pending: bool,
}

fn is_zero(id: &u64) -> bool {
    *id == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct General {
    pub launch_at_login: bool,
    pub hide_dock_icon: bool,
    /// `None` follows the system language.
    pub language: Option<Language>,
    #[serde(default, skip_serializing_if = "Hotkeys::is_empty")]
    pub hotkeys: Hotkeys,
    #[serde(default, skip_serializing_if = "ActivityOptions::is_default")]
    pub activity: ActivityOptions,
    #[serde(default, skip_serializing_if = "MenuBarOptions::is_default")]
    pub menu_bar: MenuBarOptions,
    #[serde(default, skip_serializing_if = "SettingsMode::is_simple")]
    pub settings_mode: SettingsMode,
}

/// How much of the options Settings shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsMode {
    #[default]
    Simple,
    Expert,
}

impl SettingsMode {
    // `skip_serializing_if` passes a reference.
    fn is_simple(&self) -> bool {
        *self == Self::Simple
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuBarOptions {
    pub shown: bool,
    /// Drawn all the same while there is no text, so that the item does not
    /// vanish from the menu bar.
    pub icon: bool,
    pub value: MenuBarValue,
    /// Leaves breaks under a minute out of the value.
    pub long_breaks_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuBarValue {
    Nothing,
    Time,
    NameAndTime,
}

impl MenuBarOptions {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for MenuBarOptions {
    fn default() -> Self {
        Self {
            shown: true,
            icon: true,
            value: MenuBarValue::Time,
            long_breaks_only: false,
        }
    }
}

/// What is written down about the use of the Mac, on this Mac only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityOptions {
    /// Whether breaks are logged.
    pub log: bool,
    /// Whether the time in each app is counted.
    pub apps: bool,
}

impl ActivityOptions {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for ActivityOptions {
    fn default() -> Self {
        Self {
            log: true,
            apps: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Duration,
    Schedule,
    Opacity,
    Fade,
    PostponeMinutes,
    LockSeconds,
    NaturalBreak,
    Action,
    Start,
    SkipBeforeUpper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    DuplicateId(BreakId),
    OutOfRange { id: BreakId, field: Field },
    DuplicateRuleId(RuleId),
    RuleOutOfRange(RuleId),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "two breaks share the id {}", id.0),
            Self::OutOfRange { id, field } => {
                write!(f, "break {}: {field:?} is out of range", id.0)
            }
            Self::DuplicateRuleId(id) => write!(f, "two rules share the id {}", id.0),
            Self::RuleOutOfRange(id) => write!(f, "rule {} is out of range", id.0),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Default for General {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            hide_dock_icon: true,
            language: None,
            hotkeys: Hotkeys::default(),
            activity: ActivityOptions::default(),
            menu_bar: MenuBarOptions::default(),
            settings_mode: SettingsMode::default(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            breaks: vec![BreakConfig::normal(NORMAL), BreakConfig::micro(MICRO)],
            general: General::default(),
            rules: Vec::new(),
            highest_id: 0,
            setup_pending: false,
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), ConfigError> {
        for (index, entry) in self.breaks.iter().enumerate() {
            if repeats_an_id(&self.breaks, index, |b| b.id) {
                return Err(ConfigError::DuplicateId(entry.id));
            }
            entry.validate()?;
        }
        for (index, rule) in self.rules.iter().enumerate() {
            if repeats_an_id(&self.rules, index, |r| r.id) {
                return Err(ConfigError::DuplicateRuleId(rule.id));
            }
            if !rule.is_valid() {
                return Err(ConfigError::RuleOutOfRange(rule.id));
            }
        }
        Ok(())
    }
}

/// Whether the item at `index` has the id of one above it.
fn repeats_an_id<T, Id: PartialEq>(items: &[T], index: usize, id: impl Fn(&T) -> Id) -> bool {
    let wanted = id(&items[index]);
    items[..index].iter().any(|other| id(other) == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_has_normal_and_micro_breaks_enabled() {
        let config = Config::default();
        let summary: Vec<_> = config
            .breaks
            .iter()
            .map(|b| (b.name.as_str(), b.enabled, b.duration, b.schedule.clone()))
            .collect();
        let every = |minutes| Schedule::Every {
            interval: Span::from_minutes(minutes),
            from: Anchor::BreakEnd,
        };

        assert_eq!(
            summary,
            [
                ("Normal", true, Span::from_minutes(10), every(60)),
                ("Micro", true, Span::from_secs(15), every(15)),
            ]
        );
        assert_eq!(config.validate(), Ok(()));
        assert!(config.general.hide_dock_icon);
    }

    fn rejected_field(change: impl FnOnce(&mut BreakConfig)) -> Option<Field> {
        let mut config = Config::default();
        change(&mut config.breaks[0]);
        match config.validate() {
            Err(ConfigError::OutOfRange { field, .. }) => Some(field),
            _ => None,
        }
    }

    #[test]
    fn values_outside_their_range_are_rejected() {
        let every = |secs| Schedule::Every {
            interval: Span::from_secs(secs),
            from: Anchor::BreakStart,
        };

        assert_eq!(
            rejected_field(|b| b.duration = Span::from_secs(0)),
            Some(Field::Duration)
        );
        assert_eq!(
            rejected_field(|b| b.schedule = every(0)),
            Some(Field::Schedule)
        );
        assert_eq!(rejected_field(|b| b.schedule = every(1)), None);
        assert_eq!(
            rejected_field(|b| {
                b.schedule = Schedule::Random {
                    min: Span::from_minutes(2),
                    max: Span::from_minutes(1),
                    from: Anchor::BreakEnd,
                }
            }),
            Some(Field::Schedule)
        );
        assert_eq!(
            rejected_field(|b| b.schedule = Schedule::Hourly { minutes: vec![] }),
            Some(Field::Schedule)
        );
        assert_eq!(
            rejected_field(|b| b.appearance.opacity = 9),
            Some(Field::Opacity)
        );
        assert_eq!(
            rejected_field(|b| b.appearance.fade_in_ms = 10_001),
            Some(Field::Fade)
        );
        assert_eq!(
            rejected_field(|b| b.controls.postpone_minutes = 0),
            Some(Field::PostponeMinutes)
        );
        assert_eq!(
            rejected_field(|b| b.controls.lock_seconds = 86_401),
            Some(Field::LockSeconds)
        );
        assert_eq!(
            rejected_field(|b| b.start = StartMode::Ask { secs: 0 }),
            Some(Field::Start)
        );
        assert_eq!(
            rejected_field(|b| b.skip_before_upper = Some(0)),
            Some(Field::SkipBeforeUpper)
        );
        assert_eq!(
            rejected_field(|b| b.natural_break = NaturalBreak::ResetAfter { minutes: 0 }),
            Some(Field::NaturalBreak)
        );
    }

    #[test]
    fn duplicate_ids_are_rejected_and_an_empty_list_is_valid() {
        let mut config = Config::default();
        config.breaks[1].id = config.breaks[0].id;
        assert_eq!(config.validate(), Err(ConfigError::DuplicateId(BreakId(1))));

        config.breaks.clear();
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn a_minute_past_59_is_rejected() {
        assert!(Minute::try_from(59).is_ok());
        assert!(Minute::try_from(60).is_err());
    }
}
