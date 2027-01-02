use std::rc::Weak;

use breather_core::config::{Config, General, MenuBarOptions, MenuBarValue, SettingsMode};
use breather_core::i18n::{Key, Language};

use super::form::{After, Form};
use crate::assistant::Purpose;
use crate::runtime::Runtime;

/// Each language is named in itself, so that it can be found from any other.
const LANGUAGES: [(Language, &str); 3] = [
    (Language::English, "English"),
    (Language::Vietnamese, "Tiếng Việt"),
    (Language::SimplifiedChinese, "简体中文"),
];

/// The choice at `index` of the pop-up, whose first entry follows the system.
fn choice_at(index: usize) -> Option<Language> {
    let named = index.checked_sub(1)?;
    LANGUAGES.get(named).map(|(language, _)| *language)
}

fn index_of(choice: Option<Language>) -> usize {
    LANGUAGES
        .iter()
        .position(|(language, _)| Some(*language) == choice)
        .map_or(0, |named| named + 1)
}

pub fn section(form: &mut Form<'_>, config: &Config, runtime: &Weak<Runtime>) {
    let general = &config.general;
    form.heading(Key::General);
    let label = form.text_of(Key::LaunchAtLogin);
    // Rebuilds, so that a refused change is not left checked.
    form.switch(
        label,
        general.launch_at_login,
        After::Rebuild,
        |on, config| {
            config.general.launch_at_login = on;
        },
    );
    let label = form.text_of(Key::HideDockIcon);
    form.switch(
        label,
        general.hide_dock_icon,
        After::Rebuild,
        |on, config| {
            config.general.hide_dock_icon = on;
        },
    );
    language_popup(form, general.language);
    let runtime = runtime.clone();
    let title = form.text_of(Key::OpenSetup);
    let open = form.button(title, title, true, move |_| {
        if let Some(runtime) = runtime.upgrade() {
            runtime.show_assistant(Purpose::AddBreaks);
        }
    });
    form.row("", &[&open]);
    menu_bar_section(form, general);
}

/// Without an icon the item needs a value, so the last of the two cannot be
/// switched off.
fn menu_bar_section(form: &mut Form<'_>, general: &General) {
    let options = general.menu_bar;
    form.heading(Key::MenuBarHeading);
    let label = form.text_of(Key::ShowInMenuBar);
    form.switch(label, options.shown, After::Rebuild, |on, config| {
        config.general.menu_bar.shown = on;
    });
    if !options.shown {
        if general.hide_dock_icon {
            form.wrapping_note(Key::ReopenFromFinder);
        }
        return;
    }
    let label = form.text_of(Key::ShowMenuBarIcon);
    let icon = form.rebuilding_checkbox(label, options.icon, |on, config| {
        config.general.menu_bar.icon = on;
    });
    icon.setEnabled(!needs_icon(options));
    let values = values(options);
    let titles: Vec<_> = values
        .iter()
        .map(|value| form.text_of(value_title(*value)))
        .collect();
    let selected = values.iter().position(|value| *value == options.value);
    form.popup(
        Key::MenuBarBreak,
        &titles,
        selected.unwrap_or(0),
        move |index, config| {
            if let Some(value) = values.get(index) {
                config.general.menu_bar.value = *value;
            }
        },
    );
    if general.settings_mode == SettingsMode::Simple {
        return;
    }
    let label = form.text_of(Key::LongBreaksOnly);
    let long_only = form.checkbox(label, options.long_breaks_only, |on, config| {
        config.general.menu_bar.long_breaks_only = on;
    });
    long_only.setEnabled(options.value != MenuBarValue::Nothing);
}

fn needs_icon(options: MenuBarOptions) -> bool {
    options.icon && options.value == MenuBarValue::Nothing
}

/// The values to choose from. A file edited by hand can have neither icon nor
/// value, and then shows what it has.
fn values(options: MenuBarOptions) -> Vec<MenuBarValue> {
    let nothing = options.icon || options.value == MenuBarValue::Nothing;
    let nothing = nothing.then_some(MenuBarValue::Nothing);
    nothing
        .into_iter()
        .chain([MenuBarValue::Time, MenuBarValue::NameAndTime])
        .collect()
}

fn value_title(value: MenuBarValue) -> Key {
    match value {
        MenuBarValue::Nothing => Key::MenuBarNothing,
        MenuBarValue::Time => Key::MenuBarTime,
        MenuBarValue::NameAndTime => Key::MenuBarNameAndTime,
    }
}

pub fn language_popup(form: &mut Form<'_>, choice: Option<Language>) {
    let mut titles = vec![form.text_of(Key::SystemLanguage)];
    titles.extend(LANGUAGES.map(|(_, name)| name));
    form.popup(
        Key::LanguageChoice,
        &titles,
        index_of(choice),
        |index, config| config.general.language = choice_at(index),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_entry_follows_the_system_and_the_rest_are_every_language() {
        assert_eq!(choice_at(0), None);
        assert_eq!(index_of(None), 0);
        for language in Language::ALL {
            assert_eq!(choice_at(index_of(Some(language))), Some(language));
        }
        assert_eq!(choice_at(LANGUAGES.len() + 1), None);
    }

    #[test]
    fn the_icon_and_the_value_cannot_both_be_switched_off() {
        for (icon, value, icon_locked, offers_nothing) in [
            (true, MenuBarValue::Time, false, true),
            (true, MenuBarValue::Nothing, true, true),
            (false, MenuBarValue::Time, false, false),
            (false, MenuBarValue::NameAndTime, false, false),
            (false, MenuBarValue::Nothing, false, true),
        ] {
            let options = MenuBarOptions {
                icon,
                value,
                ..MenuBarOptions::default()
            };
            assert_eq!(needs_icon(options), icon_locked, "{options:?}");
            let offered = values(options);
            assert_eq!(
                offered.contains(&MenuBarValue::Nothing),
                offers_nothing,
                "{options:?}"
            );
            assert!(offered.contains(&value), "{options:?}");
        }
    }
}
