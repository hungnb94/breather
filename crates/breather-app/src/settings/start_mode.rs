//! How a break that has come due starts.

use breather_core::config::{BreakConfig, StartMode};
use breather_core::i18n::Key;

use super::form::{Form, edit_break};

const KINDS: [Key; 2] = [Key::StartRightAway, Key::StartWhenIdle];

/// The position of the mode in `KINDS`.
fn kind_of(mode: StartMode) -> usize {
    match mode {
        StartMode::Now => 0,
        StartMode::WhenIdle => 1,
    }
}

fn switched(current: StartMode, kind: usize) -> StartMode {
    match kind {
        0 => StartMode::Now,
        1 => StartMode::WhenIdle,
        _ => current,
    }
}

pub fn section(form: &mut Form<'_>, entry: &BreakConfig) {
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
    if entry.start == StartMode::WhenIdle {
        form.wrapping_note(Key::StartWhenIdleNote);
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
