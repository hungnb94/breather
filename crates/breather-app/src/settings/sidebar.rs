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

/// Where a dragged break ends up when it is dropped above the row `row`. The
/// rows below the breaks count as the end of the list.
pub fn drop_index(from: usize, row: usize, breaks: usize) -> usize {
    let row = row.min(breaks);
    if row > from { row - 1 } else { row }
}

/// What to select after the break at `removed` is gone: the one that moved into
/// its place, else the one above, else General.
pub fn after_removal(config: &Config, removed: usize) -> Selection {
    config
        .breaks
        .get(removed)
        .or_else(|| config.breaks.last())
        .map_or(Selection::General, |entry| Selection::Break(entry.id))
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

    #[test]
    fn a_break_lands_above_the_row_it_is_dropped_on() {
        assert_eq!(drop_index(0, 2, 3), 1);
        assert_eq!(drop_index(0, 3, 3), 2);
        assert_eq!(drop_index(0, 4, 3), 2);
        assert_eq!(drop_index(2, 0, 3), 0);
        assert_eq!(drop_index(1, 1, 3), 1);
        assert_eq!(drop_index(1, 2, 3), 1);
    }

    #[test]
    fn deleting_selects_a_neighbour_and_then_general() {
        let mut config = Config::default();

        config.remove_break(BreakId(2));
        assert_eq!(after_removal(&config, 1), Selection::Break(BreakId(1)));
        config.remove_break(BreakId(1));
        assert_eq!(after_removal(&config, 0), Selection::General);
    }
}
