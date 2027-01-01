use breather_core::config::{BreakConfig, BreakId, Config, NaturalBreak};
use breather_core::i18n::Key;

use super::form::{Form, edit_break};

const KINDS: [Key; 4] = [
    Key::NaturalIgnore,
    Key::NaturalPause,
    Key::NaturalCountBack,
    Key::NaturalReset,
];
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
    form.heading(Key::NaturalHeading);
    let titles = KINDS.map(|key| form.text_of(key));
    form.popup(
        Key::WhenIdle,
        &titles,
        kind_of(entry.natural_break),
        move |kind, config| set(config, id, |current| switched(current, kind)),
    );
    if matches!(entry.natural_break, NaturalBreak::ResetAfter { .. }) {
        let label = form.text_of(Key::ResetAfterMinutes);
        let field = form.field(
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
}
