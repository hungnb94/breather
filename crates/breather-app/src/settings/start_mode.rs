//! How a break that has come due starts.

use breather_core::config::{BreakConfig, Config, StartMode};
use breather_core::i18n::Key;

use super::form::{Form, edit_break};

const KINDS: [Key; 3] = [
    Key::StartRightAway,
    Key::StartWhenIdle,
    Key::StartAfterAsking,
];
const DEFAULT_ASK_SECS: u32 = 30;

/// The position of the mode in `KINDS`.
fn kind_of(mode: StartMode) -> usize {
    match mode {
        StartMode::Now => 0,
        StartMode::WhenIdle => 1,
        StartMode::Ask { .. } => 2,
    }
}

fn switched(current: StartMode, kind: usize) -> StartMode {
    match kind {
        0 => StartMode::Now,
        1 => StartMode::WhenIdle,
        2 if kind_of(current) == 2 => current,
        2 => StartMode::Ask {
            secs: DEFAULT_ASK_SECS,
        },
        _ => current,
    }
}

pub fn section(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    let id = entry.id;
    let titles = KINDS.map(|key| form.text_of(key));
    form.popup(
        Key::WhenDue,
        &titles,
        kind_of(entry.start),
        move |kind, config| {
            edit_break(config, id, |entry| {
                entry.start = switched(entry.start, kind);
            });
        },
    );
    match entry.start {
        StartMode::Now => {}
        StartMode::WhenIdle => form.wrapping_note(Key::StartWhenIdleNote),
        StartMode::Ask { .. } => {
            let label = form.text_of(Key::AskSeconds);
            let field = form.number(
                label,
                60.0,
                move |config| match config.break_by_id(id)?.start {
                    StartMode::Ask { secs } => Some(secs.to_string()),
                    _ => None,
                },
                config,
                move |text, config| {
                    if let Ok(secs) = text.trim().parse() {
                        edit_break(config, id, |entry| entry.start = StartMode::Ask { secs });
                    }
                },
            );
            form.row(label, &[&field]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_can_be_chosen() {
        for kind in 0..KINDS.len() {
            assert_eq!(kind_of(switched(StartMode::Now, kind)), kind);
        }
    }
}
