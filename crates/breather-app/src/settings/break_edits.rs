//! What adding, copying, moving and deleting a break do to the configuration,
//! and what is selected afterwards.

use breather_core::config::{BreakId, Config};
use breather_core::i18n::{Key, Language};

use super::sidebar::{self, Selection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

pub fn add(config: &mut Config, name: &str) -> Selection {
    Selection::Break(config.add_break(name))
}

pub fn duplicate(config: &mut Config, id: BreakId, language: Language) -> Option<Selection> {
    let name = &config.break_by_id(id)?.name;
    let name = language.format(Key::BreakCopyName, &[("name", name)]);
    config.duplicate_break(id, name).map(Selection::Break)
}

pub fn move_by_one(config: &mut Config, id: BreakId, direction: Direction) -> Option<Selection> {
    let from = position(config, id)?;
    let to = match direction {
        Direction::Up => from.checked_sub(1)?,
        Direction::Down => from + 1,
    };
    config.move_break(id, to);
    Some(Selection::Break(id))
}

/// Moves a dragged break above the row `row`.
pub fn drop_at(config: &mut Config, id: BreakId, row: usize) -> Option<Selection> {
    let from = position(config, id)?;
    config.move_break(id, drop_index(from, row, config.breaks.len()));
    Some(Selection::Break(id))
}

pub fn delete(config: &mut Config, id: BreakId) -> Option<Selection> {
    let index = position(config, id)?;
    config.remove_break(id);
    Some(after_removal(config, index))
}

fn position(config: &Config, id: BreakId) -> Option<usize> {
    config.breaks.iter().position(|entry| entry.id == id)
}

/// Where a dragged break ends up when it is dropped above the row `row`.
fn drop_index(from: usize, row: usize, breaks: usize) -> usize {
    let above = sidebar::position_above(row, breaks);
    if above > from { above - 1 } else { above }
}

/// What to select after the break at `removed` is gone: the one that moved into
/// its place, else the one above, else General.
fn after_removal(config: &Config, removed: usize) -> Selection {
    config
        .breaks
        .get(removed)
        .or_else(|| config.breaks.last())
        .map_or(Selection::General, |entry| Selection::Break(entry.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(config: &Config) -> Vec<&str> {
        config.breaks.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn a_new_break_is_last_and_selected() {
        let mut config = Config::default();

        let selected = add(&mut config, "Break");

        assert_eq!(names(&config), ["Normal", "Micro", "Break"]);
        assert_eq!(selected, Selection::Break(config.breaks[2].id));
    }

    #[test]
    fn a_copy_goes_below_its_original_and_is_selected() {
        let mut config = Config::default();

        let selected = duplicate(&mut config, BreakId(1), Language::English);

        assert_eq!(names(&config), ["Normal", "Normal copy", "Micro"]);
        assert_eq!(selected, Some(Selection::Break(config.breaks[1].id)));
        assert_eq!(duplicate(&mut config, BreakId(99), Language::English), None);
    }

    #[test]
    fn a_break_moves_one_place_and_stays_in_the_list() {
        let mut config = Config::default();
        let moved = Some(Selection::Break(BreakId(1)));

        assert_eq!(move_by_one(&mut config, BreakId(1), Direction::Up), None);
        assert_eq!(move_by_one(&mut config, BreakId(1), Direction::Down), moved);
        assert_eq!(names(&config), ["Micro", "Normal"]);
        assert_eq!(move_by_one(&mut config, BreakId(1), Direction::Down), moved);
        assert_eq!(names(&config), ["Micro", "Normal"]);
        assert_eq!(move_by_one(&mut config, BreakId(1), Direction::Up), moved);
        assert_eq!(names(&config), ["Normal", "Micro"]);
    }

    #[test]
    fn a_dropped_break_is_moved_and_selected() {
        let mut config = Config::default();

        let selected = drop_at(&mut config, BreakId(1), 3);

        assert_eq!(names(&config), ["Micro", "Normal"]);
        assert_eq!(selected, Some(Selection::Break(BreakId(1))));
        assert_eq!(drop_at(&mut config, BreakId(99), 0), None);
    }

    #[test]
    fn a_break_lands_above_the_row_it_is_dropped_on() {
        assert_eq!(drop_index(0, 3, 3), 1);
        assert_eq!(drop_index(0, 4, 3), 2);
        assert_eq!(drop_index(0, 5, 3), 2);
        assert_eq!(drop_index(2, 1, 3), 0);
        assert_eq!(drop_index(2, 0, 3), 0);
        assert_eq!(drop_index(1, 2, 3), 1);
        assert_eq!(drop_index(1, 3, 3), 1);
    }

    #[test]
    fn deleting_selects_a_neighbour_and_then_general() {
        let mut config = Config::default();

        assert_eq!(
            delete(&mut config, BreakId(2)),
            Some(Selection::Break(BreakId(1)))
        );
        assert_eq!(delete(&mut config, BreakId(1)), Some(Selection::General));
        assert_eq!(delete(&mut config, BreakId(1)), None);
        assert_eq!(after_removal(&config, 0), Selection::General);
    }
}
