use std::fs;
use std::path::Path;
use std::rc::Weak;

use breather_core::config::{
    Action, ActionId, ActionKind, BreakConfig, BreakId, Config, SoundSource, Timing,
};
use breather_core::i18n::{Key, Language};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSTextField, NSView};
use objc2_foundation::NSString;

use super::appearance::{format_seconds, parse_seconds};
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
const SYSTEM_SOUNDS: &str = "/System/Library/Sounds";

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
    let fields = Fields {
        config,
        id,
        action: action_id,
        name: &name,
        runtime,
    };
    fields.add(form, action);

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

/// The names of the sounds in `folder`, in order.
fn sound_names(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = files
        .filter_map(|file| Some(file.path().file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort_unstable();
    names
}

/// Asks the user for a file. `None` when they cancel.
fn pick_file(mtm: MainThreadMarker) -> Option<String> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(panel.URL()?.path()?.to_string())
}

/// A text of one kind of action.
#[derive(Debug, Clone, Copy)]
enum Text {
    SoundPath,
    SpokenText,
    Title,
    Body,
    ScriptPath,
    ShortcutName,
}

impl Text {
    fn get(self, kind: &ActionKind) -> Option<&String> {
        match (self, kind) {
            (
                Self::SoundPath,
                ActionKind::Sound {
                    source: SoundSource::File { path },
                    ..
                },
            )
            | (Self::ScriptPath, ActionKind::Script { path }) => Some(path),
            (Self::SpokenText, ActionKind::Speak { text }) => Some(text),
            (Self::Title, ActionKind::Notify { title, .. }) => Some(title),
            (Self::Body, ActionKind::Notify { body, .. }) => Some(body),
            (Self::ShortcutName, ActionKind::Shortcut { name }) => Some(name),
            _ => None,
        }
    }

    fn set(self, kind: &mut ActionKind, value: String) {
        let slot = match (self, kind) {
            (
                Self::SoundPath,
                ActionKind::Sound {
                    source: SoundSource::File { path },
                    ..
                },
            )
            | (Self::ScriptPath, ActionKind::Script { path }) => path,
            (Self::SpokenText, ActionKind::Speak { text }) => text,
            (Self::Title, ActionKind::Notify { title, .. }) => title,
            (Self::Body, ActionKind::Notify { body, .. }) => body,
            (Self::ShortcutName, ActionKind::Shortcut { name }) => name,
            _ => return,
        };
        *slot = value;
    }
}

/// A number of one kind of action, as it is typed.
#[derive(Debug, Clone, Copy)]
enum Number {
    Volume,
    Percent,
    FadeSeconds,
}

impl Number {
    fn get(self, kind: &ActionKind) -> Option<String> {
        match (self, kind) {
            (Self::Volume, ActionKind::Sound { volume, .. }) => Some(volume.to_string()),
            (Self::Percent, ActionKind::SetVolume { percent }) => Some(percent.to_string()),
            (Self::FadeSeconds, ActionKind::StopSound { fade_ms }) => {
                Some(format_seconds(*fade_ms))
            }
            _ => None,
        }
    }

    /// Leaves the value alone when `typed` is not a number.
    fn set(self, kind: &mut ActionKind, typed: &str) {
        match (self, kind) {
            (Self::Volume, ActionKind::Sound { volume: slot, .. })
            | (Self::Percent, ActionKind::SetVolume { percent: slot }) => {
                if let Ok(value) = typed.trim().parse() {
                    *slot = value;
                }
            }
            (Self::FadeSeconds, ActionKind::StopSound { fade_ms }) => {
                if let Some(value) = parse_seconds(typed) {
                    *fade_ms = value;
                }
            }
            _ => {}
        }
    }
}

/// The action whose own fields are being added to the page.
struct Fields<'a> {
    config: &'a Config,
    id: BreakId,
    action: ActionId,
    /// Sets the controls of one action apart for VoiceOver.
    name: &'a str,
    runtime: &'a Weak<Runtime>,
}

