use std::rc::Weak;

use breather_core::config::{
    Action, ActionId, ActionKind, BreakConfig, BreakId, Config, SoundSource, Timing,
};
use breather_core::i18n::{Key, Language};
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::NSString;

use super::form::{Form, edit_break};
use crate::runtime::Runtime;

const KINDS: [Key; 9] = [
    Key::ActionSound,
    Key::ActionStopSound,
    Key::ActionSetVolume,
    Key::ActionRestoreVolume,
    Key::ActionSpeak,
    Key::ActionNotify,
    Key::ActionFlash,
    Key::ActionScript,
    Key::ActionShortcut,
];
const TIMINGS: [Key; 5] = [
    Key::TimingBefore,
    Key::TimingStart,
    Key::TimingEnd,
    Key::TimingPostponed,
    Key::TimingSkipped,
];
const DEFAULT_LEAD_SECS: u32 = 30;

/// The position of the kind in `KINDS`.
fn kind_of(kind: &ActionKind) -> usize {
    match kind {
        ActionKind::Sound { .. } => 0,
        ActionKind::StopSound { .. } => 1,
        ActionKind::SetVolume { .. } => 2,
        ActionKind::RestoreVolume => 3,
        ActionKind::Speak { .. } => 4,
        ActionKind::Notify { .. } => 5,
        ActionKind::Flash => 6,
        ActionKind::Script { .. } => 7,
        ActionKind::Shortcut { .. } => 8,
    }
}

/// A new action of the kind at `position` in `KINDS`.
fn new_kind(position: usize, language: Language) -> Option<ActionKind> {
    Some(match position {
        0 => ActionKind::Sound {
            source: SoundSource::System {
                name: "Glass".to_owned(),
            },
            volume: 100,
            repeat: false,
        },
        1 => ActionKind::StopSound { fade_ms: 1000 },
        2 => ActionKind::SetVolume { percent: 50 },
        3 => ActionKind::RestoreVolume,
        4 => ActionKind::Speak {
            text: language.text(Key::DefaultSpeech).to_owned(),
        },
        5 => ActionKind::Notify {
            title: "Breather".to_owned(),
            body: String::new(),
        },
        6 => ActionKind::Flash,
        7 => ActionKind::Script {
            path: String::new(),
        },
        8 => ActionKind::Shortcut {
            name: String::new(),
        },
        _ => return None,
    })
}

/// The position of the timing in `TIMINGS`.
fn timing_of(timing: Timing) -> usize {
    match timing {
        Timing::BeforeStart { .. } => 0,
        Timing::Start => 1,
        Timing::End => 2,
        Timing::Postponed => 3,
        Timing::Skipped => 4,
    }
}

fn switched(current: Timing, position: usize) -> Timing {
    match position {
        0 if timing_of(current) == 0 => current,
        0 => Timing::BeforeStart {
            secs: DEFAULT_LEAD_SECS,
        },
        1 => Timing::Start,
        2 => Timing::End,
        3 => Timing::Postponed,
        4 => Timing::Skipped,
        _ => current,
    }
}

/// Changes the action, if it is still there.
fn edit(config: &mut Config, id: BreakId, action: ActionId, change: impl FnOnce(&mut Action)) {
    edit_break(config, id, |entry| {
        if let Some(action) = entry.action_mut(action) {
            change(action);
        }
    });
}

pub fn section(form: &mut Form<'_>, config: &Config, entry: &BreakConfig, runtime: &Weak<Runtime>) {
    form.heading(Key::ActionsHeading);
    for (index, action) in entry.actions.iter().enumerate() {
        one(form, config, entry, index, action, runtime);
    }
    add_popup(form, entry.id, runtime.clone());
}

fn add_popup(form: &mut Form<'_>, id: BreakId, runtime: Weak<Runtime>) {
    let language = form.language;
    let label = form.text_of(Key::AddAction);
    let mut titles = vec![label];
    titles.extend(KINDS.map(|key| form.text_of(key)));
    let popup = form.inline_popup(label, &titles, 0, move |chosen, config| {
        let Some(kind) = chosen
            .checked_sub(1)
            .and_then(|kind| new_kind(kind, language))
        else {
            return;
        };
        if matches!(kind, ActionKind::Notify { .. })
            && let Some(runtime) = runtime.upgrade()
        {
            runtime.ask_to_notify();
        }
        edit_break(config, id, |entry| {
            entry.add_action(kind);
        });
    });
    form.row("", &[&popup]);
}

