//! The themes of a break.

use breather_core::config::BreakConfig;
use breather_core::i18n::{Key, Language};
use breather_core::theme::{BREATHING, CLOCK, REMINDERS, SIMPLE, ThemeChoice, ThemeId, ThemeOrder};

use super::form::{Form, edit_break};

const ORDERS: [ThemeOrder; 2] = [ThemeOrder::InTurn, ThemeOrder::Random];

/// The themes a break can take, in the order they take turns.
fn offered(language: Language) -> Vec<(ThemeId, String)> {
    [
        (SIMPLE, Key::ThemeSimple),
        (CLOCK, Key::ThemeClock),
        (BREATHING, Key::ThemeBreathing),
        (REMINDERS, Key::ThemeReminders),
    ]
    .map(|(id, name)| (ThemeId::new(id), language.text(name).to_owned()))
    .into()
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

pub fn section(form: &mut Form<'_>, entry: &BreakConfig) {
    let id = entry.id;
    form.heading(Key::Themes);
    let offered = offered(form.language);
    let ids: Vec<_> = offered.iter().map(|(theme, _)| theme.clone()).collect();
    for (theme, name) in offered {
        let on = entry.themes.themes.contains(&theme);
        let ids = ids.clone();
        form.switch(&name, on, move |on, config| {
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