impl Fields<'_> {
    fn add(&self, form: &mut Form<'_>, action: &Action) {
        match &action.kind {
            ActionKind::Sound { source, repeat, .. } => {
                self.sound_source(form, source);
                self.number(form, Key::VolumePercent, Number::Volume);
                if matches!(action.timing, Timing::BeforeStart { .. } | Timing::Start) {
                    self.repeat(form, *repeat);
                }
            }
            ActionKind::StopSound { .. } => {
                self.number(form, Key::FadeOut, Number::FadeSeconds);
            }
            ActionKind::SetVolume { .. } => {
                self.number(form, Key::VolumePercent, Number::Percent);
            }
            ActionKind::Speak { .. } => {
                self.text(form, Key::SpokenText, Text::SpokenText);
                form.note(Key::BreakPlaceholder);
            }
            ActionKind::Notify { .. } => {
                self.text(form, Key::NotificationTitle, Text::Title);
                self.text(form, Key::NotificationBody, Text::Body);
            }
            ActionKind::Script { .. } => {
                self.text(form, Key::ScriptFile, Text::ScriptPath);
                self.choose(form, Text::ScriptPath);
            }
            ActionKind::Shortcut { .. } => {
                self.text(form, Key::ShortcutName, Text::ShortcutName);
            }
            ActionKind::RestoreVolume | ActionKind::Flash => {}
        }
    }

    fn label(&self, form: &Form<'_>, key: Key) -> String {
        format!("{}: {}", self.name, form.text_of(key))
    }

    fn text(&self, form: &mut Form<'_>, label: Key, text: Text) {
        let (id, action) = (self.id, self.action);
        let field = form.field(
            &self.label(form, label),
            320.0,
            move |config| {
                let entry = config.break_by_id(id)?;
                let found = entry.actions.iter().find(|a| a.id == action)?;
                text.get(&found.kind).cloned()
            },
            self.config,
            move |typed, config| {
                edit(config, id, action, |found| {
                    text.set(&mut found.kind, typed.to_owned());
                });
            },
        );
        form.row(form.text_of(label), &[&field]);
    }

    fn number(&self, form: &mut Form<'_>, label: Key, number: Number) {
        let (id, action) = (self.id, self.action);
        let field = form.number(
            &self.label(form, label),
            60.0,
            move |config| {
                let entry = config.break_by_id(id)?;
                let found = entry.actions.iter().find(|a| a.id == action)?;
                number.get(&found.kind)
            },
            self.config,
            move |typed, config| {
                edit(config, id, action, |found| {
                    number.set(&mut found.kind, typed)
                });
            },
        );
        form.row(form.text_of(label), &[&field]);
    }

    fn repeat(&self, form: &mut Form<'_>, on: bool) {
        let (id, action) = (self.id, self.action);
        let title = form.text_of(Key::RepeatSound);
        let checkbox = form.inline_checkbox(title, on, move |on, config| {
            edit(config, id, action, |found| {
                if let ActionKind::Sound { repeat, .. } = &mut found.kind {
                    *repeat = on;
                }
            });
        });
        form.row("", &[&checkbox]);
    }

    fn sound_source(&self, form: &mut Form<'_>, source: &SoundSource) {
        let (id, action) = (self.id, self.action);
        let titles = [form.text_of(Key::SystemSound), form.text_of(Key::SoundFile)];
        let selected = usize::from(matches!(source, SoundSource::File { .. }));
        let label = form.text_of(Key::SoundSource);
        let popup = form.inline_popup(
            &self.label(form, Key::SoundSource),
            &titles,
            selected,
            move |chosen, config| {
                let source = match chosen {
                    0 => SoundSource::System {
                        name: "Glass".to_owned(),
                    },
                    _ => SoundSource::File {
                        path: String::new(),
                    },
                };
                edit(config, id, action, |found| {
                    if let ActionKind::Sound {
                        source: current, ..
                    } = &mut found.kind
                        && selected != chosen
                    {
                        *current = source;
                    }
                });
            },
        );
        form.row(label, &[&popup]);
        match source {
            SoundSource::System { name } => self.system_sound(form, name),
            SoundSource::File { .. } => {
                self.text(form, Key::SoundFile, Text::SoundPath);
                self.choose(form, Text::SoundPath);
            }
        }
    }

    fn system_sound(&self, form: &mut Form<'_>, current: &str) {
        let (id, action) = (self.id, self.action);
        let mut names = sound_names(Path::new(SYSTEM_SOUNDS));
        if !names.iter().any(|name| name == current) {
            names.insert(0, current.to_owned());
        }
        let selected = names.iter().position(|name| name == current).unwrap_or(0);
        let label = form.text_of(Key::SystemSound);
        let titles: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen_from = names.clone();
        let popup = form.inline_popup(
            &self.label(form, Key::SystemSound),
            &titles,
            selected,
            move |chosen, config| {
                let Some(chosen) = chosen_from.get(chosen) else {
                    return;
                };
                edit(config, id, action, |found| {
                    if let ActionKind::Sound { source, .. } = &mut found.kind {
                        *source = SoundSource::System {
                            name: chosen.clone(),
                        };
                    }
                });
            },
        );
        form.row(label, &[&popup]);
    }

    /// A button that fills `text` from a file panel.
    fn choose(&self, form: &mut Form<'_>, text: Text) {
        let (id, action, runtime) = (self.id, self.action, self.runtime.clone());
        let mtm = form.mtm;
        let title = form.text_of(Key::ChooseFile);
        let button = form.button(title, &self.label(form, Key::ChooseFile), true, move |_| {
            // The panel stays up for a while, in which the configuration can
            // change, so the file goes into a fresh copy of it.
            if let Some(path) = pick_file(mtm)
                && let Some(runtime) = runtime.upgrade()
            {
                runtime.edit_config(|config| {
                    edit(config, id, action, |found| text.set(&mut found.kind, path));
                });
            }
        });
        form.row("", &[&button]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_goes_into_the_kind_that_has_it() {
        let mut kind = new_kind(5, Language::English).unwrap();

        Text::Body.set(&mut kind, "Stand up".to_owned());
        Text::ScriptPath.set(&mut kind, "/tmp/x".to_owned());

        assert_eq!(Text::Body.get(&kind).map(String::as_str), Some("Stand up"));
        assert_eq!(Text::ScriptPath.get(&kind), None);
    }

    #[test]
    fn an_unreadable_number_changes_nothing() {
        let mut kind = ActionKind::StopSound { fade_ms: 1000 };

        Number::FadeSeconds.set(&mut kind, "1,5");
        Number::FadeSeconds.set(&mut kind, "x");
        Number::Volume.set(&mut kind, "7");

        assert_eq!(Number::FadeSeconds.get(&kind).as_deref(), Some("1.5"));
    }

    #[test]
    fn sounds_are_listed_by_name() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["Ping.aiff", "Glass.aiff"] {
            fs::write(dir.path().join(file), "").unwrap();
        }

        assert_eq!(sound_names(dir.path()), ["Glass", "Ping"]);
        assert!(sound_names(&dir.path().join("missing")).is_empty());
    }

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
