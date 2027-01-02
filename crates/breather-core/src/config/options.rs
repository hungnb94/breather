//! The options of a break: where Settings shows each one, and which of those
//! that Simple hides were changed.

use super::{Anchor, Appearance, BreakConfig, BreakId, Config, Controls, Schedule};

/// A tab of the page of a break in Expert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Schedule,
    Look,
    Controls,
    Actions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Shown in Simple as well as in Expert.
    Basic,
    Common,
    /// Under "Advanced" in Expert.
    Advanced,
}

/// An option of a break. Its name and whether it is on are above the tabs and
/// are not among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakOption {
    Duration,
    Repeats,
    ActiveHours,
    StartMode,
    NaturalBreak,
    CountFrom,
    SkipBeforeUpper,
    RestartAfterUpper,
    Background,
    Themes,
    Cover,
    Opacity,
    FadeIn,
    FadeOut,
    ShowPostpone,
    ShowSkip,
    AllowEndEarly,
    PostponeMinutes,
    StayUntilEnded,
    ShowCounts,
    LockSeconds,
    PostponeLimit,
    SkipLimit,
    Actions,
}

impl BreakOption {
    pub fn tab(self) -> Tab {
        match self {
            Self::Duration
            | Self::Repeats
            | Self::ActiveHours
            | Self::StartMode
            | Self::NaturalBreak
            | Self::CountFrom
            | Self::SkipBeforeUpper
            | Self::RestartAfterUpper => Tab::Schedule,
            Self::Background
            | Self::Themes
            | Self::Cover
            | Self::Opacity
            | Self::FadeIn
            | Self::FadeOut => Tab::Look,
            Self::ShowPostpone
            | Self::ShowSkip
            | Self::AllowEndEarly
            | Self::PostponeMinutes
            | Self::StayUntilEnded
            | Self::ShowCounts
            | Self::LockSeconds
            | Self::PostponeLimit
            | Self::SkipLimit => Tab::Controls,
            Self::Actions => Tab::Actions,
        }
    }

    pub fn level(self) -> Level {
        match self {
            Self::Duration
            | Self::Repeats
            | Self::ActiveHours
            | Self::Background
            | Self::Themes
            | Self::ShowPostpone
            | Self::ShowSkip => Level::Basic,
            Self::StartMode
            | Self::NaturalBreak
            | Self::Cover
            | Self::AllowEndEarly
            | Self::PostponeMinutes
            | Self::StayUntilEnded
            | Self::ShowCounts
            | Self::Actions => Level::Common,
            Self::CountFrom
            | Self::SkipBeforeUpper
            | Self::RestartAfterUpper
            | Self::Opacity
            | Self::FadeIn
            | Self::FadeOut
            | Self::LockSeconds
            | Self::PostponeLimit
            | Self::SkipLimit => Level::Advanced,
        }
    }

    /// Whether Expert shows the option for the break `id`, which depends on its
    /// schedule and its place in the list.
    pub fn is_offered(self, config: &Config, id: BreakId) -> bool {
        let Some(entry) = config.break_by_id(id) else {
            return false;
        };
        let counts_down = anchor_of(&entry.schedule).is_some();
        let has_upper = config.breaks.first().is_some_and(|first| first.id != id);
        match self {
            Self::NaturalBreak => counts_down || matches!(entry.schedule, Schedule::Hourly { .. }),
            Self::CountFrom => counts_down,
            Self::SkipBeforeUpper => has_upper,
            Self::RestartAfterUpper => has_upper && counts_down,
            _ => true,
        }
    }
}

/// `None` for a schedule that does not count down from a break.
fn anchor_of(schedule: &Schedule) -> Option<Anchor> {
    match schedule {
        Schedule::Every { from, .. } | Schedule::Random { from, .. } => Some(*from),
        Schedule::Once { .. }
        | Schedule::Manual
        | Schedule::Hourly { .. }
        | Schedule::Calendar { .. } => None,
    }
}

/// The options hidden by Simple whose value neither of the breaks of a first
/// run has.
fn changed_hidden_options(entry: &BreakConfig) -> Vec<BreakOption> {
    // Every field is named, so that a new one cannot be left out.
    let BreakConfig {
        id,
        name: _,
        enabled: _,
        duration: _,
        schedule,
        active_hours: _,
        appearance,
        controls,
        natural_break,
        actions,
        start,
        stay_until_ended,
        show_counts,
        skip_before_upper,
        restart_after_upper,
        themes: _,
    } = entry;
    let Appearance {
        screens,
        background: _,
        opacity,
        fade_in_ms,
        fade_out_ms,
    } = *appearance;
    let Controls {
        show_postpone: _,
        show_skip: _,
        allow_end_early,
        postpone_minutes,
        postpone_limit,
        skip_limit,
        lock_seconds,
    } = *controls;

    let samples = [BreakConfig::normal(*id), BreakConfig::micro(*id)];
    let mut changed = Vec::new();
    let mut check = |option, is_sample_value: &dyn Fn(&BreakConfig) -> bool| {
        if !samples.iter().any(is_sample_value) {
            changed.push(option);
        }
    };
    check(BreakOption::StartMode, &|s| s.start == *start);
    check(BreakOption::NaturalBreak, &|s| {
        s.natural_break == *natural_break
    });
    check(BreakOption::CountFrom, &|s| {
        anchor_of(schedule).is_none_or(|from| anchor_of(&s.schedule) == Some(from))
    });
    check(BreakOption::SkipBeforeUpper, &|s| {
        s.skip_before_upper == *skip_before_upper
    });
    check(BreakOption::RestartAfterUpper, &|s| {
        s.restart_after_upper == *restart_after_upper
    });
    check(BreakOption::Cover, &|s| s.appearance.screens == screens);
    check(BreakOption::Opacity, &|s| s.appearance.opacity == opacity);
    check(BreakOption::FadeIn, &|s| {
        s.appearance.fade_in_ms == fade_in_ms
    });
    check(BreakOption::FadeOut, &|s| {
        s.appearance.fade_out_ms == fade_out_ms
    });
    check(BreakOption::AllowEndEarly, &|s| {
        s.controls.allow_end_early == allow_end_early
    });
    check(BreakOption::PostponeMinutes, &|s| {
        s.controls.postpone_minutes == postpone_minutes
    });
    check(BreakOption::StayUntilEnded, &|s| {
        s.stay_until_ended == *stay_until_ended
    });
    check(BreakOption::ShowCounts, &|s| s.show_counts == *show_counts);
    check(BreakOption::LockSeconds, &|s| {
        s.controls.lock_seconds == lock_seconds
    });
    check(BreakOption::PostponeLimit, &|s| {
        s.controls.postpone_limit == postpone_limit
    });
    check(BreakOption::SkipLimit, &|s| {
        s.controls.skip_limit == skip_limit
    });
    check(BreakOption::Actions, &|s| s.actions == *actions);
    changed
}

