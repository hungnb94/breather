//! Puts the page of a break together from its options.

use std::rc::Weak;

use breather_core::config::{BreakConfig, BreakId, BreakOption, Config, Level, SettingsMode, Tab};
use breather_core::i18n::{Key, Language};
use objc2_app_kit::NSView;

use super::form::{After, Form};
use super::page_host::Unfolded;
use super::preview_box::{Look, PreviewBox};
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

/// The tabs of Expert in the order of their segments.
const TABS: [(Tab, Key); 4] = [
    (Tab::Schedule, Key::Schedule),
    (Tab::Look, Key::TabLook),
    (Tab::Controls, Key::ControlsHeading),
    (Tab::Actions, Key::ActionsHeading),
];

pub fn tab_at(segment: isize) -> Option<Tab> {
    let (tab, _) = TABS.get(usize::try_from(segment).ok()?)?;
    Some(*tab)
}

/// Builds the page of `entry`, with what is `unfolded` in Expert, and returns
/// its Enabled switch.
pub fn build(
    form: &mut Form<'_>,
    config: &Config,
    entry: &BreakConfig,
    unfolded: Unfolded,
    runtime: &Weak<Runtime>,
) -> EnabledSwitch {
    let tab = unfolded.tab;
    let mode = config.general.settings_mode;
    let enabled = name_and_enabled(form, config, entry);
    if mode == SettingsMode::Expert {
        let titles = TABS.map(|(_, title)| form.text_of(title));
        let selected = TABS.iter().position(|(other, _)| *other == tab);
        form.tabs(form.text_of(Key::Tabs), &titles, selected.unwrap_or(0));
    }
    for (title, options) in groups(config, entry.id, mode, tab) {
        form.heading(title);
        for option in options {
            rows(form, option, config, entry, runtime);
        }
    }
    let advanced = advanced(config, entry.id, mode, tab);
    if !advanced.is_empty() {
        form.disclosure(Key::Advanced, unfolded.advanced);
        if unfolded.advanced {
            for option in advanced {
                rows(form, option, config, entry, runtime);
            }
        }
    }
    if let Some(note) = hidden_note(config, entry.id, mode, form.language) {
        let title = form.text_of(Key::ShowInExpert);
        let button = form.button(title, title, true, |config| {
            config.general.settings_mode = SettingsMode::Expert;
        });
        form.row(&note, &[&button]);
    }
    enabled
}

/// The groups that `mode` shows for the break `id`, each with its options.
/// Simple has them all on one page, so `tab` counts in Expert only.
fn groups(
    config: &Config,
    id: BreakId,
    mode: SettingsMode,
    tab: Tab,
) -> Vec<(Key, Vec<BreakOption>)> {
    GROUPS
        .iter()
        .filter_map(|&(title, options)| {
            let shown: Vec<_> = options
                .iter()
                .copied()
                .filter(|option| match mode {
                    SettingsMode::Simple => option.level() == Level::Basic,
                    SettingsMode::Expert => {
                        option.tab() == tab && option.level() != Level::Advanced
                    }
                })
                .filter(|option| option.is_offered(config, id))
                .collect();
            (!shown.is_empty()).then_some((title, shown))
        })
        .collect()
}

/// The options of `tab` that Expert keeps folded away.
fn advanced(config: &Config, id: BreakId, mode: SettingsMode, tab: Tab) -> Vec<BreakOption> {
    if mode != SettingsMode::Expert {
        return Vec::new();
    }
    GROUPS
        .iter()
        .flat_map(|&(_, options)| options)
        .copied()
        .filter(|option| option.tab() == tab && option.level() == Level::Advanced)
        .filter(|option| option.is_offered(config, id))
        .collect()
}

