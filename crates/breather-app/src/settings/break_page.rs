//! Puts the page of a break together from its options.

use std::rc::Weak;

use breather_core::config::{BreakConfig, BreakOption, Config};
use breather_core::i18n::Key;

use super::form::{After, Form};
use super::{
    EnabledSwitch, actions, appearance, controls, hours, natural_break, schedule, start_mode,
    theme_choice,
};
use crate::runtime::Runtime;

/// The groups of the page in their order, each under its title.
const GROUPS: [(Key, &[BreakOption]); 7] = [
    (
        Key::Schedule,
        &[
            BreakOption::Duration,
            BreakOption::Repeats,
            BreakOption::CountFrom,
            BreakOption::SkipBeforeUpper,
            BreakOption::RestartAfterUpper,
        ],
    ),
    (
        Key::ActiveHoursHeading,
        &[BreakOption::ActiveHours, BreakOption::StartMode],
    ),
    (
        Key::AppearanceHeading,
        &[
            BreakOption::Cover,
            BreakOption::Background,
            BreakOption::Opacity,
            BreakOption::FadeIn,
            BreakOption::FadeOut,
        ],
    ),
    (Key::Themes, &[BreakOption::Themes]),
    (
        Key::ControlsHeading,
        &[
            BreakOption::ShowPostpone,
            BreakOption::ShowSkip,
            BreakOption::AllowEndEarly,
            BreakOption::StayUntilEnded,
            BreakOption::ShowCounts,
            BreakOption::PostponeMinutes,
            BreakOption::LockSeconds,
            BreakOption::PostponeLimit,
            BreakOption::SkipLimit,
        ],
    ),
    (Key::NaturalHeading, &[BreakOption::NaturalBreak]),
    (Key::ActionsHeading, &[BreakOption::Actions]),
];

/// Builds the page of `entry` and returns its Enabled switch.
pub fn build(
    form: &mut Form<'_>,
    config: &Config,
    entry: &BreakConfig,
    runtime: &Weak<Runtime>,
) -> EnabledSwitch {
    let enabled = name_and_enabled(form, config, entry);
    for (title, options) in GROUPS {
        let mut offered = options
            .iter()
            .filter(|option| option.is_offered(config, entry.id))
            .peekable();
        if offered.peek().is_some() {
            form.heading(title);
        }
        for &option in offered {
            rows(form, option, config, entry, runtime);
        }
    }
    enabled
}

fn name_and_enabled(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) -> EnabledSwitch {
    let id = entry.id;
    let name = form.text_of(Key::Name);
    let field = form.field(
        name,
        240.0,
        move |config| config.break_by_id(id).map(|entry| entry.name.clone()),
        config,
        move |text, config| {
            config.rename_break(id, text);
        },
    );
    form.row(name, &[&field]);
    form.switch(
        form.text_of(Key::Enabled),
        entry.enabled,
        After::Stay,
        move |on, config| {
            config.set_break_enabled(id, on);
        },
    )
}

/// The rows that set `option`.
fn rows(
    form: &mut Form<'_>,
    option: BreakOption,
    config: &Config,
    entry: &BreakConfig,
    runtime: &Weak<Runtime>,
) {
    match option {
        BreakOption::Duration => schedule::duration(form, config, entry),
        BreakOption::Repeats => schedule::repeats(form, config, entry, runtime),
        BreakOption::CountFrom => schedule::count_from(form, entry),
        BreakOption::SkipBeforeUpper => schedule::skip_before_upper(form, config, entry),
        BreakOption::RestartAfterUpper => schedule::restart_after_upper(form, entry),
        BreakOption::ActiveHours => hours::rows(form, entry),
        BreakOption::StartMode => start_mode::rows(form, config, entry),
        BreakOption::NaturalBreak => natural_break::rows(form, config, entry),
        BreakOption::Cover => appearance::cover(form, entry),
        BreakOption::Background => appearance::background_rows(form, entry),
        BreakOption::Opacity => appearance::opacity(form, entry),
        BreakOption::FadeIn => appearance::fade_in(form, config, entry),
        BreakOption::FadeOut => appearance::fade_out(form, config, entry),
        BreakOption::Themes => theme_choice::rows(form, entry, runtime),
        BreakOption::ShowPostpone => controls::show_postpone(form, entry),
        BreakOption::ShowSkip => controls::show_skip(form, entry),
        BreakOption::AllowEndEarly => controls::allow_end_early(form, entry),
        BreakOption::StayUntilEnded => controls::stay_until_ended(form, entry),
        BreakOption::ShowCounts => controls::show_counts(form, entry),
        BreakOption::PostponeMinutes => controls::postpone_minutes(form, config, entry),
        BreakOption::LockSeconds => controls::lock_seconds(form, config, entry),
        BreakOption::PostponeLimit => controls::postpone_limit(form, config, entry),
        BreakOption::SkipLimit => controls::skip_limit(form, config, entry),
        BreakOption::Actions => actions::rows(form, config, entry, runtime),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_has_every_option_once() {
        let options: Vec<_> = GROUPS.iter().flat_map(|(_, options)| *options).collect();

        for (index, option) in options.iter().enumerate() {
            assert!(!options[..index].contains(option), "{option:?}");
        }
        assert_eq!(options.len(), 24);
    }
}
