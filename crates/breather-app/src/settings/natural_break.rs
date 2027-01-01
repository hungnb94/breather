use breather_core::config::{BreakConfig, BreakId, Config, NaturalBreak, Schedule};
use breather_core::i18n::Key;

use super::form::{Form, edit_break};

const KINDS: [Key; 4] = [
    Key::NaturalIgnore,
    Key::NaturalPause,
    Key::NaturalCountBack,
    Key::NaturalReset,
];
/// The positions in `KINDS` of the choices that mean something for
/// `schedule`.
fn offered(schedule: &Schedule) -> &'static [usize] {
    match schedule {
        Schedule::Every { .. } | Schedule::Random { .. } => &[0, 1, 2, 3],
        Schedule::Hourly { .. } => &[0, 3],
        Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. } => &[],
    }
}

/// A fixed time has no countdown, so its two choices are worded differently.
fn title_of(schedule: &Schedule, kind: usize) -> Key {
    match (schedule, kind) {
        (Schedule::Hourly { .. }, 3) => Key::NaturalSkipNext,
        (Schedule::Hourly { .. }, _) => Key::NaturalOnTime,
        _ => KINDS[kind],
    }
}

const DEFAULT_RESET_MINUTES: u32 = 5;

/// The position of the choice in `KINDS`.
fn kind_of(choice: NaturalBreak) -> usize {
    match choice {
        NaturalBreak::Ignore => 0,
        NaturalBreak::Pause => 1,
        NaturalBreak::CountBack => 2,
        NaturalBreak::ResetAfter { .. } => 3,
    }
}

fn switched(current: NaturalBreak, kind: usize) -> NaturalBreak {
    match kind {
        1 => NaturalBreak::Pause,
        2 => NaturalBreak::CountBack,
        3 if kind_of(current) == 3 => current,
        3 => NaturalBreak::ResetAfter {
            minutes: DEFAULT_RESET_MINUTES,
        },
        _ => NaturalBreak::Ignore,
    }
}

fn set(config: &mut Config, id: BreakId, choice: impl FnOnce(NaturalBreak) -> NaturalBreak) {
    edit_break(config, id, |entry| {
        entry.natural_break = choice(entry.natural_break);
    });
}

pub fn section(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    let id = entry.id;
    let offered = offered(&entry.schedule);
    if offered.is_empty() {
        return;
    }
    form.heading(Key::NaturalHeading);
    let titles: Vec<_> = offered
        .iter()
        .map(|&kind| form.text_of(title_of(&entry.schedule, kind)))
        .collect();
    let stored = kind_of(entry.natural_break);
    // A stored choice the schedule cannot follow acts as the first one.
    let selected = offered.iter().position(|&kind| kind == stored);
    form.popup(
        Key::WhenIdle,
        &titles,
        selected.unwrap_or(0),
        move |picked, config| {
            if let Some(&kind) = offered.get(picked) {
                set(config, id, |current| switched(current, kind));
            }
        },
    );
    if matches!(entry.natural_break, NaturalBreak::ResetAfter { .. }) {
        let label = form.text_of(match entry.schedule {
            Schedule::Hourly { .. } => Key::RestedMinutes,
            _ => Key::ResetAfterMinutes,
        });
        let field = form.number(
            label,
            60.0,
            move |config| match config.break_by_id(id)?.natural_break {
                NaturalBreak::ResetAfter { minutes } => Some(minutes.to_string()),
                _ => None,
            },
            config,
            move |text, config| {
                if let Ok(minutes) = text.trim().parse() {
                    set(config, id, |_| NaturalBreak::ResetAfter { minutes });
                }
            },
        );
        form.row(label, &[&field]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::Minute;

    #[test]
    fn every_choice_can_be_picked_and_reset_keeps_its_minutes() {
        let reset = NaturalBreak::ResetAfter { minutes: 12 };

        for kind in 0..KINDS.len() {
            assert_eq!(kind_of(switched(reset, kind)), kind);
        }
        assert_eq!(switched(reset, 3), reset);
        assert_eq!(
            switched(NaturalBreak::Pause, 3),
            NaturalBreak::ResetAfter {
                minutes: DEFAULT_RESET_MINUTES
            }
        );
    }

    #[test]
    fn a_fixed_time_offers_two_choices_and_single_breaks_none() {
        let hourly = Schedule::Hourly {
            minutes: vec![Minute::default()],
        };
        let titles: Vec<_> = offered(&hourly)
            .iter()
            .map(|&kind| title_of(&hourly, kind))
            .collect();

        assert_eq!(titles, [Key::NaturalOnTime, Key::NaturalSkipNext]);
        assert_eq!(offered(&Schedule::Manual), [0_usize; 0]);
    }
}
