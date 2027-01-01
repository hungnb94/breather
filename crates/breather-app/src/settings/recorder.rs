//! The button that records a global shortcut.

use std::cell::Cell;
use std::rc::Weak;

use breather_core::config::{Config, Hotkey, HotkeyAction, Hotkeys, Modifiers};
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSEvent, NSEventModifierFlags, NSTextField, NSView,
    NSWindow,
};
use objc2_foundation::NSString;

use super::form::{Form, set_failure};
use crate::runtime::Runtime;

const RETURN: u16 = 36;
const TAB: u16 = 48;
const SPACE: u16 = 49;
const DELETE: u16 = 51;
const ESCAPE: u16 = 53;
const FORWARD_DELETE: u16 = 117;
const HOME: u16 = 115;
const PAGE_UP: u16 = 116;
const END: u16 = 119;
const PAGE_DOWN: u16 = 121;
const LEFT: u16 = 123;
const RIGHT: u16 = 124;
const DOWN: u16 = 125;
const UP: u16 = 126;
/// The keys that write no letter to name them by.
const SYMBOL_KEYS: [(u16, &str); 13] = [
    (RETURN, "↩"),
    (TAB, "⇥"),
    (SPACE, "␣"),
    (DELETE, "⌫"),
    (ESCAPE, "⎋"),
    (LEFT, "←"),
    (RIGHT, "→"),
    (DOWN, "↓"),
    (UP, "↑"),
    (HOME, "↖"),
    (END, "↘"),
    (PAGE_UP, "⇞"),
    (PAGE_DOWN, "⇟"),
];
const FUNCTION_KEYS: [(u16, &str); 20] = [
    (122, "F1"),
    (120, "F2"),
    (99, "F3"),
    (118, "F4"),
    (96, "F5"),
    (97, "F6"),
    (98, "F7"),
    (100, "F8"),
    (101, "F9"),
    (109, "F10"),
    (103, "F11"),
    (111, "F12"),
    (105, "F13"),
    (107, "F14"),
    (113, "F15"),
    (106, "F16"),
    (64, "F17"),
    (79, "F18"),
    (80, "F19"),
    (90, "F20"),
];

/// What a key pressed while recording asks for.
#[derive(Debug, PartialEq, Eq)]
enum Pressed {
    Cancel,
    Erase,
    Record(Hotkey),
    /// Not enough for a global shortcut: it would take the key away from
    /// typing.
    Ignore,
}

/// `typed` is what the key writes without any modifier.
fn pressed(key_code: u16, modifiers: Modifiers, typed: &str) -> Pressed {
    let alone = modifiers == Modifiers::default();
    match key_code {
        ESCAPE | TAB if alone => return Pressed::Cancel,
        DELETE | FORWARD_DELETE if alone => return Pressed::Erase,
        _ => {}
    }
    let function = name_in(&FUNCTION_KEYS, key_code);
    let held = modifiers.command || modifiers.option || modifiers.control;
    if !held && function.is_none() {
        return Pressed::Ignore;
    }
    let key = match function.or_else(|| name_in(&SYMBOL_KEYS, key_code)) {
        Some(name) => name.to_owned(),
        None if is_written(typed) => typed.to_uppercase(),
        None => return Pressed::Ignore,
    };
    Pressed::Record(Hotkey {
        key_code,
        modifiers,
        key,
    })
}

/// Whether `typed` can be seen. macOS gives the keys without a letter control
/// or private-use characters.
fn is_written(typed: &str) -> bool {
    let private = '\u{e000}'..='\u{f8ff}';
    !typed.is_empty()
        && !typed
            .chars()
            .any(|c| c.is_control() || private.contains(&c))
}

