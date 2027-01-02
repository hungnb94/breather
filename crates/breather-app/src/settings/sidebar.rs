use breather_core::config::{BreakId, Config};
use breather_core::i18n::{Key, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Break(BreakId),
    Themes,
    Activity,
    Rules,
    General,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub selection: Selection,
    pub title: String,
    /// A break that is switched off.
    pub dimmed: bool,
}

/// The rows that follow the breaks and stay where they are.
pub const FIXED_ROWS: usize = 4;

/// The breaks in their order, then Themes, Activity, Rules and General.
pub fn rows(config: &Config, language: Language) -> Vec<Row> {
    let breaks = config.breaks.iter().map(|entry| Row {
        selection: Selection::Break(entry.id),
        title: if entry.enabled {
            entry.name.clone()
        } else {
            language.format(Key::BreakOff, &[("name", &entry.name)])
        },
        dimmed: !entry.enabled,
    });
    let page = |selection, title| Row {
        selection,
        title: language.text(title).to_owned(),
        dimmed: false,
    };
    let pages: [Row; FIXED_ROWS] = [
        page(Selection::Themes, Key::Themes),
        page(Selection::Activity, Key::Activity),
        page(Selection::Rules, Key::Rules),
        page(Selection::General, Key::General),
    ];
    breaks.chain(pages).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_come_first_and_general_last() {
        let mut config = Config::default();
        config.set_break_enabled(BreakId(2), false);

        let titles: Vec<_> = rows(&config, Language::English)
            .into_iter()
            .map(|row| (row.title, row.dimmed))
            .collect();

        assert_eq!(
            titles,
            [
                ("Normal".to_owned(), false),
                ("Micro (off)".to_owned(), true),
                ("Themes".to_owned(), false),
                ("Activity".to_owned(), false),
                ("Rules".to_owned(), false),
                ("General".to_owned(), false),
            ]
        );
    }
}
