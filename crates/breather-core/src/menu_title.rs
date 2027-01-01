use std::time::Duration;

use crate::config::{MenuBarOptions, MenuBarValue};
use crate::engine::{MenuView, Status};
use crate::i18n::{Key, Language, clock};

const LONGEST_NAME: usize = 24;

/// What the item in the menu bar shows. It always has an icon or a text, as it
/// could not be seen or clicked without either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuTitle {
    pub icon: bool,
    pub text: String,
}

impl MenuTitle {
    pub fn new(view: &MenuView, options: MenuBarOptions, language: Language) -> Self {
        let text = counted_break(view, options.long_breaks_only)
            .map(|(name, left)| match options.value {
                MenuBarValue::Nothing => String::new(),
                MenuBarValue::Time => time_left(left, language),
                MenuBarValue::NameAndTime => {
                    format!("{} {}", shortened(name), time_left(left, language))
                }
            })
            .unwrap_or_default();
        Self {
            icon: options.icon || text.is_empty(),
            text,
        }
    }
}

/// A break held past its time is not counted, as `0:00` would stay there for as
/// long as it is held.
fn counted_break(view: &MenuView, long_only: bool) -> Option<(&str, Duration)> {
    if long_only {
        let (name, left) = view.next_long.as_ref()?;
        return Some((name, *left));
    }
    match &view.status {
        Status::Next { remaining, .. } if view.hold.is_some() && remaining.is_zero() => None,
        Status::Next { name, remaining } | Status::OnBreak { name, remaining } => {
            Some((name, *remaining))
        }
        Status::NoBreaks | Status::Paused { .. } | Status::NothingScheduled => None,
    }
}

/// Whole minutes while the engine naps for several seconds, seconds once it
/// steps every second.
fn time_left(left: Duration, language: Language) -> String {
    if left > Duration::from_secs(60) {
        let minutes = left.as_secs().div_ceil(60).to_string();
        language.format(Key::MinutesShort, &[("minutes", &minutes)])
    } else {
        clock(left)
    }
}

fn shortened(name: &str) -> String {
    if name.chars().count() <= LONGEST_NAME {
        return name.to_owned();
    }
    let start: String = name.chars().take(LONGEST_NAME - 1).collect();
    format!("{}…", start.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Hold;

    fn view(status: Status) -> MenuView {
        MenuView {
            status,
            startable: Vec::new(),
            can_postpone_next: false,
            can_skip_next: false,
            hold: None,
            paused: Vec::new(),
            next_long: Some(("Normal".to_owned(), Duration::from_secs(1800))),
        }
    }

    fn next(name: &str, secs: u64) -> MenuView {
        view(Status::Next {
            name: name.to_owned(),
            remaining: Duration::from_secs(secs),
        })
    }

    fn shown(view: &MenuView, options: MenuBarOptions) -> (bool, String) {
        let title = MenuTitle::new(view, options, Language::English);
        (title.icon, title.text)
    }

    fn valued(value: MenuBarValue) -> MenuBarOptions {
        MenuBarOptions {
            value,
            ..MenuBarOptions::default()
        }
    }

    #[test]
    fn the_value_is_nothing_the_time_or_the_name_and_time() {
        let micro = next("Micro", 754);

        for (value, text) in [
            (MenuBarValue::Nothing, ""),
            (MenuBarValue::Time, "13 min"),
            (MenuBarValue::NameAndTime, "Micro 13 min"),
        ] {
            assert_eq!(shown(&micro, valued(value)), (true, text.to_owned()));
        }
        let last_minute = next("Micro", 60);
        assert_eq!(shown(&last_minute, MenuBarOptions::default()).1, "1:00");
    }

    #[test]
    fn a_hidden_icon_comes_back_while_there_is_no_text() {
        let hidden = |value| MenuBarOptions {
            icon: false,
            ..valued(value)
        };
        let mut held = next("Micro", 0);
        held.hold = Some(Hold::Resting);

        let time = hidden(MenuBarValue::Time);
        assert_eq!(
            shown(&next("Micro", 754), time),
            (false, "13 min".to_owned())
        );
        for empty in [
            held,
            view(Status::Paused { remaining: None }),
            view(Status::NothingScheduled),
            view(Status::NoBreaks),
        ] {
            assert_eq!(shown(&empty, time), (true, String::new()));
        }
        let nothing = hidden(MenuBarValue::Nothing);
        assert_eq!(shown(&next("Micro", 754), nothing), (true, String::new()));
    }

    #[test]
    fn a_short_break_can_be_left_out() {
        let options = MenuBarOptions {
            long_breaks_only: true,
            ..valued(MenuBarValue::NameAndTime)
        };
        let mut micro = next("Micro", 754);
        assert_eq!(shown(&micro, options).1, "Normal 30 min");

        micro.next_long = None;
        assert_eq!(shown(&micro, options), (true, String::new()));
    }

    #[test]
    fn a_name_over_24_characters_is_cut() {
        let named = |name: &str| shown(&next(name, 754), valued(MenuBarValue::NameAndTime)).1;

        let fits = "đ".repeat(24);
        assert_eq!(named(&fits), format!("{fits} 13 min"));
        let cut = format!("{}… 13 min", "đ".repeat(23));
        assert_eq!(named(&"đ".repeat(25)), cut);
    }
}
