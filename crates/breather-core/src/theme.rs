//! What a break screen shows behind its controls.

pub mod library;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::i18n::{Key, Language};
use crate::schedule::Rng;
use library::PictureFit;

/// The ids of the built-in themes.
pub const SIMPLE: &str = "simple";
pub const CLOCK: &str = "clock";
pub const BREATHING: &str = "breathing";
pub const REMINDERS: &str = "reminders";

/// Names a theme. Any text is taken, so that an unknown id does not spoil the
/// configuration; it is only looked up, never made part of a path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThemeId(String);

impl ThemeId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeOrder {
    #[default]
    InTurn,
    Random,
}

/// The themes of one break.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeChoice {
    pub themes: Vec<ThemeId>,
    pub order: ThemeOrder,
}

impl Default for ThemeChoice {
    fn default() -> Self {
        Self {
            themes: vec![ThemeId::new(SIMPLE)],
            order: ThemeOrder::InTurn,
        }
    }
}

impl ThemeChoice {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The theme of the turn that `turn` counts from 0, and the round that
    /// picks its sentence or picture. In turn, a round ends once every theme
    /// was shown, so that two themes do not keep to one sentence each. At
    /// random, the theme `shown` last is not shown again right away.
    pub(crate) fn pick(&self, turn: u32, shown: Option<&ThemeId>, rng: &mut Rng) -> (ThemeId, u32) {
        let count = u32::try_from(self.themes.len()).unwrap_or(u32::MAX);
        let (theme, round) = match self.order {
            _ if count < 2 => (self.themes.first(), turn),
            ThemeOrder::InTurn => (self.themes.get((turn % count) as usize), turn / count),
            ThemeOrder::Random => {
                let others = || self.themes.iter().filter(|&theme| Some(theme) != shown);
                let chosen = rng.below(others().count() as u64);
                (others().nth(chosen as usize), turn)
            }
        };
        let theme = theme.or_else(|| self.themes.first()).cloned();
        (theme.unwrap_or_else(|| ThemeId::new(SIMPLE)), round)
    }
}

/// What one break shows, drawn when it starts and kept until it ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub theme: ThemeId,
    /// Picks the sentence or the picture of the theme.
    pub round: u32,
    /// The color drawn for a random background.
    pub color: Option<Rgb>,
}

/// What a break screen draws behind its controls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scene {
    /// The backdrop alone.
    #[default]
    Simple,
    Sentence(String),
    Clock,
    Breathing,
    Picture {
        path: PathBuf,
        fit: PictureFit,
    },
    /// A page on this Mac, which may read its folder only.
    Page {
        folder: PathBuf,
        file: String,
    },
    /// A web page, by its https address.
    Site(String),
}

const REMINDER_SENTENCES: [Key; 10] = [
    Key::Reminder1,
    Key::Reminder2,
    Key::Reminder3,
    Key::Reminder4,
    Key::Reminder5,
    Key::Reminder6,
    Key::Reminder7,
    Key::Reminder8,
    Key::Reminder9,
    Key::Reminder10,
];

/// The sentences of Reminders, for a theme of the user's that starts from
/// them.
pub fn reminder_sentences(language: Language) -> Vec<String> {
    REMINDER_SENTENCES
        .iter()
        .map(|&sentence| language.text(sentence).to_owned())
        .collect()
}

