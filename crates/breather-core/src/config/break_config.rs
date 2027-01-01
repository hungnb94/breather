use std::ops::RangeInclusive;

use jiff::{SignedDuration, civil};
use serde::{Deserialize, Serialize};

use super::{Action, CalendarFilter, ConfigError, Field};
use crate::schedule::ActiveHours;
use crate::theme::ThemeChoice;

const DURATION_SECS: RangeInclusive<u32> = 1..=24 * 3600;
const INTERVAL_SECS: RangeInclusive<u32> = 1..=7 * 24 * 3600;
// A fully transparent overlay would block every click while showing nothing.
const OPACITY_PERCENT: RangeInclusive<u8> = 10..=100;
const MAX_FADE_MS: u32 = 10_000;
pub(super) const DELAY_MINUTES: RangeInclusive<u32> = 1..=24 * 60;
const MAX_LOCK_SECS: u32 = 24 * 3600;
const ASK_SECS: RangeInclusive<u32> = 1..=3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BreakId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Span(u32);

impl Span {
    pub const fn from_secs(secs: u32) -> Self {
        Self(secs)
    }

    pub const fn from_minutes(minutes: u32) -> Self {
        Self(minutes.saturating_mul(60))
    }

    pub const fn as_secs(self) -> u32 {
        self.0
    }