impl Config {
    /// How many options that Expert shows for the break `id` and Simple hides
    /// were changed.
    pub fn hidden_changes(&self, id: BreakId) -> usize {
        self.break_by_id(id).map_or(0, |entry| {
            changed_hidden_options(entry)
                .into_iter()
                .filter(|option| option.is_offered(self, id))
                .count()
        })
    }

    /// Whether Simple would hide something that was changed.
    pub fn has_hidden_changes(&self) -> bool {
        self.general.menu_bar.long_breaks_only
            || self
                .breaks
                .iter()
                .any(|entry| self.hidden_changes(entry.id) > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Background, Limit, NaturalBreak, ScreenScope, Span, StartMode};

    const NORMAL: BreakId = BreakId(1);
    const MICRO: BreakId = BreakId(2);

    fn changed(id: BreakId, change: impl FnOnce(&mut BreakConfig)) -> usize {
        let mut config = Config::default();
        change(config.break_mut(id).unwrap());
        config.hidden_changes(id)
    }

    #[test]
    fn a_first_run_has_nothing_hidden_changed() {
        let config = Config::default();

        assert_eq!(config.hidden_changes(NORMAL), 0);
        assert_eq!(config.hidden_changes(MICRO), 0);
        assert!(!config.has_hidden_changes());
    }

    #[test]
    fn a_value_of_either_sample_is_unchanged() {
        assert_eq!(changed(NORMAL, |b| b.appearance.opacity = 70), 0);
        assert_eq!(changed(MICRO, |b| b.controls.postpone_minutes = 5), 0);
        assert_eq!(changed(NORMAL, |b| b.appearance.opacity = 80), 1);
    }

    #[test]
    fn options_that_simple_shows_are_not_counted() {
        let count = changed(NORMAL, |b| {
            b.duration = Span::from_secs(1);
            b.appearance.background = Background::RandomColor;
            b.controls.show_skip = false;
            b.controls.show_postpone = false;
        });

        assert_eq!(count, 0);
    }

    #[test]
    fn each_hidden_option_is_counted() {
        let count = changed(MICRO, |b| {
            b.start = StartMode::WhenIdle;
            b.natural_break = NaturalBreak::Pause;
            b.schedule = Schedule::Every {
                interval: Span::from_minutes(15),
                from: Anchor::BreakStart,
            };
            b.skip_before_upper = Some(3);
            b.restart_after_upper = true;
            b.appearance.screens = ScreenScope::Active;
            b.appearance.opacity = 50;
            b.appearance.fade_in_ms = 1;
            b.appearance.fade_out_ms = 1;
            b.controls.allow_end_early = true;
            b.controls.postpone_minutes = 3;
            b.controls.lock_seconds = 1;
            b.controls.postpone_limit.per_day = Some(1);
            b.controls.skip_limit = Limit {
                per_hour: Some(1),
                ..Limit::default()
            };
            b.stay_until_ended = true;
            b.show_counts = true;
        });

        assert_eq!(count, 16);
    }

    #[test]
    fn an_option_that_expert_does_not_show_is_not_counted() {
        let manual = |b: &mut BreakConfig| {
            b.schedule = Schedule::Manual;
            b.natural_break = NaturalBreak::Pause;
            b.restart_after_upper = true;
        };
        let upper = |b: &mut BreakConfig| {
            b.skip_before_upper = Some(3);
            b.restart_after_upper = true;
        };

        assert_eq!(changed(MICRO, manual), 0);
        assert_eq!(changed(NORMAL, upper), 0);
        assert_eq!(changed(MICRO, upper), 2);
    }

    #[test]
    fn long_breaks_only_is_a_hidden_change_of_the_app() {
        let mut config = Config::default();
        config.general.menu_bar.long_breaks_only = true;

        assert!(config.has_hidden_changes());
    }

    #[test]
    fn a_hidden_change_of_any_break_is_one_of_the_app() {
        let mut config = Config::default();
        config.breaks[1].show_counts = true;

        assert!(config.has_hidden_changes());
    }

    #[test]
    fn simple_shows_only_schedule_look_and_controls() {
        assert_eq!(BreakOption::Duration.level(), Level::Basic);
        assert_eq!(BreakOption::Actions.tab(), Tab::Actions);
        assert_eq!(BreakOption::Actions.level(), Level::Common);
        assert_eq!(BreakOption::Opacity.tab(), Tab::Look);
        assert_eq!(BreakOption::Opacity.level(), Level::Advanced);
    }
}
