use super::{AppliesTo, BreakConfig, BreakId, Config};
use crate::theme::{ThemeChoice, ThemeId};

impl Config {
    /// Appends a break with the Normal defaults and returns its id.
    pub fn add_break(&mut self, name: impl Into<String>) -> BreakId {
        let id = self.next_id();
        let mut added = BreakConfig::normal(id);
        added.name = name.into();
        self.breaks.push(added);
        id
    }

    /// Inserts a copy right below the original, under the same rules. `None`
    /// if `id` is unknown.
    pub fn duplicate_break(&mut self, id: BreakId, name: impl Into<String>) -> Option<BreakId> {
        let index = self.position(id)?;
        let copy_id = self.next_id();
        let mut copy = self.breaks[index].clone();
        copy.id = copy_id;
        copy.name = name.into();
        self.breaks.insert(index + 1, copy);
        for rule in &mut self.rules {
            if let AppliesTo::Only { breaks } = &mut rule.breaks
                && breaks.contains(&id)
            {
                breaks.push(copy_id);
            }
        }
        Some(copy_id)
    }

    pub fn remove_break(&mut self, id: BreakId) -> bool {
        let Some(index) = self.position(id) else {
            return false;
        };
        self.highest_id = self.highest_id.max(id.0);
        self.breaks.remove(index);
        for rule in &mut self.rules {
            if let AppliesTo::Only { breaks } = &mut rule.breaks {
                breaks.retain(|kept| *kept != id);
            }
        }
        true
    }

    pub fn rename_break(&mut self, id: BreakId, name: impl Into<String>) -> bool {
        self.break_mut(id)
            .map(|entry| entry.name = name.into())
            .is_some()
    }

    pub fn set_break_enabled(&mut self, id: BreakId, enabled: bool) -> bool {
        self.break_mut(id)
            .map(|entry| entry.enabled = enabled)
            .is_some()
    }

    /// Moves a break so that it ends up at `index`, clamped to the last position.
    /// The order is the priority: the upper break wins a clash.
    pub fn move_break(&mut self, id: BreakId, index: usize) -> bool {
        let Some(from) = self.position(id) else {
            return false;
        };
        let moved = self.breaks.remove(from);
        self.breaks.insert(index.min(self.breaks.len()), moved);
        true
    }

    /// Takes a removed theme from every break. One left without a theme is
    /// Simple again.
    pub fn forget_theme(&mut self, theme: &ThemeId) {
        for entry in &mut self.breaks {
            entry.themes.themes.retain(|kept| kept != theme);
            if entry.themes.themes.is_empty() {
                entry.themes.themes = ThemeChoice::default().themes;
            }
        }
    }

    pub fn break_by_id(&self, id: BreakId) -> Option<&BreakConfig> {
        self.breaks.iter().find(|entry| entry.id == id)
    }

    pub fn break_mut(&mut self, id: BreakId) -> Option<&mut BreakConfig> {
        self.breaks.iter_mut().find(|entry| entry.id == id)
    }

    fn position(&self, id: BreakId) -> Option<usize> {
        self.breaks.iter().position(|entry| entry.id == id)
    }

    pub(super) fn next_id(&mut self) -> BreakId {
        let present = self.breaks.iter().map(|entry| entry.id.0);
        let highest = present.fold(self.highest_id, u64::max);
        self.highest_id = highest.saturating_add(1);
        BreakId(self.highest_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(config: &Config) -> Vec<&str> {
        config.breaks.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn add_rename_duplicate_and_remove_keep_ids_unique() {
        let mut config = Config::default();

        let added = config.add_break("Stretch");
        let copy = config.duplicate_break(BreakId(1), "Normal copy").unwrap();
        assert!(config.rename_break(added, "Walk"));

        assert_eq!(names(&config), ["Normal", "Normal copy", "Micro", "Walk"]);
        assert_eq!(config.validate(), Ok(()));
        assert_eq!(
            config.break_by_id(copy).unwrap().schedule,
            config.break_by_id(BreakId(1)).unwrap().schedule
        );

        assert!(config.remove_break(copy));
        assert!(!config.remove_break(copy));
        assert_eq!(names(&config), ["Normal", "Micro", "Walk"]);
    }

    #[test]
    fn a_forgotten_theme_leaves_every_break_with_one_to_show() {
        let mut config = Config::default();
        let theme = ThemeId::new("u1");
        let kept = ThemeId::new("clock");
        config.breaks[0].themes.themes = vec![theme.clone(), kept.clone()];
        config.breaks[1].themes.themes = vec![theme.clone()];

        config.forget_theme(&theme);

        assert_eq!(config.breaks[0].themes.themes, [kept]);
        assert_eq!(config.breaks[1].themes, ThemeChoice::default());
    }

    #[test]
    fn toggle_and_reorder() {
        let mut config = Config::default();

        assert!(config.set_break_enabled(BreakId(2), false));
        assert!(config.move_break(BreakId(2), 0));
        assert_eq!(names(&config), ["Micro", "Normal"]);
        assert!(!config.breaks[0].enabled);

        assert!(config.move_break(BreakId(2), 99));
        assert_eq!(names(&config), ["Normal", "Micro"]);
    }

    #[test]
    fn an_empty_list_can_be_filled_again() {
        let mut config = Config::default();
        config.remove_break(BreakId(1));
        config.remove_break(BreakId(2));

        assert!(config.breaks.is_empty());
        assert!(!config.rename_break(BreakId(1), "x"));
        assert!(!config.move_break(BreakId(1), 0));
        assert_eq!(config.duplicate_break(BreakId(1), "x"), None);
        assert_eq!(config.add_break("New"), BreakId(3));
    }

    #[test]
    fn the_id_of_a_removed_break_is_not_given_out_again() {
        let mut config = Config::default();
        let added = config.add_break("Stretch");
        config.remove_break(added);

        assert_eq!(config.add_break("Walk"), BreakId(4));
        config.remove_break(BreakId(4));
        assert_eq!(config.duplicate_break(BreakId(1), "x"), Some(BreakId(5)));
    }
}
