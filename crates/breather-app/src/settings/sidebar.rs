use breather_core::config::{BreakId, Config};
use breather_core::i18n::{Key, Language};

use super::schedule_text;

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
    /// `None` for the title of a group, which cannot be selected.
    pub selection: Option<Selection>,
    pub title: String,
    /// A second, smaller line.
    pub detail: Option<String>,
    /// The name of the SF Symbol before the title.
    pub symbol: Option<&'static str>,
    /// A break that is switched off.
    pub dimmed: bool,
}

/// The SF Symbol of the row that selects `selection`.
fn symbol_of(selection: Selection) -> &'static str {
    match selection {
        Selection::Break(_) => "cup.and.saucer",
        Selection::Themes => "paintpalette",
        Selection::Activity => "chart.bar",
        Selection::Rules => "list.bullet",
        Selection::General => "gearshape",
    }
}

/// The rows above the first break: the title of their group.
const ROWS_ABOVE_BREAKS: usize = 1;

/// The place among `breaks` breaks that is above the row `row`. The rows below
/// the breaks count as the end of the list.
pub fn position_above(row: usize, breaks: usize) -> usize {
    row.saturating_sub(ROWS_ABOVE_BREAKS).min(breaks)
}

/// The row a dragged break is dropped above, when it is dragged over `row`.
pub fn drop_row(row: usize, breaks: usize) -> usize {
    position_above(row, breaks) + ROWS_ABOVE_BREAKS
}

/// The breaks in their order, then Themes, Activity, Rules and General, each
/// group under its title.
pub fn rows(config: &Config, language: Language) -> Vec<Row> {
    let heading = |title| Row {
        selection: None,
        title: language.text(title).to_owned(),
        detail: None,
        symbol: None,
        dimmed: false,
    };
    let breaks = config.breaks.iter().map(|entry| Row {
        selection: Some(Selection::Break(entry.id)),
        title: if entry.enabled {
            entry.name.clone()
        } else {
            language.format(Key::BreakOff, &[("name", &entry.name)])
        },
        detail: Some(schedule_text::summary(entry, language)),
        symbol: Some(symbol_of(Selection::Break(entry.id))),
        dimmed: !entry.enabled,
    });
    let page = |selection, title| Row {
        selection: Some(selection),
        title: language.text(title).to_owned(),
        detail: None,
        symbol: Some(symbol_of(selection)),
        dimmed: false,
    };
    let pages = [
        heading(Key::AppGroup),
        page(Selection::Themes, Key::Themes),
        page(Selection::Activity, Key::Activity),
        page(Selection::Rules, Key::Rules),
        page(Selection::General, Key::General),
    ];
    std::iter::once(heading(Key::BreakList))
        .chain(breaks)
        .chain(pages)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSString;

    #[test]
    fn every_row_has_a_symbol_the_system_knows_and_a_break_its_schedule() {
        let rows = rows(&Config::default(), Language::English);

        for row in &rows {
            assert_eq!(row.symbol.is_some(), row.selection.is_some(), "{row:?}");
            if let Some(symbol) = row.symbol {
                let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str(symbol),
                    None,
                );
                assert!(image.is_some(), "{symbol}");
            }
        }
        assert_eq!(rows[1].detail.as_deref(), Some("10 min every 60 min"));
    }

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
                ("Breaks".to_owned(), false),
                ("Normal".to_owned(), false),
                ("Micro (off)".to_owned(), true),
                ("Breather".to_owned(), false),
                ("Themes".to_owned(), false),
                ("Activity".to_owned(), false),
                ("Rules".to_owned(), false),
                ("General".to_owned(), false),
            ]
        );
    }

    #[test]
    fn a_dragged_row_stays_among_the_breaks() {
        assert_eq!(
            [0, 1, 2, 3, 4, 9].map(|row| drop_row(row, 2)),
            [1, 1, 2, 3, 3, 3]
        );
    }
}
