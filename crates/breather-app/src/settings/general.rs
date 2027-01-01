use breather_core::config::Config;
use breather_core::i18n::{Key, Language};

use super::form::Form;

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

pub fn section(form: &mut Form<'_>, config: &Config) {
    let general = &config.general;
    form.heading(Key::General);
    let label = form.text_of(Key::LaunchAtLogin);
    // Rebuilds, so that a refused change is not left checked.
    form.switch(label, general.launch_at_login, |on, config| {
        config.general.launch_at_login = on;
    });
    let label = form.text_of(Key::HideDockIcon);
    form.checkbox(label, general.hide_dock_icon, |on, config| {
        config.general.hide_dock_icon = on;
    });
    language_popup(form, general.language);
}

fn language_popup(form: &mut Form<'_>, choice: Option<Language>) {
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
}