fn one(
    form: &mut Form<'_>,
    config: &Config,
    entry: &BreakConfig,
    index: usize,
    action: &Action,
    runtime: &Weak<Runtime>,
) {
    let (id, action_id) = (entry.id, action.id);
    let kind = form.text_of(KINDS[kind_of(&action.kind)]);
    let name = format!("{}. {kind}", index + 1);
    form.subheading(&name);
    timing_row(form, config, id, action, &name);

    let button = |form: &mut Form<'_>, title: Key, enabled: bool, apply| {
        let title = form.text_of(title);
        form.button(title, &format!("{name}: {title}"), enabled, apply)
    };
    let try_it = {
        let runtime = runtime.clone();
        button(
            form,
            Key::TryAction,
            true,
            Box::new(move |config: &mut Config| {
                if let Some(runtime) = runtime.upgrade()
                    && let Some(entry) = config.break_by_id(id)
                    && let Some(action) = entry.actions.iter().find(|a| a.id == action_id)
                {
                    runtime.try_action(entry, action);
                }
            }) as Box<dyn Fn(&mut Config)>,
        )
    };
    let move_to = |to: usize| {
        Box::new(move |config: &mut Config| {
            edit_break(config, id, |entry| entry.move_action(action_id, to));
        }) as Box<dyn Fn(&mut Config)>
    };
    let up = button(
        form,
        Key::MoveUp,
        index > 0,
        move_to(index.saturating_sub(1)),
    );
    let last = index + 1 == entry.actions.len();
    let down = button(form, Key::MoveDown, !last, move_to(index + 1));
    let remove = button(
        form,
        Key::Delete,
        true,
        Box::new(move |config: &mut Config| {
            edit_break(config, id, |entry| entry.remove_action(action_id));
        }),
    );
    let buttons: [&NSView; 4] = [&try_it, &up, &down, &remove];
    form.row("", &buttons);

    let failure = runtime
        .upgrade()
        .and_then(|runtime| runtime.action_failure((id, action_id)));
    form.failure((id, action_id), failure.map(|f| f.message(form.language)));
}

fn timing_row(form: &mut Form<'_>, config: &Config, id: BreakId, action: &Action, name: &str) {
    let action_id = action.id;
    let when = form.text_of(Key::ActionWhen);
    let titles = TIMINGS.map(|key| form.text_of(key));
    let popup = form.inline_popup(
        &format!("{name}: {when}"),
        &titles,
        timing_of(action.timing),
        move |position, config| {
            edit(config, id, action_id, |action| {
                action.timing = switched(action.timing, position);
            });
        },
    );
    if !matches!(action.timing, Timing::BeforeStart { .. }) {
        form.row(when, &[&popup]);
        return;
    }
    let unit = form.text_of(Key::SecondsUnit);
    let field = form.number(
        &format!("{name}: {when} ({unit})"),
        60.0,
        move |config| {
            let entry = config.break_by_id(id)?;
            let action = entry.actions.iter().find(|a| a.id == action_id)?;
            match action.timing {
                Timing::BeforeStart { secs } => Some(secs.to_string()),
                _ => None,
            }
        },
        config,
        move |text, config| {
            if let Ok(secs) = text.trim().parse() {
                edit(config, id, action_id, |action| {
                    action.timing = Timing::BeforeStart { secs };
                });
            }
        },
    );
    let unit = NSTextField::labelWithString(&NSString::from_str(unit), form.mtm);
    form.row(when, &[&popup, &field, &unit]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_can_be_added() {
        for (position, _) in KINDS.iter().enumerate() {
            let kind = new_kind(position, Language::English).unwrap();
            assert_eq!(kind_of(&kind), position);
        }
        assert_eq!(new_kind(KINDS.len(), Language::English), None);
    }

    #[test]
    fn choosing_before_the_start_again_keeps_its_seconds() {
        let before = Timing::BeforeStart { secs: 5 };

        for position in 0..TIMINGS.len() {
            assert_eq!(timing_of(switched(before, position)), position);
        }
        assert_eq!(switched(before, 0), before);
        assert_eq!(
            switched(Timing::End, 0),
            Timing::BeforeStart {
                secs: DEFAULT_LEAD_SECS
            }
        );
    }
}