/// The address a web theme may show for `typed`, which gets `https://` when
/// it names no scheme. `None` for another scheme, a user name or password, no
/// host, a broken port, or blanks inside.
pub fn web_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\') {
        return None;
    }
    let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match authority.strip_prefix('[') {
        Some(bracketed) => {
            let (host, after) = bracketed.split_once(']')?;
            let port = match after.strip_prefix(':') {
                Some(port) => Some(port),
                None => after.is_empty().then_some(None)?,
            };
            (host, port)
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let usable = scheme.eq_ignore_ascii_case("https")
        && !authority.contains('@')
        && !host.is_empty()
        && port.is_none_or(|port| port.parse::<u16>().is_ok());
    usable.then(|| format!("https://{rest}"))
}

/// What the break shows. An id that names no theme shows as Simple.
pub fn built_in_scene(look: &Look, language: Language) -> Scene {
    match look.theme.as_str() {
        CLOCK => Scene::Clock,
        BREATHING => Scene::Breathing,
        REMINDERS => {
            let sentence = REMINDER_SENTENCES[look.round as usize % REMINDER_SENTENCES.len()];
            Scene::Sentence(language.text(sentence).to_owned())
        }
        _ => Scene::Simple,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(ids: &[&str], order: ThemeOrder) -> ThemeChoice {
        ThemeChoice {
            themes: ids.iter().map(|&id| ThemeId::new(id)).collect(),
            order,
        }
    }

    fn picked(choice: &ThemeChoice, turn: u32) -> (String, u32) {
        let (theme, round) = choice.pick(turn, None, &mut Rng::new(1));
        (theme.as_str().to_owned(), round)
    }

    #[test]
    fn in_turn_a_round_goes_by_once_every_theme_was_shown() {
        let both = choice(&["a", "b"], ThemeOrder::InTurn);

        let turns: Vec<_> = (0..4).map(|turn| picked(&both, turn)).collect();

        let expected = [("a", 0), ("b", 0), ("a", 1), ("b", 1)];
        assert_eq!(turns, expected.map(|(id, round)| (id.to_owned(), round)));
    }

    #[test]
    fn one_theme_has_a_new_round_each_turn_and_none_means_simple() {
        for order in [ThemeOrder::InTurn, ThemeOrder::Random] {
            assert_eq!(picked(&choice(&["a"], order), 5), ("a".to_owned(), 5));
            assert_eq!(picked(&choice(&[], order), 2), (SIMPLE.to_owned(), 2));
        }
    }

    fn scene(theme: &str, round: u32) -> Scene {
        let look = Look {
            theme: ThemeId::new(theme),
            round,
            color: None,
        };
        built_in_scene(&look, Language::English)
    }

    #[test]
    fn reminders_show_one_sentence_a_round_and_then_start_over() {
        let sentences: std::collections::HashSet<_> = (0..10)
            .map(|round| match scene(REMINDERS, round) {
                Scene::Sentence(sentence) => sentence,
                other => panic!("a sentence is shown, not {other:?}"),
            })
            .collect();

        assert_eq!(sentences.len(), 10);
        assert_eq!(scene(REMINDERS, 10), scene(REMINDERS, 0));
    }

    #[test]
    fn the_clock_and_breathing_ids_show_their_themes() {
        assert_eq!(scene(CLOCK, 0), Scene::Clock);
        assert_eq!(scene(BREATHING, 3), Scene::Breathing);
    }

    #[test]
    fn simple_and_unknown_themes_show_the_backdrop_alone() {
        assert_eq!(scene(SIMPLE, 0), Scene::Simple);
        assert_eq!(scene("u123", 0), Scene::Simple);
    }

    #[test]
    fn only_an_https_address_with_a_host_is_taken() {
        for (typed, address) in [
            ("example.org", "https://example.org"),
            (
                " HTTPS://example.org/a?b=c@d ",
                "https://example.org/a?b=c@d",
            ),
            ("localhost:8443/x", "https://localhost:8443/x"),
            ("https://[::1]:443/", "https://[::1]:443/"),
        ] {
            assert_eq!(web_address(typed).as_deref(), Some(address), "{typed}");
        }
        for typed in [
            "",
            "https://",
            "http://example.org",
            "file:///etc/hosts",
            "javascript:alert(1)",
            "mailto:a@example.org",
            "https://user:secret@example.org",
            "user@example.org",
            "https:///path",
            "https://:443",
            "https://example.org:x",
            "https://[::1",
            "https://exa mple.org",
            "https://a.example\\@b.example",
        ] {
            assert_eq!(web_address(typed), None, "{typed}");
        }
    }

    #[test]
    fn at_random_the_theme_just_shown_is_passed_over() {
        let three = choice(&["a", "b", "c"], ThemeOrder::Random);
        let mut rng = Rng::new(7);
        let mut shown = None;
        let mut seen = std::collections::HashSet::new();

        for turn in 0..60 {
            let (theme, round) = three.pick(turn, shown.as_ref(), &mut rng);
            assert_ne!(Some(&theme), shown.as_ref());
            assert_eq!(round, turn);
            seen.insert(theme.clone());
            shown = Some(theme);
        }

        assert_eq!(seen.len(), 3);
    }
}