    pub fn duration(self) -> SignedDuration {
        SignedDuration::from_secs(i64::from(self.0))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Minute(u8);

impl Minute {
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for Minute {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if value < 60 {
            Ok(Self(value))
        } else {
            Err(format!("minute {value} is not within 0..=59"))
        }
    }
}

impl From<Minute> for u8 {
    fn from(minute: Minute) -> Self {
        minute.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    BreakStart,
    BreakEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Schedule {
    Every {
        interval: Span,
        from: Anchor,
    },
    Random {
        min: Span,
        max: Span,
        from: Anchor,
    },
    Once {
        at: civil::DateTime,
    },
    Manual,
    Hourly {
        minutes: Vec<Minute>,
    },
    /// When an event that the filter matches starts or ends.
    Calendar {
        filter: CalendarFilter,
        at: EventEdge,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventEdge {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NaturalBreak {
    Ignore,
    Pause,
    CountBack,
    ResetAfter { minutes: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenScope {
    All,
    Active,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// The background of a new break with a color.
pub const DEFAULT_COLOR: Rgb = Rgb {
    red: 30,
    green: 30,
    blue: 46,
};

const RANDOM_BRIGHTEST: u16 = 96;
const RANDOM_DARKEST: u16 = 40;

impl Rgb {
    /// The color of the hue, dark enough for light text whatever the hue.
    pub fn of_hue(degrees: u16) -> Self {
        let degrees = degrees % 360;
        let step = degrees % 60;
        let span = RANDOM_BRIGHTEST - RANDOM_DARKEST;
        let rising = RANDOM_DARKEST + span * step / 60;
        let falling = RANDOM_BRIGHTEST - span * step / 60;
        let (red, green, blue) = match degrees / 60 {
            0 => (RANDOM_BRIGHTEST, rising, RANDOM_DARKEST),
            1 => (falling, RANDOM_BRIGHTEST, RANDOM_DARKEST),
            2 => (RANDOM_DARKEST, RANDOM_BRIGHTEST, rising),
            3 => (RANDOM_DARKEST, falling, RANDOM_BRIGHTEST),
            4 => (rising, RANDOM_DARKEST, RANDOM_BRIGHTEST),
            _ => (RANDOM_BRIGHTEST, RANDOM_DARKEST, falling),
        };
        let channel = |value: u16| u8::try_from(value).unwrap_or(u8::MAX);
        Self {
            red: channel(red),
            green: channel(green),
            blue: channel(blue),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Color {
        color: Rgb,
    },
    Blur,
    /// Another color for each break.
    RandomColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    pub screens: ScreenScope,
    pub background: Background,
    pub opacity: u8,
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub per_break: Option<u32>,
    pub per_hour: Option<u32>,
    pub per_day: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Controls {
    pub show_postpone: bool,
    pub show_skip: bool,
    pub allow_end_early: bool,
    pub postpone_minutes: u32,
    pub postpone_limit: Limit,
    pub skip_limit: Limit,
    pub lock_seconds: u32,
}

// `skip_serializing_if` passes a reference.
fn is_false(value: &bool) -> bool {
    !value
}

/// How a break that has come due starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StartMode {
    #[default]
    Now,
    /// Once the user pauses, or after a minute at the latest.
    WhenIdle,
    /// A small panel asks first; the break starts by itself after `secs`.
    Ask { secs: u32 },
}

impl StartMode {
    fn is_now(&self) -> bool {
        *self == Self::Now
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakConfig {
    pub id: BreakId,
    pub name: String,
    pub enabled: bool,
    pub duration: Span,
    pub schedule: Schedule,
    pub active_hours: ActiveHours,
    pub appearance: Appearance,
    pub controls: Controls,
    pub natural_break: NaturalBreak,
    /// Run in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "StartMode::is_now")]
    pub start: StartMode,
    /// The break screen stays when the time is up, until End Break is
    /// pressed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stay_until_ended: bool,
    /// The break screen says how the break went today.
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_counts: bool,
    /// Passed over when a break above it in the list is due within this many
    /// minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_before_upper: Option<u32>,
    /// Counts again once a break above it has ended.
    #[serde(default, skip_serializing_if = "is_false")]
    pub restart_after_upper: bool,
    #[serde(default, skip_serializing_if = "ThemeChoice::is_default")]
    pub themes: ThemeChoice,
}

impl BreakConfig {
    pub fn normal(id: BreakId) -> Self {
        Self {
            id,
            name: "Normal".to_owned(),
            enabled: true,
            duration: Span::from_minutes(10),
            schedule: Schedule::Every {
                interval: Span::from_minutes(60),
                from: Anchor::BreakEnd,
            },
            active_hours: ActiveHours::default(),
            appearance: Appearance {
                screens: ScreenScope::All,
                background: Background::Color {
                    color: DEFAULT_COLOR,
                },
                opacity: 92,
                fade_in_ms: 1000,
                fade_out_ms: 500,
            },
            controls: Controls {
                show_postpone: true,
                show_skip: true,
                allow_end_early: false,
                postpone_minutes: 5,
                postpone_limit: Limit::default(),
                skip_limit: Limit::default(),
                lock_seconds: 0,
            },
            natural_break: NaturalBreak::ResetAfter { minutes: 10 },
            actions: Vec::new(),
            start: StartMode::Now,
            stay_until_ended: false,
            show_counts: false,
            skip_before_upper: None,
            restart_after_upper: false,
            themes: ThemeChoice::default(),
        }
    }

    pub fn micro(id: BreakId) -> Self {
        let mut micro = Self::normal(id);
        micro.name = "Micro".to_owned();
        micro.duration = Span::from_secs(15);
        micro.schedule = Schedule::Every {
            interval: Span::from_minutes(15),
            from: Anchor::BreakEnd,
        };
        micro.appearance.background = Background::Blur;
        micro.appearance.opacity = 70;
        micro.appearance.fade_in_ms = 500;
        micro.controls.postpone_minutes = 1;
        micro.natural_break = NaturalBreak::ResetAfter { minutes: 1 };
        micro
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let interval_ok = |span: &Span| INTERVAL_SECS.contains(&span.0);
        let schedule_ok = match &self.schedule {
            Schedule::Every { interval, .. } => interval_ok(interval),
            Schedule::Random { min, max, .. } => interval_ok(min) && interval_ok(max) && min <= max,
            Schedule::Hourly { minutes } => !minutes.is_empty(),
            Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. } => true,
        };
        let natural_break_ok = match self.natural_break {
            NaturalBreak::ResetAfter { minutes } => DELAY_MINUTES.contains(&minutes),
            NaturalBreak::Ignore | NaturalBreak::Pause | NaturalBreak::CountBack => true,
        };
        let actions_ok = self.actions.iter().enumerate().all(|(index, action)| {
            let repeated = self.actions[..index]
                .iter()
                .any(|other| other.id == action.id);
            !repeated && action.is_valid()
        });
        let appearance = &self.appearance;
        let checks = [
            (Field::Duration, DURATION_SECS.contains(&self.duration.0)),
            (Field::Schedule, schedule_ok),
            (
                Field::Opacity,
                OPACITY_PERCENT.contains(&appearance.opacity),
            ),
            (
                Field::Fade,
                appearance.fade_in_ms <= MAX_FADE_MS && appearance.fade_out_ms <= MAX_FADE_MS,
            ),
            (
                Field::PostponeMinutes,
                DELAY_MINUTES.contains(&self.controls.postpone_minutes),
            ),
            (
                Field::LockSeconds,
                self.controls.lock_seconds <= MAX_LOCK_SECS,
            ),
            (Field::NaturalBreak, natural_break_ok),
            (Field::Action, actions_ok),
            (
                Field::SkipBeforeUpper,
                self.skip_before_upper
                    .is_none_or(|minutes| DELAY_MINUTES.contains(&minutes)),
            ),
            (
                Field::Start,
                !matches!(self.start, StartMode::Ask { secs } if !ASK_SECS.contains(&secs)),
            ),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some(&(field, _)) => Err(ConfigError::OutOfRange { id: self.id, field }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hue_gives_a_dark_color_and_hues_differ() {
        for hue in 0..360 {
            let color = Rgb::of_hue(hue);
            let luma = 213 * u32::from(color.red)
                + 715 * u32::from(color.green)
                + 72 * u32::from(color.blue);
            assert!(luma < 100_000, "{hue}: {color:?}");
        }
        assert_ne!(Rgb::of_hue(0), Rgb::of_hue(120));
        assert_eq!(Rgb::of_hue(360), Rgb::of_hue(0));
    }
}