fn name_in(keys: &[(u16, &'static str)], key_code: u16) -> Option<&'static str> {
    keys.iter()
        .find(|(code, _)| *code == key_code)
        .map(|(_, name)| *name)
}

/// The shortcut as macOS writes it, such as `⌃⌥B`.
fn shown(hotkey: &Hotkey) -> String {
    let modifiers = hotkey.modifiers;
    let mut text: String = [
        (modifiers.control, '⌃'),
        (modifiers.option, '⌥'),
        (modifiers.shift, '⇧'),
        (modifiers.command, '⌘'),
    ]
    .into_iter()
    .filter_map(|(held, symbol)| held.then_some(symbol))
    .collect();
    text.push_str(&hotkey.key);
    text
}

/// Whether an action other than `action` already has these keys.
fn used_elsewhere(hotkeys: &Hotkeys, action: HotkeyAction, wanted: &Hotkey) -> bool {
    HotkeyAction::ALL.into_iter().any(|other| {
        other != action
            && hotkeys.get(other).is_some_and(|held| {
                held.key_code == wanted.key_code && held.modifiers == wanted.modifiers
            })
    })
}

fn modifiers_of(flags: NSEventModifierFlags) -> Modifiers {
    Modifiers {
        command: flags.contains(NSEventModifierFlags::Command),
        option: flags.contains(NSEventModifierFlags::Option),
        control: flags.contains(NSEventModifierFlags::Control),
        shift: flags.contains(NSEventModifierFlags::Shift),
    }
}

pub struct Ivars {
    runtime: Weak<Runtime>,
    action: HotkeyAction,
    language: Language,
    recording: Cell<bool>,
    /// Why the last shortcut was not taken.
    problem: Retained<NSTextField>,
}

define_class!(
    // SAFETY: `NSButton` may be subclassed and `Recorder` does not implement
    // `Drop`.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Recorder;

    impl Recorder {
        // A click has to give it the keyboard.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(record:))]
        fn record(&self, _sender: Option<&AnyObject>) {
            self.start();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.take(event) {
                // SAFETY: the signature is that of `NSButton`'s method.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        // Keys with Command arrive here, before the menu sees them.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // SAFETY: the signature is that of `NSButton`'s method.
            self.take(event) || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.stop();
            // SAFETY: the signature is that of `NSButton`'s method.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        // The page can be replaced while it records.
        #[unsafe(method(viewWillMoveToWindow:))]
        fn will_move_to_window(&self, window: Option<&NSWindow>) {
            if window.is_none() {
                self.stop();
            }
            // SAFETY: the signature is that of `NSButton`'s method.
            unsafe { msg_send![super(self), viewWillMoveToWindow: window] }
        }
    }
);

impl Recorder {
    fn new(ivars: Ivars, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` of `NSButton` takes no arguments and returns `Self`.
        let recorder: Retained<Self> = unsafe { msg_send![super(this), init] };
        recorder.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
        let target: &AnyObject = &recorder;
        // SAFETY: `record:` takes the sender, and a control does not retain
        // its target, so it can be its own.
        unsafe {
            recorder.setTarget(Some(target));
            recorder.setAction(Some(sel!(record:)));
        }
        recorder.show_stored();
        recorder
    }

    fn config(&self) -> Option<Config> {
        self.ivars()
            .runtime
            .upgrade()
            .map(|runtime| runtime.config())
    }

    fn show_stored(&self) {
        let ivars = self.ivars();
        let stored = self
            .config()
            .and_then(|config| config.general.hotkeys.get(ivars.action).map(shown));
        let title = stored.unwrap_or_else(|| ivars.language.text(Key::RecordShortcut).to_owned());
        self.show(&title);
    }

    /// Sets the title, and the value that VoiceOver reads after the label.
    fn show(&self, text: &str) {
        let text = NSString::from_str(text);
        self.setTitle(&text);
        let value: &AnyObject = &text;
        // SAFETY: a button takes a text as its accessibility value.
        unsafe { self.setAccessibilityValue(Some(value)) };
    }

    fn start(&self) {
        let ivars = self.ivars();
        let Some(runtime) = ivars.runtime.upgrade() else {
            return;
        };
        // First, as another recorder gives the shortcuts back when it loses
        // the keyboard.
        if let Some(window) = self.window() {
            window.makeFirstResponder(Some(self));
        }
        if ivars.recording.replace(true) {
            return;
        }
        runtime.suspend_hotkeys();
        set_failure(&ivars.problem, None);
        self.show(ivars.language.text(Key::TypeShortcut));
    }

    fn stop(&self) {
        let ivars = self.ivars();
        if !ivars.recording.replace(false) {
            return;
        }
        if let Some(runtime) = ivars.runtime.upgrade() {
            runtime.resume_hotkeys();
        }
        self.show_stored();
    }

    /// Returns whether the key was for the recording.
    fn take(&self, event: &NSEvent) -> bool {
        if !self.ivars().recording.get() {
            return false;
        }
        let typed = event
            .charactersByApplyingModifiers(NSEventModifierFlags::empty())
            .map(|typed| typed.to_string())
            .unwrap_or_default();
        match pressed(event.keyCode(), modifiers_of(event.modifierFlags()), &typed) {
            Pressed::Cancel => {
                self.stop();
                // Tab goes on to the next control.
                return event.keyCode() != TAB;
            }
            Pressed::Erase => self.save(None),
            Pressed::Record(hotkey) => self.save(Some(hotkey)),
            Pressed::Ignore => {}
        }
        true
    }

    /// Stores the shortcut, unless something else has its keys, and ends the
    /// recording.
    fn save(&self, hotkey: Option<Hotkey>) {
        let ivars = self.ivars();
        let (Some(runtime), Some(config)) = (ivars.runtime.upgrade(), self.config()) else {
            return;
        };
        let taken = hotkey.as_ref().filter(|wanted| {
            used_elsewhere(&config.general.hotkeys, ivars.action, wanted)
                || !runtime.hotkey_is_free(wanted)
        });
        if let Some(taken) = taken {
            let keys = shown(taken);
            let problem = ivars
                .language
                .format(Key::ShortcutTaken, &[("keys", &keys)]);
            set_failure(&ivars.problem, Some(problem));
        } else {
            runtime.edit_config(|config| config.general.hotkeys.set(ivars.action, hotkey));
        }
        self.stop();
    }
}

fn label_of(action: HotkeyAction) -> Key {
    match action {
        HotkeyAction::StartNext => Key::ShortcutStartNext,
        HotkeyAction::Postpone => Key::Postpone,
        HotkeyAction::Skip => Key::Skip,
        HotkeyAction::Pause => Key::ShortcutPause,
    }
}

pub fn section(form: &mut Form<'_>, runtime: &Weak<Runtime>) {
    form.heading(Key::ShortcutsHeading);
    for action in HotkeyAction::ALL {
        let label = form.text_of(label_of(action));
        let problem = NSTextField::wrappingLabelWithString(&NSString::new(), form.mtm);
        problem.setTextColor(Some(&NSColor::systemRedColor()));
        let refused = runtime
            .upgrade()
            .filter(|runtime| runtime.hotkey_refused(action))
            .and_then(|runtime| {
                let keys = shown(runtime.config().general.hotkeys.get(action)?);
                Some(form.language.format(Key::ShortcutTaken, &[("keys", &keys)]))
            });
        set_failure(&problem, refused);
        let recorder = Recorder::new(
            Ivars {
                runtime: runtime.clone(),
                action,
                language: form.language,
                recording: Cell::new(false),
                problem: problem.clone(),
            },
            form.mtm,
        );
        recorder.setAccessibilityLabel(Some(&NSString::from_str(label)));
        let recorder: &NSView = &recorder;
        form.row(label, &[recorder]);
        form.row("", &[&problem]);
    }
    form.note(Key::ShortcutHint);
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTION: Modifiers = Modifiers {
        command: false,
        option: true,
        control: false,
        shift: false,
    };

    fn recorded(key_code: u16, modifiers: Modifiers, typed: &str) -> Hotkey {
        match pressed(key_code, modifiers, typed) {
            Pressed::Record(hotkey) => hotkey,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_shortcut_needs_command_option_control_or_a_function_key() {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(pressed(11, Modifiers::default(), "b"), Pressed::Ignore);
        assert_eq!(pressed(11, shift, "b"), Pressed::Ignore);
        assert_eq!(shown(&recorded(11, OPTION, "b")), "⌥B");
        assert_eq!(shown(&recorded(96, Modifiers::default(), "")), "F5");
        assert_eq!(shown(&recorded(ESCAPE, OPTION, "")), "⌥⎋");
    }

    #[test]
    fn a_key_without_a_letter_shows_its_symbol_or_is_ignored() {
        for (key_code, typed, expected) in [
            (HOME, "\u{f729}", "⌥↖"),
            (END, "\u{f72b}", "⌥↘"),
            (PAGE_UP, "\u{f72c}", "⌥⇞"),
            (PAGE_DOWN, "\u{f72d}", "⌥⇟"),
        ] {
            assert_eq!(shown(&recorded(key_code, OPTION, typed)), expected);
        }
        for typed in ["", "\u{f746}", "\u{3}"] {
            assert_eq!(pressed(114, OPTION, typed), Pressed::Ignore, "{typed:?}");
        }
    }

    #[test]
    fn escape_cancels_and_delete_clears() {
        let none = Modifiers::default();

        assert_eq!(pressed(ESCAPE, none, ""), Pressed::Cancel);
        assert_eq!(pressed(TAB, none, ""), Pressed::Cancel);
        assert_eq!(pressed(DELETE, none, ""), Pressed::Erase);
        assert_eq!(pressed(FORWARD_DELETE, none, ""), Pressed::Erase);
    }

    #[test]
    fn two_actions_cannot_share_keys() {
        let wanted = recorded(11, OPTION, "b");
        let mut hotkeys = Hotkeys::default();
        hotkeys.set(HotkeyAction::Skip, Some(wanted.clone()));

        assert!(used_elsewhere(&hotkeys, HotkeyAction::Pause, &wanted));
        assert!(!used_elsewhere(&hotkeys, HotkeyAction::Skip, &wanted));
    }
}