/// What Simple says about the changed options it does not show.
fn hidden_note(
    config: &Config,
    id: BreakId,
    mode: SettingsMode,
    language: Language,
) -> Option<String> {
    let count = config.hidden_changes(id);
    let key = match (mode, count) {
        (SettingsMode::Expert, _) | (SettingsMode::Simple, 0) => return None,
        (SettingsMode::Simple, 1) => Key::OneMoreChanged,
        (SettingsMode::Simple, _) => Key::MoreChanged,
    };
    Some(language.format(key, &[("count", &count.to_string())]))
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

/// The small preview of the break and the button for the full one.
fn preview_row(form: &mut Form<'_>, id: BreakId, runtime: &Weak<Runtime>) {
    let shown = small_preview(form, id, runtime);
    let title = form.text_of(Key::PreviewBreak);
    let runtime = runtime.clone();
    let button = form.button(title, title, true, move |_| {
        if let Some(runtime) = runtime.upgrade() {
            runtime.preview_break(id);
        }
    });
    let mut views: Vec<&NSView> = shown.iter().map(PreviewBox::view).collect();
    views.push(&button);
    form.row("", &views);
    form.preview = shown;
}

fn small_preview(form: &Form<'_>, id: BreakId, runtime: &Weak<Runtime>) -> Option<PreviewBox> {
    let runtime = runtime.upgrade()?;
    let (theme, appearance, scene) = runtime.look_of_break(id)?;
    let name = theme_choice::shown_name(&theme, form.language, runtime.library().themes());
    let look = Look {
        scene: &scene,
        appearance,
        name: &name,
    };
    let loads = runtime.preview_loads();
    Some(PreviewBox::new(&look, form.language, loads, form.mtm))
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
        BreakOption::Background => {
            preview_row(form, entry.id, runtime);
            appearance::background_rows(form, entry);
        }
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

    #[test]
    fn simple_shows_only_the_basic_options() {
        let config = Config::default();

        let groups = groups(&config, BreakId(1), SettingsMode::Simple, Tab::Look);

        let shown: Vec<_> = groups
            .into_iter()
            .flat_map(|(_, options)| options)
            .collect();

        assert_eq!(
            shown,
            [
                BreakOption::Duration,
                BreakOption::Repeats,
                BreakOption::ActiveHours,
                BreakOption::Background,
                BreakOption::Themes,
                BreakOption::ShowPostpone,
                BreakOption::ShowSkip,
            ]
        );
    }

    #[test]
    fn expert_leaves_out_what_a_break_cannot_use() {
        let config = Config::default();
        let mode = SettingsMode::Expert;
        let count = |id| {
            TABS.iter()
                .map(|&(tab, _)| {
                    let groups = groups(&config, id, mode, tab);
                    let folded = advanced(&config, id, mode, tab).len();
                    folded + groups.iter().map(|(_, o)| o.len()).sum::<usize>()
                })
                .sum::<usize>()
        };

        // The first break has none above it.
        assert_eq!(count(BreakId(1)), 22);
        assert_eq!(count(BreakId(2)), 24);
    }

    #[test]
    fn a_tab_has_the_options_of_its_own() {
        let config = Config::default();

        for (segment, &(tab, _)) in TABS.iter().enumerate() {
            let groups = groups(&config, BreakId(2), SettingsMode::Expert, tab);

            assert!(!groups.is_empty(), "{tab:?}");
            let mut options = groups.iter().flat_map(|(_, options)| options);
            assert!(options.all(|option| option.tab() == tab));
            assert_eq!(tab_at(segment.cast_signed()), Some(tab));
        }
        assert_eq!(tab_at(-1), None);
    }

    #[test]
    fn only_expert_folds_the_rare_options_away() {
        let config = Config::default();
        let folded = |mode, tab| advanced(&config, BreakId(1), mode, tab);

        assert_eq!(
            folded(SettingsMode::Expert, Tab::Look),
            [
                BreakOption::Opacity,
                BreakOption::FadeIn,
                BreakOption::FadeOut
            ]
        );
        assert_eq!(folded(SettingsMode::Expert, Tab::Actions), []);
        assert_eq!(folded(SettingsMode::Simple, Tab::Look), []);
    }

    #[test]
    fn only_simple_counts_the_changed_options_it_hides() {
        let mut config = Config::default();
        let note = |config: &Config, mode| hidden_note(config, BreakId(1), mode, Language::English);
        assert_eq!(note(&config, SettingsMode::Simple), None);

        config.breaks[0].show_counts = true;
        assert_eq!(
            note(&config, SettingsMode::Simple).as_deref(),
            Some("1 more option is changed")
        );

        config.breaks[0].stay_until_ended = true;
        assert_eq!(
            note(&config, SettingsMode::Simple).as_deref(),
            Some("2 more options are changed")
        );
        assert_eq!(note(&config, SettingsMode::Expert), None);
    }
}
