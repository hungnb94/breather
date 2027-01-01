use super::{BreakConfig, Config, MICRO, NORMAL};

/// Which of the sample breaks the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Samples {
    pub normal: bool,
    pub micro: bool,
}

impl Samples {
    pub const BOTH: Self = Self {
        normal: true,
        micro: true,
    };
    pub const NONE: Self = Self {
        normal: false,
        micro: false,
    };
}

impl Config {
    /// Removes the breaks of a first run that were not chosen. One that was
    /// changed since is the user's own and stays.
    pub fn keep_samples(&mut self, chosen: Samples) {
        for (kept, sample) in [
            (chosen.normal, BreakConfig::normal(NORMAL)),
            (chosen.micro, BreakConfig::micro(MICRO)),
        ] {
            if !kept && self.break_by_id(sample.id) == Some(&sample) {
                self.remove_break(sample.id);
            }
        }
    }

    /// Adds the chosen breaks below those already there, which stay as they
    /// are.
    pub fn add_samples(&mut self, chosen: Samples) {
        if chosen.normal {
            let added = BreakConfig::normal(self.next_id());
            self.breaks.push(added);
        }
        if chosen.micro {
            let added = BreakConfig::micro(self.next_id());
            self.breaks.push(added);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BreakId;

    const ONLY_MICRO: Samples = Samples {
        normal: false,
        micro: true,
    };

    fn names(config: &Config) -> Vec<&str> {
        config.breaks.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn a_first_run_keeps_only_the_chosen_samples() {
        let only_normal = Samples {
            normal: true,
            micro: false,
        };
        for (chosen, expected) in [
            (Samples::BOTH, &["Normal", "Micro"][..]),
            (only_normal, &["Normal"]),
            (ONLY_MICRO, &["Micro"]),
            (Samples::NONE, &[]),
        ] {
            let mut config = Config::default();
            config.keep_samples(chosen);
            assert_eq!(names(&config), expected);
        }
    }

    #[test]
    fn a_sample_the_user_changed_is_not_removed() {
        let mut config = Config::default();
        config.set_break_enabled(NORMAL, false);
        let changed = config.breaks[0].clone();

        config.keep_samples(Samples::NONE);

        assert_eq!(config.breaks, [changed]);
    }

    #[test]
    fn added_samples_leave_the_breaks_already_there_alone() {
        let mut config = Config::default();
        config.rename_break(MICRO, "Eyes");
        let before = config.breaks.clone();

        config.add_samples(Samples::NONE);
        assert_eq!(config.breaks, before);

        config.add_samples(ONLY_MICRO);
        assert_eq!(config.breaks[..2], before);
        assert_eq!(config.breaks[2..], [BreakConfig::micro(BreakId(3))]);

        config.add_samples(Samples::BOTH);
        assert_eq!(names(&config)[3..], ["Normal", "Micro"]);
        assert_eq!(config.validate(), Ok(()));
    }
}
