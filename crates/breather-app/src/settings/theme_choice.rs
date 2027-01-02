//! The themes of a break.

use std::rc::Weak;

use breather_core::config::BreakConfig;
use breather_core::i18n::{Key, Language};
use breather_core::theme::library::Theme;
use breather_core::theme::{BREATHING, CLOCK, REMINDERS, SIMPLE, ThemeChoice, ThemeId, ThemeOrder};

use super::form::{Form, edit_break};
use crate::runtime::Runtime;

const ORDERS: [ThemeOrder; 2] = [ThemeOrder::InTurn, ThemeOrder::Random];

pub(super) const BUILT_IN: [(&str, Key); 4] = [
    (SIMPLE, Key::ThemeSimple),
    (CLOCK, Key::ThemeClock),
    (BREATHING, Key::ThemeBreathing),
    (REMINDERS, Key::ThemeReminders),
];

/// What the user reads as the name of their theme.
pub(super) fn name_of(theme: &Theme, language: Language) -> String {
    if theme.name.trim().is_empty() {
        language.text(Key::ThemeUntitled).to_owned()
    } else {
        theme.name.clone()
    }
}

/// The name of `id`, which is empty for a theme that is gone.
pub(super) fn shown_name(id: &ThemeId, language: Language, own: &[Theme]) -> String {
    offered(language, own)
        .into_iter()
        .find(|(other, _)| other == id)
        .map_or_else(String::new, |(_, name)| name)
}

/// The themes a break can take, in the order they take turns: the built-in
/// ones, then the user's as they were made.
fn offered(language: Language, own: &[Theme]) -> Vec<(ThemeId, String)> {
    let built_in = BUILT_IN.map(|(id, name)| (ThemeId::new(id), language.text(name).to_owned()));
    let own = own
        .iter()
        .map(|theme| (theme.id.clone(), name_of(theme, language)));
    built_in.into_iter().chain(own).collect()
}

/// `current` with `theme` switched on or off. The chosen ones keep the order
/// of `offered`, and with none chosen the break is Simple.
fn switched(current: &ThemeChoice, offered: &[ThemeId], theme: &ThemeId, on: bool) -> ThemeChoice {
    let themes: Vec<_> = offered
        .iter()
        .filter(|&id| {
            if id == theme {
                on
            } else {
                current.themes.contains(id)
            }
        })
        .cloned()
        .collect();
    ThemeChoice {
        themes: if themes.is_empty() {
            ThemeChoice::default().themes
        } else {
            themes
        },
        order: current.order,
    }
}

pub fn rows(form: &mut Form<'_>, entry: &BreakConfig, runtime: &Weak<Runtime>) {
    let id = entry.id;
    let offered = match runtime.upgrade() {
        Some(runtime) => offered(form.language, runtime.library().themes()),
        None => offered(form.language, &[]),
    };
    let ids: Vec<_> = offered.iter().map(|(theme, _)| theme.clone()).collect();
    for (theme, name) in offered {
        let on = entry.themes.themes.contains(&theme);
        let ids = ids.clone();
        form.rebuilding_checkbox(&name, on, move |on, config| {
            edit_break(config, id, |entry| {
                entry.themes = switched(&entry.themes, &ids, &theme, on);
            });
        });
    }
    if entry.themes.themes.len() > 1 {
        let titles = [
            form.text_of(Key::ThemeInTurn),
            form.text_of(Key::ThemeAtRandom),
        ];
        let selected = usize::from(entry.themes.order == ThemeOrder::Random);
        form.popup(
            Key::ThemeOrderLabel,
            &titles,
            selected,
            move |chosen, config| {
                if let Some(&order) = ORDERS.get(chosen) {
                    edit_break(config, id, |entry| entry.themes.order = order);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<ThemeId> {
        names.iter().map(|&name| ThemeId::new(name)).collect()
    }

    #[test]
    fn the_users_themes_follow_the_built_in_ones() {
        let own = Theme {
            id: ThemeId::new("u1"),
            name: " ".to_owned(),
            kind: breather_core::theme::library::ThemeKind::Text { sentences: vec![] },
        };

        let offered = offered(Language::English, &[own]);

        assert_eq!(offered.len(), 5);
        assert_eq!(
            offered[4],
            (ThemeId::new("u1"), "Untitled theme".to_owned())
        );
    }

    #[test]
    fn a_theme_is_named_by_its_id_and_a_gone_one_has_no_name() {
        let name = |id| shown_name(&ThemeId::new(id), Language::English, &[]);

        assert_eq!(name(CLOCK), "Clock");
        assert_eq!(name("u9"), "");
    }

    #[test]
    fn chosen_themes_keep_the_order_of_the_list_and_none_means_simple() {
        let offered = ids(&["simple", "reminders", "u1"]);
        let mut choice = ThemeChoice {
            themes: ids(&["u1"]),
            order: ThemeOrder::Random,
        };

        choice = switched(&choice, &offered, &offered[1], true);
        assert_eq!(choice.themes, ids(&["reminders", "u1"]));
        assert_eq!(choice.order, ThemeOrder::Random);

        choice = switched(&choice, &offered, &offered[2], false);
        choice = switched(&choice, &offered, &offered[1], false);
        assert_eq!(choice.themes, ids(&["simple"]));
    }

    #[test]
    fn a_theme_that_is_gone_is_dropped_by_the_next_choice() {
        let offered = ids(&["simple", "reminders"]);
        let choice = ThemeChoice {
            themes: ids(&["u9"]),
            order: ThemeOrder::InTurn,
        };

        let choice = switched(&choice, &offered, &offered[1], true);

        assert_eq!(choice.themes, ids(&["reminders"]));
    }
}
