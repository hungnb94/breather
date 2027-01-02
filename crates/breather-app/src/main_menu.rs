//! The menu of the app while one of its windows is in front. It carries the
//! shortcuts for quitting, closing, editing text and changing the breaks.

use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSApplication, NSDownArrowFunctionKey, NSEventModifierFlags, NSMenu, NSMenuItem,
    NSUpArrowFunctionKey,
};
use objc2_foundation::NSString;

/// An entry of a submenu and the keys that pick it.
struct Entry {
    title: Key,
    action: Sel,
    key: String,
    modifiers: NSEventModifierFlags,
}

struct Submenu {
    /// `None` for the menu of the app, which is titled by its name.
    title: Option<Key>,
    entries: Vec<Entry>,
}

/// Every action goes to whoever in the responder chain answers it: a standard
/// one to the window in front, one for the breaks to the delegate of Settings,
/// and `showSettings:` to the delegate of the app.
fn submenus() -> [Submenu; 3] {
    let entry = |title, action, key: &str| Entry {
        title,
        action,
        key: key.to_owned(),
        modifiers: NSEventModifierFlags::Command,
    };
    let arrow = |title, action, arrow: u32| Entry {
        title,
        action,
        key: char::from_u32(arrow).map(String::from).unwrap_or_default(),
        modifiers: NSEventModifierFlags::Command | NSEventModifierFlags::Option,
    };
    [
        Submenu {
            title: None,
            entries: vec![
                entry(Key::Settings, sel!(showSettings:), ","),
                entry(Key::CloseWindow, sel!(performClose:), "w"),
                entry(Key::QuitApp, sel!(terminate:), "q"),
            ],
        },
        Submenu {
            title: Some(Key::Edit),
            entries: vec![
                entry(Key::Undo, sel!(undo:), "z"),
                entry(Key::Redo, sel!(redo:), "Z"),
                entry(Key::Cut, sel!(cut:), "x"),
                entry(Key::Copy, sel!(copy:), "c"),
                entry(Key::Paste, sel!(paste:), "v"),
                entry(Key::SelectAll, sel!(selectAll:), "a"),
            ],
        },
        Submenu {
            title: Some(Key::BreakList),
            entries: vec![
                entry(Key::NewBreak, sel!(addBreak:), "n"),
                entry(Key::Duplicate, sel!(duplicateBreak:), "d"),
                arrow(Key::MoveUp, sel!(moveBreakUp:), NSUpArrowFunctionKey),
                arrow(Key::MoveDown, sel!(moveBreakDown:), NSDownArrowFunctionKey),
            ],
        },
    ]
}

pub fn install(app: &NSApplication, language: Language, mtm: MainThreadMarker) {
    let main_menu = NSMenu::new(mtm);
    for submenu in submenus() {
        let menu = NSMenu::new(mtm);
        let title = submenu
            .title
            .map_or("Breather", |title| language.text(title));
        menu.setTitle(&NSString::from_str(title));
        for entry in &submenu.entries {
            menu.addItem(&item(entry, language, mtm));
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        main_menu.addItem(&holder);
    }
    app.setMainMenu(Some(&main_menu));
}

fn item(entry: &Entry, language: Language, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    // SAFETY: every action takes the sender or nothing.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(language.text(entry.title)),
            Some(entry.action),
            &NSString::from_str(&entry.key),
        )
    };
    item.setKeyEquivalentModifierMask(entry.modifiers);
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<(String, NSEventModifierFlags)> {
        submenus()
            .into_iter()
            .flat_map(|submenu| submenu.entries)
            .map(|entry| (entry.key, entry.modifiers))
            .collect()
    }

    #[test]
    fn no_two_entries_share_a_key() {
        let keys = keys();

        for (index, key) in keys.iter().enumerate() {
            assert!(!keys[..index].contains(key), "{key:?}");
        }
    }

    #[test]
    fn closing_quitting_and_editing_keep_their_keys() {
        let keys: Vec<_> = keys().into_iter().take(9).map(|(key, _)| key).collect();

        assert_eq!(keys, [",", "w", "q", "z", "Z", "x", "c", "v", "a"]);
    }

    #[test]
    fn breaks_are_added_copied_and_moved_from_the_keyboard() {
        let command = NSEventModifierFlags::Command;
        let option = command | NSEventModifierFlags::Option;

        assert_eq!(
            keys()[9..],
            [
                ("n".to_owned(), command),
                ("d".to_owned(), command),
                ("\u{f700}".to_owned(), option),
                ("\u{f701}".to_owned(), option),
            ]
        );
    }
}
